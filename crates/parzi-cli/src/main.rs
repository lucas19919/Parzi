use anyhow::{Context, Result};
use clap::{ArgGroup, CommandFactory, Parser, Subcommand};
use parzi_core::config::ParziConfig;
use parzi_core::paths;
use parzi_core::store::SessionStore;
use serde_json::json;

mod doctor;
mod remote;
mod session;
mod setup;
mod tab;
mod window;

use doctor::{cmd_doctor, cmd_providers};
use remote::{cmd_devices, cmd_gateway, cmd_remote};
use session::{cmd_approval, cmd_session};
use setup::{cmd_agent, cmd_init, cmd_serve, cmd_setup};
use tab::{cmd_open, cmd_tab};

#[derive(Parser)]
#[command(name = "parzi", version, about = "Lean agent harness")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = "Create ~/.parzi (never overwrites)")]
    Init,
    #[command(about = "Health: config, agents, the window, parzi serve")]
    Doctor {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Where each agent stands. Spends no quota")]
    Providers {
        #[arg(help = "claude, codex, opencode, grok, antigravity, cursor")]
        provider: Option<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Sessions")]
    Session {
        #[command(subcommand)]
        action: SessionCmd,
    },
    #[command(about = "Tabs in the open window, and the pages in them")]
    Tab {
        #[command(subcommand)]
        action: TabCmd,
    },
    #[command(about = "Show something in the open window")]
    Open {
        #[command(subcommand)]
        what: OpenCmd,
        #[arg(long, global = true, help = "Open it without switching to it")]
        background: bool,
        #[arg(long, global = true, help = "Also bring the window to the front")]
        raise: bool,
    },
    #[command(
        about = "Connector tools from a session's shell: list, tools <connector>, call <connector> <tool> [json|-]"
    )]
    Connector {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "A notification in the open window")]
    Notify {
        #[arg(required = true)]
        text: Vec<String>,
        #[arg(long, help = "The session it is about: the notice opens it")]
        session: Option<String>,
    },
    #[command(about = "What the open window shows: tabs, folder, running sessions")]
    State {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Screenshot of the open window as a JPEG")]
    Screenshot {
        #[arg(long, help = "Where to save it. Default: ~/.parzi/shots/cli/")]
        out: Option<std::path::PathBuf>,
    },
    #[command(about = "Follow runs, approvals and tabs as they happen. Ctrl-C stops")]
    Watch {
        #[arg(long, help = "Only this session")]
        session: Option<String>,
        #[arg(long, help = "One JSON object per line")]
        json: bool,
    },
    #[command(about = "Run the engine with no window. Listens on 127.0.0.1")]
    Serve,
    #[command(about = "Set this machine up for ParziOS: ~/.parzi, a spec, the engine")]
    Setup {
        #[arg(
            long,
            help = "Settings and notes sent by the desktop. Deleted once applied"
        )]
        spec: Option<std::path::PathBuf>,
        #[arg(long, help = "Install and start the engine as a user service")]
        enable: bool,
        #[arg(long, help = "One JSON line per step")]
        json: bool,
    },
    #[command(about = "Relay newline JSON on stdio to parzi serve. Parzi runs this over SSH")]
    Rpc,
    #[command(about = "Tool calls waiting for a yes, in the window or on parzi serve")]
    Approval {
        #[command(subcommand)]
        action: ApprovalCmd,
    },
    #[command(about = "Install an agent or sign in to it, on this machine")]
    Agent {
        #[command(subcommand)]
        action: AgentCmd,
    },
    #[command(about = "ParziOS on another machine, over your SSH")]
    Remote {
        #[command(subcommand)]
        action: RemoteCmd,
    },
    #[command(about = "The door phones and other devices use into parzi serve")]
    Gateway {
        #[command(subcommand)]
        action: GatewayCmd,
    },
    #[command(about = "Devices paired with this machine's engine, such as a phone")]
    Devices {
        #[command(subcommand)]
        action: DevicesCmd,
    },
}

#[derive(Subcommand)]
enum GatewayCmd {
    #[command(about = "Turn the gateway on. It listens on this machine only unless --lan")]
    On {
        #[arg(long, help = "Open it to the local network, unencrypted")]
        lan: bool,
        #[arg(long, help = "The port. Default 7337")]
        port: Option<u16>,
    },
    #[command(about = "Turn the gateway off")]
    Off,
    #[command(about = "Whether the gateway is on, and where")]
    Status,
}

