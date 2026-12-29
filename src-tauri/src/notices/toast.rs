//! Windows notifications. A thread of its own talks to Windows, so neither
//! the window's thread nor a command ever waits for it. Clicks come back
//! through a COM object registered under Parzi's name: that is the one way
//! that also works from the notification centre and carries typed text.
#![allow(unsafe_code, reason = "COM, the registry and the foreground window")]

use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;

use tokio::sync::oneshot;
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, ERROR_SUCCESS, HWND};
use windows::Win32::System::Com::{
    CoInitializeEx, CoRegisterClassObject, IClassFactory, IClassFactory_Impl, CLSCTX_LOCAL_SERVER,
    COINIT_MULTITHREADED, REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl,
    NOTIFICATION_USER_INPUT_DATA,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
};

use super::{xml, Click, Notice};

pub type OnClick = Arc<dyn Fn(Click) + Send + Sync>;

/// Parzi's answer object. The dev app, which runs beside it, has its own.
const CLSID: GUID = GUID::from_u128(0x6f1d_2c0a_93b4_4d57_8f0e_2b7a_51c9_e604);
const CLSID_DEV: GUID = GUID::from_u128(0x6f1d_2c0a_93b4_4d57_8f0e_2b7a_51c9_e605);
const GROUP: &str = "agents";
const ICON: &[u8] = include_bytes!("../../icons/128x128.png");

enum Job {
    Show(Box<Notice>, oneshot::Sender<bool>),
    Clear(String),
    ClearAll(mpsc::Sender<()>),
    Allowed(oneshot::Sender<bool>),
}

static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

pub fn is_foreground(window: isize) -> bool {
    unsafe { GetForegroundWindow() == HWND(window as *mut core::ffi::c_void) }
}

pub fn start(app_id: String, name: String, on_click: OnClick) {
    let (tx, rx) = mpsc::channel();
    if JOBS.set(tx).is_err() {
        return;
    }
    let spawned =
        std::thread::Builder::new()
            .name("notices".into())
            .spawn(move || match Desk::open(&app_id, &name, on_click) {
                Ok(desk) => desk.work(&rx),
                // The jobs' senders drop with `rx`, which reads as "off".
                Err(e) => tracing::warn!("no notifications: {e}"),
            });
    if let Err(e) = spawned {
        tracing::warn!("no notifications: {e}");
    }
}

async fn asked(job: impl FnOnce(oneshot::Sender<bool>) -> Job) -> bool {
    let (tx, rx) = oneshot::channel();
    let sent = JOBS.get().is_some_and(|j| j.send(job(tx)).is_ok());
    // Windows answers in milliseconds; the page's own notice must not wait
    // for it when it does not.
    sent && matches!(
        tokio::time::timeout(Duration::from_secs(3), rx).await,
        Ok(Ok(true))
    )
}

pub async fn show(n: Notice) -> bool {
    asked(|tx| Job::Show(Box::new(n), tx)).await
}

pub async fn allowed() -> bool {
    asked(Job::Allowed).await
}

pub fn clear(id: String) {
    if let Some(jobs) = JOBS.get() {
        let _ = jobs.send(Job::Clear(id));
    }
}

