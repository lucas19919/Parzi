use std::borrow::Cow;
use std::fs::OpenOptions;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, Window, WindowBuilder};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;
use wry::http::{header::CONTENT_TYPE, Response};
use wry::{WebContext, WebView, WebViewBuilder};

const INSTALLER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/installer.exe"));
const PAGE: &str = include_str!("page.html");
const INTER_400: &[u8] = include_bytes!("../fonts/inter-latin-400-normal.woff2");
const INTER_500: &[u8] = include_bytes!("../fonts/inter-latin-500-normal.woff2");
const INTER_600: &[u8] = include_bytes!("../fonts/inter-latin-600-normal.woff2");

// What the installer calls itself. Only a test build sets these, to stay clear of a real install.
const PRODUCT: &str = match option_env!("PARZI_SETUP_PRODUCT") {
    Some(p) => p,
    None => "Parzi",
};
const BINARY: &str = match option_env!("PARZI_SETUP_BINARY") {
    Some(b) => b,
    None => "parzi-app",
};

/// So a fast install still reads as something that happened, not a flash.
const AT_LEAST: Duration = Duration::from_millis(1200);
const OPENING_FOR: Duration = Duration::from_millis(600);
/// How long an update waits for Parzi to finish closing before installing anyway
/// (the installer closes what is left).
const CLOSE_WAIT: Duration = Duration::from_secs(20);
/// After an update, how long to wait for the new Parzi to start before letting go.
const START_WAIT: Duration = Duration::from_secs(6);
/// Starts a console program without a console window. The installers are
/// silent already; this keeps anything they start silent too.
const NO_WINDOW: u32 = 0x0800_0000;
/// The window's edge: the app's `--edge` over its dark glass, instead of the
/// accent colour Windows may draw around a focused window. COLORREF is 0x00BBGGRR.
const EDGE: u32 = 0x0030_3030;
/// The first Windows 11 build whose acrylic backdrop keeps up with dragging.
const GLASS_BUILD: u32 = 22523;

#[derive(Debug)]
enum Msg {
    Ready,
    Install,
    Installed(Result<(), String>),
    Started,
    Open,
    Drag,
    Quit,
}

/// One window, two jobs: a first install from the installer inside this file,
/// or an update Parzi hands over as it closes (`--update`).
#[derive(Clone)]
enum Job {
    Install,
    Update {
        installer: PathBuf,
        app: PathBuf,
        from: String,
        to: String,
    },
}

impl Job {
    fn from_args() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let value = |name: &str| {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        match (value("--update"), value("--app")) {
            (Some(installer), Some(app)) => Job::Update {
                installer: installer.into(),
                app: app.into(),
                from: value("--from").unwrap_or_default(),
                to: value("--to").unwrap_or_default(),
            },
            _ => Job::Install,
        }
    }

    fn app(&self) -> PathBuf {
        match self {
            Job::Install => installed_exe(),
            Job::Update { app, .. } => app.clone(),
        }
    }

    /// Where the webview keeps its files. An update's folder is Parzi's to
    /// clear: this program runs from it.
    fn dir(&self) -> PathBuf {
        match self {
            Job::Install => {
                std::env::temp_dir().join(format!("parzi-setup-{}", std::process::id()))
            }
            Job::Update { installer, .. } => installer
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(std::env::temp_dir),
        }
    }

    fn working(&self) -> &'static str {
        match self {
            Job::Install => "installing",
            Job::Update { .. } => "updating",
        }
    }

    fn failed(&self) -> &'static str {
        match self {
            Job::Install => "failed",
            Job::Update { .. } => "update-failed",
        }
    }

    fn detail(&self) -> String {
        match self {
            Job::Update { from, to, .. } if !from.is_empty() && !to.is_empty() => {
                format!("{from}  \u{2192}  {to}")
            }
            Job::Update { to, .. } if !to.is_empty() => format!("Version {to}"),
            _ => String::new(),
        }
    }
}

fn installed_exe() -> PathBuf {
    let key = format!("Software\\{PRODUCT}\\{PRODUCT}");
    let dir = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(key)
        .and_then(|k| k.get_value::<String, _>(""))
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(PRODUCT)
        });
    dir.join(format!("{BINARY}.exe"))
}

