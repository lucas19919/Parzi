use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Opener {
    pub(crate) program: &'static str,
    pub(crate) args: Vec<OsString>,
    pub(crate) wait: bool,
}

#[cfg(windows)]
pub(crate) const OPEN: (&str, &[&str]) = ("rundll32", &["url.dll,FileProtocolHandler"]);
#[cfg(target_os = "macos")]
pub(crate) const OPEN: (&str, &[&str]) = ("open", &[]);
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const OPEN: (&str, &[&str]) = ("xdg-open", &[]);

pub(crate) fn open_with_default(target: OsString) -> Opener {
    Opener {
        program: OPEN.0,
        args: OPEN.1.iter().map(OsString::from).chain([target]).collect(),
        wait: true,
    }
}

#[cfg(windows)]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let args = if root {
        vec![full.into()]
    } else {
        vec!["/select,".into(), full.into()]
    };
    Opener {
        program: "explorer.exe",
        args,
        wait: false,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let args = if root {
        vec![full.into()]
    } else {
        vec!["-R".into(), full.into()]
    };
    Opener {
        program: "open",
        args,
        wait: true,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn reveal(full: &Path, root: bool) -> Opener {
    let dir = if root {
        full
    } else {
        full.parent().unwrap_or(full)
    };
    Opener {
        program: "xdg-open",
        args: vec![dir.into()],
        wait: true,
    }
}

pub(crate) fn launch(o: &Opener) -> Result<(), String> {
    let mut cmd = std::process::Command::new(o.program);
    cmd.args(&o.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
    }
    if !o.wait {
        return cmd
            .spawn()
            .map(drop)
            .map_err(|e| format!("couldn't start {}: {e}", o.program));
    }
    let status = cmd
        .status()
        .map_err(|e| format!("couldn't start {}: {e}", o.program))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} couldn't open it", o.program))
    }
}
