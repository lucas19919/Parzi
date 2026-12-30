use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use parzi_core::config::Billing;

use crate::process::{self, ps_quote, sh_quote};

pub(crate) const ANTIGRAVITY_VERSION: &str = "1.4.0";
const ANTIGRAVITY_EXE: &str = if cfg!(windows) {
    "agy_acp_server.exe"
} else {
    "agy_acp_server.par"
};
const DONE: &str = "Done. Go back to Parzi.";

pub fn install_script(id: &str) -> Option<String> {
    let win = cfg!(windows);
    Some(match id {
        "claude" if win => "irm https://claude.ai/install.ps1 | iex".into(),
        "claude" => "curl -fsSL https://claude.ai/install.sh | bash".into(),
        "codex" => "npm install -g @openai/codex".into(),
        "opencode" => "npm install -g opencode-ai".into(),
        "grok" if win => "irm https://x.ai/cli/install.ps1 | iex".into(),
        "grok" => "curl -fsSL https://x.ai/cli/install.sh | bash".into(),
        "cursor" if win => "irm 'https://cursor.com/install?win32=true' | iex".into(),
        "cursor" => "curl -fsS https://cursor.com/install | bash".into(),
        "antigravity" => antigravity_install()?,
        _ => return None,
    })
}

pub fn login_script(id: &str, binary: &str, billing: Billing) -> Option<String> {
    let keyed = billing == Billing::ApiKey;
    let (program, args): (&str, &[&str]) = match id {
        "claude" if keyed => ("claude", &["auth", "login", "--console"]),
        "claude" => ("claude", &["auth", "login", "--claudeai"]),
        "codex" if keyed => ("codex", &["login", "--with-api-key"]),
        "codex" => ("codex", &["login"]),
        "opencode" => ("opencode", &["auth", "login"]),
        "grok" => ("grok", &["login"]),
        "cursor" => ("cursor-agent", &["login"]),
        _ => return None,
    };
    let chosen = if binary.trim().is_empty() {
        program
    } else {
        binary
    };
    let path = process::resolve(chosen).unwrap_or_else(|| PathBuf::from(chosen));
    Some(format!("{} {}", invoke(&path), args.join(" ")))
}

pub(crate) fn antigravity_program() -> Option<PathBuf> {
    let base = parzi_core::paths::parzi_dir()
        .ok()?
        .join("agents")
        .join("antigravity");
    let mut best: Option<(Vec<u32>, PathBuf)> = None;
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let exe = entry.path().join(ANTIGRAVITY_EXE);
        if !exe.is_file() {
            continue;
        }
        let key = version_key(&entry.file_name().to_string_lossy());
        if best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, exe));
        }
    }
    best.map(|(_, exe)| exe)
}

/// Where the Antigravity app keeps what it does for Parzi, apart from the person's own use of it.
pub(crate) const AGY_HOME: &str = "antigravity-parzi";
/// The first version Parzi was tried with that takes a session's own folders.
const AGY_SERVES_FROM: &str = "1.6.5";
/// Its own default lets edits and commands through. Parzi's modes decide that, so it asks.
const AGY_SETTINGS: &str = r#"{
  "agentMode": "default",
  "toolPermission": "request-review",
  "allowNonWorkspaceAccess": false,
  "permissions": { "allow": [], "ask": ["write_file(*)", "command(*)"] }
}
"#;