/// A running program's file can't be opened for writing. That is exactly what
/// the installer has to do, so it answers the only question that matters here.
fn in_use(exe: &Path) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    matches!(
        OpenOptions::new().write(true).open(exe),
        Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION)
    )
}

/// Waits until `exe` is (or is no longer) running, for at most `limit`.
fn wait_for(exe: &Path, running: bool, limit: Duration) {
    let started = Instant::now();
    while in_use(exe) != running && started.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn unpack(dir: &Path) -> Result<PathBuf, String> {
    if INSTALLER.is_empty() {
        return Err("This build of setup has no installer inside it.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not unpack: {e}"))?;
    let exe = dir.join("parzi-install.exe");
    std::fs::write(&exe, INSTALLER).map_err(|e| format!("Could not unpack: {e}"))?;
    Ok(exe)
}

/// `/S` runs silently and `/R` opens the app when it's done; `/UPDATE` is
/// what Parzi's own updater passes, so an update installs the same way.
fn run_installer(exe: &Path, args: &[&str]) -> Result<(), String> {
    // Antivirus can hold a freshly written file for a moment.
    let mut tries = 0;
    let status = loop {
        match Command::new(exe)
            .args(args)
            .creation_flags(NO_WINDOW)
            .status()
        {
            Ok(status) => break status,
            Err(_) if tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return Err(format!("The installer would not start: {e}")),
        }
    };
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(format!("The installer stopped with code {code}.")),
        None => Err("The installer stopped unexpectedly.".into()),
    }
}

fn install(job: &Job, dir: &Path) -> Result<(), String> {
    match job {
        Job::Install => run_installer(&unpack(dir)?, &["/S", "/R"]),
        Job::Update { installer, app, .. } => {
            wait_for(app, false, CLOSE_WAIT);
            run_installer(installer, &["/S", "/UPDATE", "/R"])
        }
    }
}

fn start_install(proxy: EventLoopProxy<Msg>, job: Job, dir: PathBuf) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let done = install(&job, &dir);
        if let Some(left) = AT_LEAST.checked_sub(started.elapsed()) {
            std::thread::sleep(left);
        }
        let _ = proxy.send_event(Msg::Installed(done));
    });
}

fn clean_up(dir: &Path) {
    for _ in 0..10 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn centre(window: &Window) {
    let Some(monitor) = window.current_monitor() else {
        return;
    };
    let (screen, at, size) = (monitor.size(), monitor.position(), window.outer_size());
    window.set_outer_position(PhysicalPosition::new(
        at.x + (screen.width as i32 - size.width as i32) / 2,
        at.y + (screen.height as i32 - size.height as i32) / 2,
    ));
}

/// Acrylic only where Windows draws it well: on older builds it lags behind a
/// dragged window, so those get the plain dark window.
fn glass_ok() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|b| b.parse::<u32>().ok())
        .is_some_and(|b| b >= GLASS_BUILD)
}

