//! Setting Parzi up on a remote machine: the key, the probe, getting the
//! binary there, and the spec it runs.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use base64::Engine as _;
use parzi_core::brain::Vault;
use parzi_core::config::ParziConfig;
use serde::Serialize;
use serde_json::{json, Value};

use super::{
    last_line, save, sh_quote, unreachable, Askpass, Link, Saved, Target, Transport, CONNECT,
    DOWNLOAD, MAX_SPEC_NOTES_BYTES, RELEASES, SETUP_WAIT, STEP,
};
use crate::provision::{self, Spec, SpecNote, Step, SPEC_VERSION};

fn parzi_key() -> Result<PathBuf, String> {
    Ok(parzi_core::paths::parzi_dir()
        .map_err(|e| e.to_string())?
        .join("ssh")
        .join("id_ed25519"))
}

async fn ensure_key() -> Result<(PathBuf, String), String> {
    let key = parzi_key()?;
    let public = key.with_extension("pub");
    if !key.exists() || !public.exists() {
        if let Some(dir) = key.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "desktop".into());
        let comment = format!(
            "parzi@{}",
            host.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
        );
        let mut cmd = tokio::process::Command::new("ssh-keygen");
        cmd.args(["-q", "-t", "ed25519", "-N", "", "-C", &comment, "-f"])
            .arg(&key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(parzi_providers::process::CREATE_NO_WINDOW);
        let out = cmd
            .output()
            .await
            .map_err(|e| format!("could not run ssh-keygen: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "ssh-keygen failed: {}",
                last_line(&String::from_utf8_lossy(&out.stderr))
            ));
        }
    }
    let line = std::fs::read_to_string(&public)
        .map_err(|e| format!("could not read {}: {e}", public.display()))?
        .trim()
        .to_string();
    let safe = line.split_whitespace().count() >= 2
        && line
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " +/=@._:-".contains(c));
    if !safe {
        return Err(format!(
            "{} does not look like a public key",
            public.display()
        ));
    }
    Ok((key, line))
}

pub(super) fn authorize_script(public: &str) -> String {
    let key = sh_quote(public);
    format!(
        "umask 077\n\
         mkdir -p \"$HOME/.ssh\" && chmod 700 \"$HOME/.ssh\"\n\
         touch \"$HOME/.ssh/authorized_keys\" && chmod 600 \"$HOME/.ssh/authorized_keys\"\n\
         grep -qxF {key} \"$HOME/.ssh/authorized_keys\" || printf '%s\\n' {key} >> \"$HOME/.ssh/authorized_keys\"\n"
    )
}

const PROBE: &str = r#"echo "os=$(uname -s)"
echo "arch=$(uname -m)"
if command -v curl >/dev/null 2>&1; then echo fetch=curl; elif command -v wget >/dev/null 2>&1; then echo fetch=wget; else echo fetch=none; fi
if systemctl --user show-environment >/dev/null 2>&1; then echo systemd=yes; else echo systemd=no; fi
echo "have=$("$HOME/.local/bin/parzi" --version 2>/dev/null)"
"#;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Probe {
    pub os: String,
    pub arch: String,
    pub fetch: String,
    pub systemd: bool,
    pub have: String,
}

impl Probe {
    pub(super) fn parse(out: &str) -> Self {
        let mut p = Self::default();
        for line in out.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim() {
                "os" => p.os = v,
                "arch" => p.arch = v,
                "fetch" => p.fetch = v,
                "systemd" => p.systemd = v == "yes",
                "have" => p.have = v,
                _ => {}
            }
        }
        p
    }

    pub fn asset(&self) -> Result<&'static str, String> {
        match (self.os.as_str(), self.arch.as_str()) {
            ("Linux", "x86_64" | "amd64") => Ok("parzi-linux-x64"),
            ("Linux", "aarch64" | "arm64") => Ok("parzi-linux-arm64"),
            ("Linux", other) => Err(format!("ParziOS has no build for {other} yet")),
            (os, _) => Err(format!("ParziOS runs on Linux; this machine is {os}")),
        }
    }
}