/// Waits a moment for it: Parzi is closing.
pub fn clear_all() {
    let (tx, rx) = mpsc::channel();
    if JOBS
        .get()
        .is_some_and(|j| j.send(Job::ClearAll(tx)).is_ok())
    {
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
}

struct Desk {
    app_id: HSTRING,
    notifier: ToastNotifier,
}

impl Desk {
    fn open(app_id: &str, name: &str, on_click: OnClick) -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let clsid = if app_id.rsplit('.').next() == Some("dev") {
            CLSID_DEV
        } else {
            CLSID
        };
        serve_clicks(&clsid, on_click)?;
        introduce(app_id, name, &clsid)?;
        let app_id = HSTRING::from(app_id);
        let desk = Self {
            notifier: ToastNotificationManager::CreateToastNotifierWithId(&app_id)?,
            app_id,
        };
        // Left by a Parzi that was ended: nobody waits for those answers.
        desk.clear_all();
        Ok(desk)
    }

    fn work(self, jobs: &mpsc::Receiver<Job>) {
        while let Ok(job) = jobs.recv() {
            match job {
                Job::Show(n, told) => {
                    let sent = self.allowed()
                        && self
                            .show(&n)
                            .inspect_err(|e| tracing::warn!("notification not shown: {e}"))
                            .is_ok();
                    let _ = told.send(sent);
                }
                Job::Clear(id) => self.clear(&id),
                Job::ClearAll(done) => {
                    self.clear_all();
                    let _ = done.send(());
                }
                Job::Allowed(told) => {
                    let _ = told.send(self.allowed());
                }
            }
        }
    }

    /// Windows says so only once the app has a place in its list; before
    /// that it has no setting that could be off.
    fn allowed(&self) -> bool {
        self.notifier
            .Setting()
            .map_or(true, |s| s == NotificationSetting::Enabled)
    }

    fn show(&self, n: &Notice) -> Result<()> {
        self.notifier.Show(&build(n)?)
    }

    fn clear(&self, id: &str) {
        let _ = ToastNotificationManager::History().and_then(|h| {
            h.RemoveGroupedTagWithId(
                &HSTRING::from(xml::tag(id)),
                &HSTRING::from(GROUP),
                &self.app_id,
            )
        });
    }

    fn clear_all(&self) {
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&self.app_id));
    }
}

fn build(n: &Notice) -> Result<ToastNotification> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml::toast(n)))?;
    let t = ToastNotification::CreateToastNotification(&doc)?;
    t.SetTag(&HSTRING::from(xml::tag(&n.id)))?;
    t.SetGroup(&HSTRING::from(GROUP))?;
    Ok(t)
}

/// Tells Windows Parzi's name, its icon and who takes the clicks.
fn introduce(app_id: &str, name: &str, clsid: &GUID) -> Result<()> {
    let id = format!("{{{clsid:?}}}");
    let app = format!(r"Software\Classes\AppUserModelId\{app_id}");
    set(&app, "DisplayName", name)?;
    set(&app, "CustomActivator", &id)?;
    if let Some(icon) = icon_file() {
        set(&app, "IconUri", &icon)?;
    }
    if let Ok(exe) = std::env::current_exe() {
        set(
            &format!(r"Software\Classes\CLSID\{id}\LocalServer32"),
            "",
            &format!("\"{}\"", exe.display()),
        )?;
    }
    Ok(())
}

fn icon_file() -> Option<String> {
    let path = parzi_core::paths::parzi_dir()
        .ok()?
        .join("cache")
        .join("notice-icon.png");
    if std::fs::metadata(&path).map_or(0, |m| m.len()) != ICON.len() as u64 {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, ICON).ok()?;
    }
    Some(path.display().to_string())
}

fn set(key: &str, name: &str, value: &str) -> Result<()> {
    let text = HSTRING::from(value);
    let bytes = u32::try_from((text.len() + 1) * 2).unwrap_or(0);
    let done = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            bytes,
        )
    };
    if done == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(done.to_hresult().into())
    }
}

/// Takes the clicks for as long as Parzi runs.
fn serve_clicks(clsid: &GUID, on_click: OnClick) -> Result<u32> {
    let factory: IClassFactory = Factory(on_click).into();
    unsafe { CoRegisterClassObject(clsid, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) }
}

#[implement(IClassFactory)]
struct Factory(OnClick);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        object: *mut *mut core::ffi::c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let taker: INotificationActivationCallback = Taker(self.0.clone()).into();
        unsafe { taker.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Taker(OnClick);

impl INotificationActivationCallback_Impl for Taker_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        arguments: &PCWSTR,
        data: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> Result<()> {
        if arguments.is_null() {
            return Ok(());
        }
        let raw = unsafe { arguments.to_string() }.unwrap_or_default();
        // Something else than a click on one of ours.
        let Ok(mut click) = serde_json::from_str::<Click>(&raw) else {
            return Ok(());
        };
        if !data.is_null() {
            let typed = unsafe { std::slice::from_raw_parts(data, count as usize) };
            for d in typed {
                if d.Key.is_null() || d.Value.is_null() {
                    continue;
                }
                if unsafe { d.Key.to_string() }.is_ok_and(|k| k == xml::REPLY) {
                    click.text = unsafe { d.Value.to_string() }.unwrap_or_default();
                }
            }
        }
        (self.0)(click);
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
