use super::install::{authorize_script, download_script, spec_script};
use super::*;

#[test]
fn targets_are_single_words_and_ports_parse() {
    let t = Target::parse(" claw ", "gpu-box").unwrap();
    assert_eq!(t.label(), "claw@gpu-box");
    let t = Target::parse("claw", "10.0.0.5:2222").unwrap();
    assert_eq!((t.host.as_str(), t.port), ("10.0.0.5", Some(2222)));
    assert_eq!(Target::parse("a", "fe80::1").unwrap().port, None);
    assert!(Target::parse("", "h").is_err());
    assert!(Target::parse("a b", "h").is_err());
    assert!(Target::parse("a", "-oProxyCommand=x").is_err());
    assert!(Target::parse("-l", "h").is_err());
    assert!(Target::parse("a", "h:99999").is_err());
}

#[test]
fn quoting_survives_the_shells() {
    assert_eq!(sh_quote("it's"), r"'it'\''s'");
    assert_eq!(batch_escape("100%"), "100%%");
    assert_eq!(
        batch_escape("a&b|c<d>e^f\"g(h)"),
        "a^&b^|c^<d^>e^^f^\"g^(h^)"
    );
}

#[test]
fn the_probe_names_a_release_asset() {
    let p = Probe::parse("os=Linux\narch=x86_64\nfetch=curl\nsystemd=yes\nhave=parzi 0.1.22\n");
    assert_eq!(p.asset().unwrap(), "parzi-linux-x64");
    assert!(p.systemd);
    assert_eq!(p.have, "parzi 0.1.22");
    assert!(Probe::parse("os=Darwin\narch=arm64").asset().is_err());
    assert!(Probe::parse("os=Linux\narch=riscv64").asset().is_err());
}

#[test]
fn the_terminal_line_asks_for_a_tty_and_allows_prompts() {
    let t = Target::parse("claw", "box:2222").unwrap();
    let args = Transport::ssh(&t)
        .terminal_args("~/.local/bin/parzi agent login claude")
        .unwrap();
    assert_eq!(args[..2], ["ssh".to_string(), "-t".to_string()]);
    assert!(!args.iter().any(|a| a == "BatchMode=yes" || a == "-T"));
    assert!(args.windows(2).any(|w| w[0] == "-p" && w[1] == "2222"));
    assert_eq!(
        args.last().unwrap(),
        "~/.local/bin/parzi agent login claude"
    );
    assert!(Transport::custom("wsl.exe", &[])
        .terminal_args("x")
        .is_none());
}

#[test]
fn scripts_quote_what_they_embed() {
    let s = authorize_script("ssh-ed25519 AAAAC3Nz parzi@box");
    assert!(s.contains("grep -qxF 'ssh-ed25519 AAAAC3Nz parzi@box'"));
    let s = download_script("o/r", "1.2.3", "parzi-linux-x64", "curl");
    assert!(s.contains("'https://github.com/o/r/releases/download/v1.2.3/parzi-linux-x64'"));
    assert!(s.contains("sha256sum"));
    let s = spec_script("{\"version\":1}");
    assert!(s.contains("{\"version\":1}"));
    assert!(s.starts_with("umask 077"));
}