pub(crate) fn write_agy_settings() -> std::io::Result<()> {
    let home = dirs::home_dir().ok_or_else(|| std::io::Error::other("no home folder"))?;
    let dir = home.join(".gemini").join(AGY_HOME);
    let file = dir.join("settings.json");
    if std::fs::read_to_string(&file).is_ok_and(|had| had == AGY_SETTINGS) {
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    parzi_core::atomic_write(&file, AGY_SETTINGS.as_bytes())
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// Whether `program` is the Antigravity app, at a version that serves ACP as Parzi needs it.
pub(crate) fn serves_acp(program: &Path) -> bool {
    program.file_stem().is_some_and(|n| n == "agy")
        && app_version(program).is_some_and(|v| version_key(&v) >= version_key(AGY_SERVES_FROM))
}

/// What `--version` says, asked again only when the program changed.
pub(crate) fn app_version(program: &Path) -> Option<String> {
    type Known = HashMap<(PathBuf, SystemTime), Option<String>>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let changed = std::fs::metadata(program).ok()?.modified().ok()?;
    let mut known = KNOWN.lock().ok()?;
    known
        .get_or_insert_with(HashMap::new)
        .entry((program.to_path_buf(), changed))
        .or_insert_with(|| {
            let out = process::quick(program, &["--version"], Duration::from_secs(10))?;
            let v = out.trim().trim_start_matches('v').to_string();
            v.starts_with(|c: char| c.is_ascii_digit()).then_some(v)
        })
        .clone()
}

pub(crate) fn installed_version(program: &Path) -> Option<String> {
    let name = program.parent()?.file_name()?.to_string_lossy().to_string();
    name.chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
        .then_some(name)
}

pub(crate) fn version_key(name: &str) -> Vec<u32> {
    name.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn invoke(program: &Path) -> String {
    let p = program.display().to_string();
    if cfg!(windows) {
        format!("& {}", ps_quote(&p))
    } else {
        sh_quote(&p)
    }
}

fn antigravity_install() -> Option<String> {
    let (folder, platform) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => ("windows", "windows-arm64"),
        ("windows", _) => ("windows", "windows-x86_64"),
        ("macos", "aarch64") => ("macos", "darwin-arm64"),
        ("macos", _) => ("macos", "darwin-x86_64"),
        _ => return None,
    };
    let url = format!(
        "https://dl.google.com/agy-extensions/releases/{folder}/agy-acp-server-{ANTIGRAVITY_VERSION}-{platform}.zip"
    );
    let dir = parzi_core::paths::parzi_dir()
        .ok()?
        .join("agents")
        .join("antigravity")
        .join(ANTIGRAVITY_VERSION)
        .display()
        .to_string();
    Some(antigravity_script(cfg!(windows), &url, &dir))
}

fn antigravity_script(windows: bool, url: &str, dir: &str) -> String {
    if windows {
        let dir = ps_quote(dir);
        format!(
            "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; \
             $zip = Join-Path $env:TEMP 'antigravity-acp.zip'; \
             Write-Host 'Downloading Google Antigravity (about 120 MB)...'; \
             Invoke-WebRequest -UseBasicParsing -Uri '{url}' -OutFile $zip; \
             Expand-Archive -Force -Path $zip -DestinationPath {dir}; \
             Remove-Item $zip; Write-Host '{DONE}'"
        )
    } else {
        let zip = sh_quote(&format!("{dir}/antigravity-acp.zip"));
        let exe = sh_quote(&format!("{dir}/{ANTIGRAVITY_EXE}"));
        let dir = sh_quote(dir);
        format!(
            "mkdir -p {dir} && curl -fL '{url}' -o {zip} && \
             unzip -o -q {zip} -d {dir} && \
             chmod +x {exe} && rm -f {zip} && echo '{DONE}'"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_an_official_install() {
        let antigravity = cfg!(any(windows, target_os = "macos"));
        for id in crate::PROVIDERS {
            if *id == "acp" || (*id == "antigravity" && !antigravity) {
                assert!(install_script(id).is_none());
                continue;
            }
            let script = install_script(id).unwrap_or_else(|| panic!("{id}"));
            assert!(!script.contains('"'), "{id}: {script}");
        }
        if antigravity {
            let script = install_script("antigravity").unwrap();
            assert!(
                script.contains("dl.google.com/agy-extensions/releases/"),
                "{script}"
            );
            // Deliberate pin: a newer server brings the newest Google models.
            // Bump ANTIGRAVITY_VERSION (and this) when Google ships one.
            assert!(script.contains("agy-acp-server-1.4.0-"), "{script}");
        }
    }

    #[test]
    fn logins_run_the_agents_own_command_and_antigravity_signs_in_over_acp() {
        let sub = Billing::Subscription;
        assert!(login_script("codex", "", sub).unwrap().ends_with(" login"));
        assert!(login_script("cursor", "", sub).unwrap().ends_with(" login"));
        assert!(login_script("antigravity", "", sub).is_none());
    }

    #[test]
    fn signing_in_asks_for_what_the_agent_is_set_to_bill() {
        let (sub, key) = (Billing::Subscription, Billing::ApiKey);
        assert!(login_script("claude", "", sub)
            .unwrap()
            .ends_with("--claudeai"));
        assert!(login_script("claude", "", key)
            .unwrap()
            .ends_with("--console"));
        assert!(login_script("codex", "", key)
            .unwrap()
            .ends_with("--with-api-key"));
    }

    #[test]
    fn quotes_in_a_path_cannot_end_the_string() {
        let line = invoke(Path::new("C:/it's/agent.cmd"));
        if cfg!(windows) {
            assert_eq!(line, "& 'C:/it''s/agent.cmd'");
        } else {
            assert_eq!(line, r"'C:/it'\''s/agent.cmd'");
        }
    }

    #[test]
    fn typographic_quotes_cannot_end_a_powershell_string() {
        assert_eq!(ps_quote("it's"), "'it''s'");
        assert_eq!(
            ps_quote("a\u{2018}b\u{2019}c\u{201A}d\u{201B}e"),
            "'a\u{2018}\u{2018}b\u{2019}\u{2019}c\u{201A}\u{201A}d\u{201B}\u{201B}e'"
        );
        let script = antigravity_script(true, "https://x/a.zip", "C:/Users/O\u{2019}Neil/agy");
        assert!(
            script.contains("-DestinationPath 'C:/Users/O\u{2019}\u{2019}Neil/agy'"),
            "{script}"
        );
    }

    #[test]
    fn the_unix_install_never_touches_a_shared_tmp_name() {
        let script = antigravity_script(false, "https://x/a.zip", "/home/o'neil/.parzi/agy");
        assert!(!script.contains("/tmp/"), "{script}");
        assert!(
            script.contains(r"-o '/home/o'\''neil/.parzi/agy/antigravity-acp.zip'"),
            "{script}"
        );
        assert!(!script.contains('"'), "{script}");
    }

    #[test]
    fn the_newest_installed_version_wins() {
        assert!(version_key("1.10.0") > version_key("1.9.2"));
        assert_eq!(
            installed_version(Path::new("/x/agents/antigravity/1.3.0/agy")).as_deref(),
            Some("1.3.0")
        );
        assert_eq!(installed_version(Path::new("/usr/bin/agy")), None);
    }
}