pub(super) fn download_script(repo: &str, version: &str, asset: &str, fetch: &str) -> String {
    let url = format!("https://github.com/{repo}/releases/download/v{version}/{asset}");
    let get = if fetch == "wget" {
        "wget -qO \"$2\" \"$1\""
    } else {
        "curl -fsSL \"$1\" -o \"$2\""
    };
    format!(
        "set -u\n\
         dir=\"$HOME/.local/bin\"; mkdir -p \"$dir\"\n\
         tmp=\"$dir/.parzi-download.$$\"\n\
         fetch() {{ {get}; }}\n\
         if ! fetch {url} \"$tmp\"; then rm -f \"$tmp\"; echo 'PARZI-ERR Parzi {version} has no Linux build on GitHub yet'; exit 4; fi\n\
         if ! fetch {url}.sha256 \"$tmp.sha256\"; then rm -f \"$tmp\" \"$tmp.sha256\"; echo 'PARZI-ERR the checksum for Parzi {version} is missing'; exit 4; fi\n\
         want=$(cut -d' ' -f1 \"$tmp.sha256\"); got=$(sha256sum \"$tmp\" | cut -d' ' -f1)\n\
         rm -f \"$tmp.sha256\"\n\
         if [ \"$want\" != \"$got\" ]; then rm -f \"$tmp\"; echo 'PARZI-ERR the download does not match its checksum'; exit 5; fi\n\
         chmod 755 \"$tmp\" && mv -f \"$tmp\" \"$dir/parzi\"\n\
         \"$dir/parzi\" --version\n",
        url = sh_quote(&url),
    )
}

fn upload_script(binary: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(binary);
    let mut wrapped = String::with_capacity(b64.len() + b64.len() / 76 + 1);
    for chunk in b64.as_bytes().chunks(76) {
        wrapped.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        wrapped.push('\n');
    }
    format!(
        "set -u\n\
         dir=\"$HOME/.local/bin\"; mkdir -p \"$dir\"\n\
         tmp=\"$dir/.parzi-upload.$$\"\n\
         base64 -d > \"$tmp\" <<'PARZI_BINARY_END'\n{wrapped}PARZI_BINARY_END\n\
         chmod 755 \"$tmp\" && mv -f \"$tmp\" \"$dir/parzi\"\n\
         \"$dir/parzi\" --version\n"
    )
}

pub(super) fn spec_script(spec_json: &str) -> String {
    let end = format!("PARZI_SPEC_{}", uuid::Uuid::new_v4().simple());
    format!(
        "umask 077\n\
         mkdir -p \"$HOME/.parzi\"\n\
         cat > \"$HOME/.parzi/setup-spec.json\" <<'{end}'\n{spec_json}\n{end}\n"
    )
}

const SETUP: &str =
    "\"$HOME/.local/bin/parzi\" setup --spec \"$HOME/.parzi/setup-spec.json\" --enable --json\n";
const UPGRADE: &str = "\"$HOME/.local/bin/parzi\" setup --enable --json\n";