/// Windows 11 draws the accent colour around a focused window when the user
/// has that on; a floating surface in Parzi has its own quiet edge instead.
#[allow(unsafe_code)]
fn edge(window: &Window) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
    let colour: u32 = EDGE;
    // SAFETY: a live window handle from tao, and a pointer to a u32 that
    // outlives the call, with its size. Older Windows ignores the attribute.
    unsafe {
        DwmSetWindowAttribute(
            window.hwnd() as _,
            DWMWA_BORDER_COLOR as u32,
            std::ptr::from_ref(&colour).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

fn attribute(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page_html(glass: bool, start: &str, detail: &str) -> String {
    PAGE.replace("__GLASS__", if glass { "glass" } else { "" })
        .replace("__START__", start)
        .replace("__DETAIL__", &attribute(detail))
}

fn page(view: &WebView, state: &str, detail: &str) {
    let detail = detail.replace('\\', "\\\\").replace('\'', "\\'");
    let _ = view.evaluate_script(&format!("show('{state}', '{detail}')"));
}

fn asset(path: &str, html: &str) -> (&'static str, Cow<'static, [u8]>) {
    match path {
        "/inter-400.woff2" => ("font/woff2", Cow::Borrowed(INTER_400)),
        "/inter-500.woff2" => ("font/woff2", Cow::Borrowed(INTER_500)),
        "/inter-600.woff2" => ("font/woff2", Cow::Borrowed(INTER_600)),
        _ => ("text/html", Cow::Owned(html.as_bytes().to_vec())),
    }
}

fn open_app(exe: &Path) {
    let _ = Command::new(exe).spawn();
}

pub fn run() {
    let job = Job::from_args();
    let dir = job.dir();
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // A first install with Parzi already open asks before closing it; an
    // update was asked for inside Parzi, which is closing by now.
    let asks = matches!(job, Job::Install) && in_use(&installed_exe());
    let start = if asks { "open" } else { job.working() };

    // Hidden until the page has drawn, so it never shows a white or half-built window.
    let window = WindowBuilder::new()
        .with_title(match job {
            Job::Install => "Parzi Setup",
            Job::Update { .. } => "Updating Parzi",
        })
        .with_inner_size(LogicalSize::new(360.0, 176.0))
        .with_resizable(false)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_transparent(true)
        .with_theme(Some(Theme::Dark))
        .with_visible(false)
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&event_loop);
    let glass = window
        .as_ref()
        .is_ok_and(|w| glass_ok() && window_vibrancy::apply_acrylic(w, None).is_ok());
    let html = page_html(glass, start, &job.detail());
    let mut context = WebContext::new(Some(dir.join("webview")));
    let view = window.as_ref().ok().and_then(|window| {
        let from_page = proxy.clone();
        let backdrop = if glass {
            (0, 0, 0, 0)
        } else {
            (0x1c, 0x1c, 0x1c, 0xff)
        };
        WebViewBuilder::new_with_web_context(&mut context)
            .with_transparent(glass)
            .with_background_color(backdrop)
            .with_custom_protocol("setup".into(), move |_, request| {
                let (kind, body) = asset(request.uri().path(), &html);
                Response::builder()
                    .header(CONTENT_TYPE, kind)
                    .body(body)
                    .expect("a fixed response")
            })
            .with_url("setup://localhost/")
            .with_ipc_handler(move |request| {
                let msg = match request.body().as_str() {
                    "ready" => Msg::Ready,
                    "install" => Msg::Install,
                    "open" => Msg::Open,
                    "drag" => Msg::Drag,
                    "close" => Msg::Quit,
                    _ => return,
                };
                let _ = from_page.send_event(msg);
            })
            .build(window)
            .ok()
    });

    let (Ok(window), Some(view)) = (window, view) else {
        // No WebView2 yet: the installer brings it. The app opens when it is done.
        let code = i32::from(install(&job, &dir).is_err());
        if matches!(job, Job::Install) {
            clean_up(&dir);
        }
        std::process::exit(code);
    };
    centre(&window);
    edge(&window);

    let mut view = Some(view);
    let mut installing = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Msg::Ready) => {
                window.set_visible(true);
                window.set_focus();
                if !asks {
                    let _ = proxy.send_event(Msg::Install);
                }
            }
            Event::UserEvent(Msg::Install) if !installing => {
                installing = true;
                if let Some(view) = &view {
                    page(view, job.working(), &job.detail());
                }
                start_install(proxy.clone(), job.clone(), dir.clone());
            }
            Event::UserEvent(Msg::Installed(Ok(()))) => {
                if let Some(view) = &view {
                    page(view, "opening", "");
                }
                // Stay until the new Parzi is up, so nothing blinks in between.
                let (started, app) = (proxy.clone(), job.app());
                std::thread::spawn(move || {
                    wait_for(&app, true, START_WAIT);
                    let _ = started.send_event(Msg::Started);
                });
            }
            Event::UserEvent(Msg::Started) => {
                let last = proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(OPENING_FOR);
                    let _ = last.send_event(Msg::Quit);
                });
            }
            Event::UserEvent(Msg::Installed(Err(why))) => {
                installing = false;
                if let Some(view) = &view {
                    page(view, job.failed(), &why);
                }
            }
            Event::UserEvent(Msg::Open) => {
                open_app(&job.app());
                let _ = proxy.send_event(Msg::Quit);
            }
            Event::UserEvent(Msg::Drag) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(Msg::Quit) => {
                window.set_visible(false);
                drop(view.take());
                if matches!(job, Job::Install) {
                    clean_up(&dir);
                }
                *flow = ControlFlow::Exit;
            }
            // Stopping halfway would leave a half-written install, and the
            // silent installer keeps going regardless of this window.
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } if !installing => {
                let _ = proxy.send_event(Msg::Quit);
            }
            _ => {}
        }
    });
}