#[derive(Subcommand)]
enum DevicesCmd {
    #[command(about = "Paired devices and when each was last seen")]
    List,
    #[command(about = "Pair a device and print its token, shown only this once")]
    Add {
        #[arg(help = "A name you will recognise, like \"Pixel\"")]
        name: String,
        #[arg(long, default_value = "operate", help = "read, operate or admin")]
        scope: String,
    },
    #[command(about = "Unpair a device by id or name; its token stops working")]
    Revoke { which: String },
}

#[derive(Subcommand)]
enum AgentCmd {
    #[command(about = "Run the vendor's official installer")]
    Install {
        #[arg(help = "claude, codex, opencode, grok, antigravity, cursor")]
        provider: String,
    },
    #[command(about = "Sign in with the agent's own login")]
    Login { provider: String },
}

#[derive(Subcommand)]
enum RemoteCmd {
    #[command(about = "Install Parzi on a Linux machine and link to it. Needs key login")]
    Setup {
        #[arg(help = "user@host or user@host:port")]
        target: String,
        #[arg(long, help = "Keep brain notes on this machine")]
        no_notes: bool,
        #[arg(
            long,
            help = "Upload this Linux build instead of downloading the release"
        )]
        binary: Option<std::path::PathBuf>,
    },
    #[command(about = "The linked remote and whether its engine answers")]
    Status,
    #[command(about = "Send one op to the remote engine and print the reply")]
    Call {
        op: String,
        #[arg(help = "JSON object with the op's fields")]
        body: Option<String>,
    },
    #[command(about = "Sync brain notes, settings and this machine's sessions with the remote")]
    Sync,
    #[command(about = "Unlink this machine from the remote")]
    Forget,
}

#[derive(Subcommand)]
enum SessionCmd {
    #[command(about = "Newest first")]
    List {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Metadata and the transcript")]
    Show {
        id: String,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Transcript to stdout")]
    Export { id: String },
    #[command(
        about = "`new` starts a session. An id continues one. Streams the reply; Ctrl-C stops the run"
    )]
    Send {
        target: String,
        #[arg(required = true)]
        message: Vec<String>,
        #[arg(
            long,
            help = "Agent and model: `claude`, `claude/opus`. Needed for a new session"
        )]
        model: Option<String>,
        #[arg(
            long,
            help = "Folder the agent works in. Default: the current directory"
        )]
        cwd: Option<String>,
        #[arg(
            long,
            help = "Approve tool calls without asking. With the window open, you confirm this there"
        )]
        yes: bool,
        #[arg(
            long,
            default_value = "medium",
            help = "low | medium | high | extra | ultra, or the agent's own word"
        )]
        effort: String,
    },
    #[command(about = "Fork a transcript into a new session")]
    Fork {
        id: String,
        #[arg(long)]
        at: Option<usize>,
    },
    #[command(about = "Cancel a live run")]
    Kill { id: String },
    #[command(about = "Rename a session")]
    Rename { id: String, title: String },
    #[command(about = "Delete a session and its transcript")]
    Delete { id: String },
}

#[derive(Subcommand)]
enum ApprovalCmd {
    #[command(about = "Tool calls waiting for a yes")]
    List {
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Allow one. With the window open it asks you to confirm there; a key prefix works in the window"
    )]
    Allow { key: String },
    #[command(about = "Deny one")]
    Deny { key: String },
}

#[derive(Subcommand)]
enum OpenCmd {
    #[command(about = "A session, in its own tab")]
    Session { id: String },
    #[command(about = "Settings: general, providers, connections or appearance")]
    Settings { section: Option<String> },
    #[command(about = "The home tab")]
    Home,
    #[command(about = "A web page")]
    Url { url: String },
}