#[must_use]
pub fn local_spec(with_notes: bool) -> Spec {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    let config = ParziConfig::load().ok().map(provision::portable);
    let mut notes = vec![];
    if with_notes {
        if let Ok(vault) = Vault::open() {
            let (all, _) = vault.catalog();
            let mut bytes = 0;
            for meta in all {
                if meta.folder.is_some() || meta.archived {
                    continue;
                }
                let Ok(text) = vault.read(&meta.path) else {
                    continue;
                };
                bytes += text.len();
                if bytes > MAX_SPEC_NOTES_BYTES {
                    break;
                }
                notes.push(SpecNote {
                    path: meta.path,
                    text,
                });
            }
        }
    }
    Spec {
        version: SPEC_VERSION,
        from: format!("Parzi {} on {host}", env!("CARGO_PKG_VERSION")),
        config,
        notes,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub step: String,
    pub state: &'static str,
    pub detail: String,
}

impl Progress {
    fn new(step: &str, state: &'static str, detail: impl Into<String>) -> Self {
        Self {
            step: step.into(),
            state,
            detail: detail.into(),
        }
    }
}

pub struct SetupOptions {
    pub password: Option<String>,
    pub notes: bool,
    pub binary: Option<PathBuf>,
    pub version: String,
    pub repo: String,
    pub transport: Option<Transport>,
}

impl Default for SetupOptions {
    fn default() -> Self {
        Self {
            password: None,
            notes: true,
            binary: None,
            version: env!("CARGO_PKG_VERSION").into(),
            repo: RELEASES.into(),
            transport: None,
        }
    }
}

pub async fn setup(
    target: Target,
    opts: SetupOptions,
    on: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(Saved, Link), String> {
    let fail = |step: &str, why: String| {
        on(Progress::new(step, "fail", why.clone()));
        Err::<(Saved, Link), String>(why)
    };
    let mut target = target;
    let label = target.label();

    on(Progress::new("connect", "run", format!("Reaching {label}")));
    let mut ssh = opts
        .transport
        .clone()
        .unwrap_or_else(|| Transport::ssh(&target));
    let first = ssh.script("exit 0\n", CONNECT).await;
    let first = match first {
        Err(e) => return fail("connect", e),
        Ok(r) => r,
    };
    if first.ok {
        on(Progress::new(
            "connect",
            "ok",
            format!("{label} accepted your key"),
        ));
    } else {
        let why = first.why();
        if unreachable(&why) {
            return fail("connect", format!("{label} is not reachable ({why})"));
        }
        let Some(pw) = opts.password.as_deref().filter(|p| !p.is_empty()) else {
            return fail(
                "connect",
                format!(
                    "{label} refused the key ({why}). Add the password if this server takes one."
                ),
            );
        };
        let askpass = match Askpass::write(pw) {
            Ok(a) => a,
            Err(e) => return fail("connect", e),
        };
        let with_pw = Transport::with_password(&target, &askpass);
        match with_pw.script("exit 0\n", CONNECT).await {
            Ok(r) if r.ok => {}
            Ok(r) => {
                return fail(
                    "connect",
                    format!("{label} refused that password ({})", r.why()),
                )
            }
            Err(e) => return fail("connect", e),
        }
        on(Progress::new(
            "connect",
            "ok",
            format!("{label} accepted the password"),
        ));

        on(Progress::new(
            "key",
            "run",
            "Adding Parzi's key so it can reconnect without the password",
        ));
        let (key, public) = match ensure_key().await {
            Ok(k) => k,
            Err(e) => return fail("key", e),
        };
        match with_pw.script(&authorize_script(&public), CONNECT).await {
            Ok(r) if r.ok => {}
            Ok(r) => return fail("key", format!("could not add the key ({})", r.why())),
            Err(e) => return fail("key", e),
        }
        drop(askpass);
        target.identity = Some(key);
        ssh = Transport::ssh(&target);
        match ssh.script("exit 0\n", CONNECT).await {
            Ok(r) if r.ok => on(Progress::new("key", "ok", "key login works")),
            Ok(r) => {
                return fail(
                    "key",
                    format!(
                        "the server does not take key logins ({}). ParziOS needs one.",
                        r.why()
                    ),
                )
            }
            Err(e) => return fail("key", e),
        }
    }

    provision_remote(&ssh, &opts, true, on).await?;

    on(Progress::new("link", "run", "Linking this desktop"));
    let link = match Link::open(&ssh).await {
        Ok(l) => l,
        Err(e) => return fail("link", e),
    };
    let version = match link
        .call("health", json!({}), Duration::from_secs(10))
        .await
    {
        Ok(v) => v
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        Err(e) => return fail("link", e),
    };
    let saved = Saved {
        target,
        version: version.clone(),
        linked_at: parzi_core::now_ms_i64(),
    };
    if opts.transport.is_none() {
        if let Err(e) = save(&saved) {
            return fail("link", e);
        }
    }
    on(Progress::new(
        "link",
        "ok",
        format!("linked to Parzi {version} on {label}"),
    ));
    Ok((saved, link))
}

async fn provision_remote(
    ssh: &Transport,
    opts: &SetupOptions,
    with_spec: bool,
    on: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(), String> {
    let fail = |step: &str, why: String| {
        on(Progress::new(step, "fail", why.clone()));
        Err::<(), String>(why)
    };
    on(Progress::new("probe", "run", "Looking at the machine"));
    let probe = match ssh.script(PROBE, CONNECT).await {
        Ok(r) if r.ok => Probe::parse(&r.stdout),
        Ok(r) => return fail("probe", r.why()),
        Err(e) => return fail("probe", e),
    };
    let asset = match probe.asset() {
        Ok(a) => a,
        Err(e) => return fail("probe", e),
    };
    on(Progress::new(
        "probe",
        "ok",
        format!(
            "{} {}{}",
            probe.os,
            probe.arch,
            if probe.systemd {
                ", systemd"
            } else {
                ", no systemd user manager"
            }
        ),
    ));

    let want = format!("parzi {}", opts.version);
    on(Progress::new(
        "install",
        "run",
        format!("Putting Parzi {} there", opts.version),
    ));
    if probe.have.trim() == want && opts.binary.is_none() {
        on(Progress::new(
            "install",
            "ok",
            format!("Parzi {} is already there", opts.version),
        ));
    } else {
        let script = if let Some(path) = &opts.binary {
            match std::fs::read(path) {
                Ok(bytes) => upload_script(&bytes),
                Err(e) => {
                    return fail("install", format!("could not read {}: {e}", path.display()))
                }
            }
        } else {
            if probe.fetch == "none" {
                return fail("install", "the machine has neither curl nor wget".into());
            }
            download_script(&opts.repo, &opts.version, asset, &probe.fetch)
        };
        match ssh.script(&script, DOWNLOAD).await {
            Ok(r) if r.ok => on(Progress::new("install", "ok", last_line(&r.stdout))),
            Ok(r) => return fail("install", r.why()),
            Err(e) => return fail("install", e),
        }
    }

    if with_spec {
        on(Progress::new(
            "spec",
            "run",
            if opts.notes {
                "Sending your settings and brain notes"
            } else {
                "Sending your settings"
            },
        ));
        let spec = local_spec(opts.notes);
        let count = spec.notes.len();
        let body = match serde_json::to_string(&spec) {
            Ok(b) => b,
            Err(e) => return fail("spec", e.to_string()),
        };
        match ssh.script(&spec_script(&body), STEP).await {
            Ok(r) if r.ok => on(Progress::new(
                "spec",
                "ok",
                if opts.notes {
                    format!("settings and {count} notes sent")
                } else {
                    "settings sent".into()
                },
            )),
            Ok(r) => return fail("spec", r.why()),
            Err(e) => return fail("spec", e),
        }
    }

    on(Progress::new("setup", "run", "Setting Parzi up there"));
    let mut failed: Option<String> = None;
    let ran = ssh
        .script_lines(
            if with_spec { SETUP } else { UPGRADE },
            SETUP_WAIT,
            |line| {
                let Ok(step) = serde_json::from_str::<Step>(line) else {
                    return;
                };
                if step.step == "done" || (step.ok && (step.step == "spec" || step.step == "home"))
                {
                    return;
                }
                if !step.ok && failed.is_none() {
                    failed = Some(format!("{}: {}", step.step, step.detail));
                }
                on(Progress::new(
                    &step.step,
                    if step.ok { "ok" } else { "fail" },
                    step.detail,
                ));
            },
        )
        .await;
    match ran {
        Ok(r) if r.ok => on(Progress::new("setup", "ok", "the engine is running")),
        Ok(r) => return fail("setup", failed.unwrap_or_else(|| r.why())),
        Err(e) => return fail("setup", e),
    }
    Ok(())
}

pub async fn upgrade(
    saved: &Saved,
    on: &(dyn Fn(Progress) + Send + Sync),
) -> Result<Saved, String> {
    let ssh = Transport::ssh(&saved.target);
    provision_remote(&ssh, &SetupOptions::default(), false, on).await?;
    let next = Saved {
        version: env!("CARGO_PKG_VERSION").into(),
        ..saved.clone()
    };
    save(&next)?;
    Ok(next)
}