#[derive(Subcommand)]
enum TabCmd {
    List {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Open a URL, or switch to the tab that already has it")]
    Open {
        url: String,
        #[arg(long, help = "Open it without switching to it")]
        background: bool,
        #[arg(long, help = "Also bring the window to the front")]
        raise: bool,
    },
    Focus {
        id: String,
        #[arg(long, help = "Also bring the window to the front")]
        raise: bool,
    },
    Close {
        id: String,
    },
    #[command(about = "A page's text and controls")]
    Read {
        #[arg(long)]
        tab: Option<String>,
        #[arg(long, help = "Where the text starts, in characters")]
        offset: Option<u64>,
        #[arg(long, help = "How much text, 200 to 20000 characters (default 4000)")]
        limit: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Click a control by its text or a CSS selector")]
    #[command(group(ArgGroup::new("target").required(true).args(["text", "selector"])))]
    Click {
        text: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Type into a field: by its label, a CSS selector, or the focused one")]
    Type {
        text: String,
        #[arg(long)]
        field: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long, help = "Add to the text instead of replacing it")]
        append: bool,
        #[arg(long, help = "Then press Enter once")]
        submit: bool,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Press a key: Enter, Tab, Escape, ArrowDown, a letter, ctrl+a")]
    Press {
        key: String,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Choose an option in a dropdown")]
    Select {
        option: String,
        #[arg(long)]
        field: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Scroll: down, up, top or bottom, or to an element")]
    Scroll {
        #[arg(default_value = "down", value_parser = ["down", "up", "top", "bottom"])]
        to: String,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Wait for a CSS selector or a text to show up (or go)")]
    #[command(group(ArgGroup::new("what").required(true).args(["selector", "text"])))]
    Wait {
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long, help = "Wait until it is gone instead")]
        gone: bool,
        #[arg(long, default_value_t = 10, help = "Seconds, at most 60")]
        timeout: u64,
        #[arg(long)]
        tab: Option<String>,
    },
    #[command(about = "Screenshot a page as a JPEG")]
    Shot {
        #[arg(long)]
        tab: Option<String>,
        #[arg(long, help = "Where to save it. Default: ~/.parzi/shots/cli/")]
        out: Option<std::path::PathBuf>,
    },
}

/// Double-clicked on Windows, the usage text flashes up and the window closes,
/// which looks like a broken installer. So with nothing to do at an interactive
/// console it says what it is and waits. Scripts and pipes still get plain usage.
fn opened_with_nothing_to_do() -> bool {
    use std::io::IsTerminal;
    cfg!(windows)
        && std::env::args_os().len() == 1
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

fn explain_and_wait() -> Result<()> {
    Cli::command().print_help()?;
    println!("\n\nThis is Parzi's command-line tool, not the app. Nothing was installed.");
    println!("To install Parzi, download Parzi-Setup.exe:");
    println!("  https://github.com/lucas19919/Parzi/releases/latest/download/Parzi-Setup.exe\n");
    println!("Press Enter to close.");
    std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    if opened_with_nothing_to_do() {
        return explain_and_wait();
    }
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_writer(std::io::stderr)
        .init();
    match cli.cmd {
        Cmd::Init => cmd_init(),
        Cmd::Doctor { json } => cmd_doctor(json).await,
        Cmd::Providers { provider, json } => cmd_providers(provider.as_deref(), json).await,
        Cmd::Session { action } => cmd_session(action).await,
        Cmd::Tab { action } => cmd_tab(action).await,
        Cmd::Open {
            what,
            background,
            raise,
        } => cmd_open(what, background, raise).await,
        Cmd::Connector { args } => cmd_connector(&args),
        Cmd::Notify { text, session } => {
            window::simple(
                "desk.notify",
                json!({ "text": text.join(" "), "session": session.unwrap_or_default() }),
            )
            .await
        }
        Cmd::State { json } => window::state(json).await,
        Cmd::Screenshot { out } => window::screenshot(out).await,
        Cmd::Watch { session, json } => window::watch(session, json).await,
        Cmd::Serve => cmd_serve().await,
        Cmd::Setup { spec, enable, json } => cmd_setup(spec.as_deref(), enable, json).await,
        Cmd::Rpc => {
            let exe = std::env::current_exe().context("finding the parzi binary")?;
            parzi_runtime::provision::relay(&exe)
                .await
                .context("relaying to parzi serve")
        }
        Cmd::Approval { action } => cmd_approval(action).await,
        Cmd::Agent { action } => cmd_agent(action).await,
        Cmd::Remote { action } => cmd_remote(action).await,
        Cmd::Gateway { action } => cmd_gateway(action).await,
        Cmd::Devices { action } => cmd_devices(action),
    }
}

fn boot() -> Result<(ParziConfig, SessionStore)> {
    paths::ensure_dirs().context("creating ~/.parzi")?;
    let cfg = ParziConfig::load().context("loading config")?;
    let store = SessionStore::open().context("opening sessions")?;
    Ok((cfg, store))
}

fn cmd_connector(args: &[String]) -> Result<()> {
    let out = parzi_runtime::connector_cli::run(args, || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
        text
    });
    if out.ok {
        println!("{}", out.text);
        Ok(())
    } else {
        eprintln!("{}", out.text);
        std::process::exit(1);
    }
}

fn resolve_id(store: &SessionStore, id: &str) -> Result<String> {
    Ok(store.resolve_id(id)?)
}

#[cfg(test)]
mod tests;
