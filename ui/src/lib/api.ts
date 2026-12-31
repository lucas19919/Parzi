import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DeskCmd, DeskTab } from "./desk";
import type { TerminalInfo } from "./terminalRules";

export interface SessionMeta {
  id: string;
  title: string;
  pinned: boolean;
  project: string;
  model: string;
  status: "active" | "idle" | "done" | "killed" | "queued" | "draft";
  tokens_in: number;
  tokens_out: number;
  cost_usd: number;
  context_tokens?: number;
  context_limit?: number;
  cwd: string;
  parent_id?: string | null;
  created: string;
  updated: string;
  last_run?: RunOutcome | null;
  plan_item?: string | null;
  /** The session's plan: its checklist, kept on the session. */
  plan?: { items: { title: string; state: "pending" | "active" | "done"; detail?: string }[]; summary?: string | null; doc?: string | null } | null;
  /** A plan the agent proposed that the person has not answered yet. */
  proposal?: Proposal | null;
  /** A draft's brief: sent as the first message when it starts. */
  brief?: string | null;
  branch?: string;
  effort?: string;
}

/** A plan the agent proposed: its steps, a summary and the full document. */
export interface Proposal {
  items: { title: string; detail?: string | null }[];
  summary?: string | null;
  doc?: string | null;
}

export type RunEnd = "completed" | "failed" | "paused" | "stopped" | "crashed" | "interrupted" | "not_started";

export interface RunOutcome {
  end: RunEnd;
  summary: string;
  files: { path: string; via: "tool" | "git" }[];
  files_more: number;
  checks: { cmd: string; ok: boolean }[];
  cost_usd: number | null;
  ms: number;
  ended: number;
}

export type ChatEvent =
  | { kind: "system"; text: string; at?: number }
  | { kind: "user"; text: string; at?: number }
  | { kind: "assistant"; text: string; done: boolean; at?: number }
  | { kind: "reasoning"; text: string; at?: number }
  | { kind: "tool_call"; id: string; name: string; args: unknown; at?: number }
  | { kind: "tool_result"; id: string; name: string; ok: boolean; output: string; ms: number; at?: number }
  | { kind: "widget"; fence: string; payload: unknown; at?: number }
  | { kind: "artifact"; id: string; title: string; artifact_kind: string; version: number; payload: unknown; at?: number }
  | { kind: "error"; message: string; class: string; at?: number }
  | { kind: "checkpoint"; summary: string; before?: number; after?: number; at?: number };

type ProviderState = "ready" | "signed_out" | "not_installed" | "disabled" | "error" | "unchecked";

export interface UsageWindow {
  label: string;
  used_percent: number;
  resets_at?: number;
  /** Words a model id contains for this window to apply; none: every model. */
  models?: string[];
}

interface ProviderModel {
  id: string;
  name: string;
  is_default: boolean;
  efforts: string[];
  context_limit?: number;
  images?: boolean;
  pdf?: boolean;
  audio?: boolean;
  video?: boolean;
  reasoning?: boolean;
  tools?: boolean;
  /** One entry for a family the agent lists per effort. */
  variants?: boolean;
}

export interface ProviderStatus {
  provider: string;
  state: ProviderState;
  version?: string;
  account?: string;
  hint: string;
  usage: UsageWindow[];
  models: ProviderModel[];
  gated: boolean;
  checked_at: number;
}

/** Something a session waits for, which Parzi watches. */
export interface WaitView {
  id: string;
  session: string;
  /** Follows "Waiting for". */
  label: string;
  /** How far it is: "3 of 5 checks done". */
  note: string;
  /** Unix ms. */
  since: number;
}

export interface ApprovalCall {
  id: string;
  name: string;
  label?: string;
  action?: string;
  detail?: string;
  detail_kind?: "command" | "paths" | "url" | "text";
  note?: string;
  args: unknown;
  session: string;
}

export interface Question {
  key: string;
  session: string;
  question: string;
  options: string[];
  details?: string[];
  multi?: boolean;
}

export interface AgentRequest {
  key: string;
  session: string;
  request: string;
  kind: string;
}

export type UiEvent =
  | { kind: "text"; session: string; text: string; upto?: number }
  | { kind: "reasoning"; session: string; text: string }
  | { kind: "todo"; session: string; todo: unknown }
  | { kind: "message"; session: string; text: string }
  | { kind: "waits"; session: string; waits: WaitView[] }
  | { kind: "refreshed"; session: string }
  | { kind: "artifact"; session: string; id: string; title: string; artifact_kind: string; version: number; payload: unknown }
  | { kind: "tool_call"; session: string; id: string; name: string; label: string; args?: unknown }
  | { kind: "tool_result"; session: string; id: string; name: string; ok: boolean; ms: number; output?: string }
  | { kind: "notice"; session: string; text: string }
  | { kind: "context"; session: string; used: number; limit: number }
  | { kind: "approval"; key: string; session: string; call: ApprovalCall }
  | { kind: "expired"; key: string; session: string }
  | { kind: "question"; key: string; session: string; question: string; options: string[]; details?: string[]; multi?: boolean }
  | { kind: "request"; key: string; session: string; request: string; req_kind: string }
  | { kind: "done"; session: string; turns: number }
  | { kind: "paused"; session: string; reason: string }
  | { kind: "error"; session: string; error: string };

export interface ProviderEntry {
  enabled: boolean;
  billing?: "subscription" | "api_key";
  binary?: string;
  default_model?: string;
  args?: string[];
  label?: string;
}

export interface RegistryAgent {
  id: string;
  name: string;
  command: string;
  args: string[];
}

export interface ParziConfig {
  version: number;
  providers: Record<string, ProviderEntry>;
  lanes: { default_mode: string; default_allowed_tools: string[]; no_shell?: boolean };
  mcp: { servers: Record<string, unknown> };
  orchestrator: { max_concurrent: number; mcp_idle_kill_secs: number; queue_when_busy: boolean; approval_wait_secs?: number };
  routing: { order: string[] };
  budget?: { max_cost_usd: number | null; max_tokens: number | null };
  favorite_models: string[];
}

export interface Theme {
  font: { family: string; size: number; mono: string; mono_size: number };
  colors: { sidebar: string; stage: string; accent: string; text: string; text_dim: string; bar: string; border: string; card?: string; raised?: string; outline?: string };
  background: {
    image: string;
    height: number;
    y: number;
    /** Where the wallpaper shows on Home. */
    fill?: "band" | "full";
    /** How far the wallpaper fades into the background colour, 0 (off) to 1. */
    vignette?: number;
    /** Dither over the wallpaper, 0 (off) to 1. */
    dither?: number;
    /** Dither dot size in pixels, 1 to 6. */
    dither_size?: number;
  };
}

export interface BackgroundFile {
  name: string;
  url: string;
}

export interface PackInfo {
  name: string;
  builtin: boolean;
  colors: Theme["colors"];
  has_art: boolean;
}

interface SendArgs {
  sessionId?: string | null;
  model: string;
  prompt: string;
  cwd: string;
  effort: string;
  attachments: string[];
  mode: string;
  remote?: boolean;
  parent?: string | null;
  worktree?: string;
}

export const api = {
  appVersion: () => invoke<string>("app_version"),
  /** Bytes in memory: the app, its window (the webview) and running agents. */
  appMemory: () => invoke<{ app: number; window: number; agents: number }>("app_memory"),
  restartApp: () => invoke<void>("restart_app"),
  /** A newer build on the stable channel, or on the dev channel (pre-releases too). */
  updateCheck: (dev: boolean) => invoke<{ version: string; body?: string } | null>("update_check", { dev }),
  updateDownload: () => invoke<void>("update_download"),
  updateInstall: () => invoke<boolean>("update_install"),
  onUpdateProgress: (fn: (p: { chunk: number; total: number | null }) => void) =>
    listen<{ chunk: number; total: number | null }>("parzi://update-progress", (e) => fn(e.payload)),
  openConfirmedUrl: (url: string) => invoke<void>("open_confirmed_url", { url }),
  openFilePath: (path: string) => invoke<void>("open_file_path", { path }),

  listThreads: () => invoke<SessionMeta[]>("list_threads"),
  getThread: (id: string) => invoke<[SessionMeta, ChatEvent[]]>("get_thread", { id }),
  sendMessage: (a: SendArgs) =>
    invoke<string>("send_message", {
      sessionId: a.sessionId ?? null,
      model: a.model,
      prompt: a.prompt,
      cwd: a.cwd,
      effort: a.effort,
      attachments: a.attachments,
      mode: a.mode,
      remote: a.remote ?? false,
      parent: a.parent ?? null,
      worktree: a.worktree || null,
    }),
  /** The files that cannot go with a message, each with why. */
  checkAttachments: (cwd: string, paths: string[]) => invoke<[string, string][]>("check_attachments", { cwd, paths }),
  deleteThread: (id: string) => invoke<number>("delete_thread", { id }),
  setPinned: (id: string, pinned: boolean) => invoke<SessionMeta>("set_session_pinned", { id, pinned }),
  rewindThread: (id: string, nth: number) => invoke<SessionMeta>("rewind_thread", { id, nth }),
  /** Sends the session's last message again to `model`, without a second copy in the thread. */
  resendLast: (a: { sessionId: string; model: string; cwd: string; effort: string; attachments: string[]; mode: string }) =>
    invoke<void>("resend_last", {
      sessionId: a.sessionId,
      model: a.model,
      cwd: a.cwd,
      effort: a.effort,
      attachments: a.attachments,
      mode: a.mode,
    }),
  /** Answers a proposed plan: yes saves it as the plan; the card goes either way. */
  answerPlanProposal: (id: string, accept: boolean) => invoke<SessionMeta>("answer_plan_proposal", { id, accept }),
  compactThread: (id: string) => invoke<string>("compact_thread", { id }),
  killRun: (id: string) => invoke<void>("kill_run", { id }),
  /** Moves a stopped session to another folder (a project, or a branch's worktree). */
  setSessionEnvironment: (id: string, cwd: string, project?: string | null) =>
    invoke<SessionMeta>("set_session_environment", { id, cwd, project: project || null }),
  approveTool: (key: string, session: string, allow: boolean) =>
    invoke<void>("approve_tool", { key, session, allow }),
  answerQuestion: (key: string, session: string, answer: string) =>
    invoke<void>("answer_question", { key, session, answer }),
  purgeSessions: () => invoke<number>("purge_sessions"),

  pickFolder: (start?: string) => invoke<string | null>("pick_folder", { start: start || null }),
  listFiles: (root: string, query: string) => invoke<string[]>("list_files", { root, query }),
  /** One folder of a project, folders first: `rel` is "" for the project itself. */
  listDir: (root: string, rel: string) => invoke<DirEntry[]>("list_dir", { root, rel }),
  gitBranch: (cwd: string) => invoke<string>("git_branch", { cwd }),
  gitBranches: (cwd: string) => invoke<{ current: string; all: string[] }>("git_branches", { cwd }),
  gitWorktrees: (cwd: string) => invoke<{ path: string; branch: string; current: boolean }[]>("git_worktrees", { cwd }),
  gitSwitchBranch: (cwd: string, branch: string) => invoke<string>("git_switch_branch", { cwd, branch }),
  gitCreateWorktree: (cwd: string, base: string, name: string) => invoke<string>("git_create_worktree", { cwd, base, name }),
  stageImage: (name: string, base64Data: string) => invoke<string>("stage_image", { name, base64Data }),
  artifactFrame: (html: string) => invoke<string>("artifact_frame", { html }),
  readImageDataUrl: (path: string, cwd: string) => invoke<string>("read_image_data_url", { path, cwd }),
  readTextFile: (path: string) => invoke<string>("read_text_file", { path }),
  writeTextFile: (path: string, content: string) => invoke<void>("write_text_file", { path, content }),
  fileStamp: (path: string) => invoke<string | null>("file_stamp", { path }),
  resolveLocalLink: (target: string, baseDir: string, workspaceDir: string) =>
    invoke<string | null>("resolve_local_link", { target, baseDir, workspaceDir }),
  takePendingFiles: () => invoke<string[]>("take_pending_files"),
  /** A picture written into a reply; `at` is when the reply was saved. */
  replyImage: (session: string, path: string, cwd: string, at: number | null) => invoke<string>("reply_image", { session, path, cwd, at }),
  toolImage: (session: string, path: string) => invoke<string>("tool_image", { session, path }),

  providerStatuses: () => invoke<ProviderStatus[]>("provider_statuses"),
  refreshProviders: (ids?: string[]) => invoke<ProviderStatus[]>("refresh_providers", { ids: ids ?? null }),
  /** Each signed-in agent's plan limits, read from its own source (its /usage or /status). */
  refreshUsage: () => invoke<ProviderStatus[]>("refresh_usage"),
  warmAgent: (provider: string, session?: string | null) => invoke<void>("warm_agent", { provider, session: session ?? null }),
  getConfig: () => invoke<ParziConfig>("get_config"),
  saveConfig: (cfg: ParziConfig) => invoke<void>("save_config", { cfg }),
  agentKeys: () => invoke<string[]>("agent_keys"),
  setAgentKey: (provider: string, key: string | null) => invoke<void>("set_agent_key", { provider, key }),
  acpRegistry: () => invoke<RegistryAgent[]>("acp_registry"),
  waits: () => invoke<WaitView[]>("waits"),
  stopWait: (id: string) => invoke<boolean>("wait_stop", { id }),
  shellJobs: (session: string) => invoke<ShellJob[]>("shell_jobs", { session }),
  shellHosts: (session: string) => invoke<HostJob[]>("shell_hosts", { session }),
  shellKill: (session: string, id: string) => invoke<boolean>("shell_kill", { session, id }),
  contextParts: (cwd: string) => invoke<{ instructions: number; notes: number; tools: number }>("context_parts", { cwd }),
  connectorCheck: (name: string) => invoke<number>("connector_check", { name }),
  connectorSignIn: (name: string) => invoke<number>("connector_sign_in", { name }),
  connectorForget: (name: string) => invoke<void>("connector_forget", { name }),
  connectorDetails: (name: string) =>
    invoke<{
      title: string;
      icon: string | null;
      tools: { name: string; description: string; read_only: boolean; destructive: boolean; mode: "" | "auto" | "ask" | "off" }[];
    }>("connector_details", { name }),
  connectorsFound: () => invoke<{ name: string; source: string; server: Record<string, unknown> }[]>("connectors_found"),
  connectorsFromText: (text: string) => invoke<[string, Record<string, unknown>][]>("connectors_from_text", { text }),

  getTheme: () => invoke<Theme>("get_theme"),
  getThemeCss: () => invoke<string>("get_theme_css"),
  saveTheme: (theme: Theme) => invoke<void>("save_theme", { theme }),
  resetTheme: () => invoke<void>("reset_theme"),
  listPackInfos: () => invoke<PackInfo[]>("list_pack_infos"),
  savePack: (name: string) => invoke<void>("save_pack", { name }),
  applyPack: (name: string) => invoke<string>("apply_pack", { name }),
  renamePack: (old: string, name: string) => invoke<void>("rename_pack", { old, new: name }),
  deletePack: (name: string) => invoke<void>("delete_pack", { name }),
  backgroundUrl: async () => {
    const abs = await invoke<string>("background_url");
    return abs ? convertFileSrc(abs) : "";
  },
  listBackgroundUrls: () => invoke<BackgroundFile[]>("list_background_urls"),
  setBackground: (name: string) => invoke<string>("set_background", { name }),
  saveBackgroundData: (name: string, base64Data: string) =>
    invoke<string>("save_background_data", { name, base64Data }),
  deleteBackground: (name: string) => invoke<string>("delete_background", { name }),

  browserShow: (tab: string, rect: { x: number; y: number; width: number; height: number }, url: string, owner: string | null = null) =>
    invoke<void>("browser_show", { tab, ...rect, url, owner }),
  browserHide: () => invoke<void>("browser_hide"),
  browserPrepare: (tab: string, url: string, owner: string | null = null) => invoke<void>("browser_prepare", { tab, url, owner }),
  /** Shows a page as a phone (screen, pixel density, user agent, touch), or as itself with null. */
  browserFocus: (tab: string) => invoke<void>("browser_focus", { tab }),
  browserRecover: (tab: string) => invoke<void>("browser_recover", { tab }),
  browserExternal: (id: string, open: boolean) => invoke<void>("browser_external", { id, open }),
  browserSnapshot: (tab: string) => invoke<string>("browser_snapshot", { tab }),
  searchSuggest: (query: string) => invoke<string[]>("search_suggest", { query }),
  browserClose: (tab: string) => invoke<void>("browser_close", { tab }),
  browserNavigate: (tab: string, url: string) => invoke<void>("browser_navigate", { tab, url }),
  browserNav: (tab: string, action: "back" | "forward" | "reload" | "stop" | "zoom-reset") =>
    invoke<void>("browser_nav", { tab, action }),
  windowFullscreen: (on: boolean) => invoke<void>("window_fullscreen", { on }),
};

export interface ShellJob {
  id: string;
  cmd: string;
  background: boolean;
  running: boolean;
  exit: number | null;
  started: number;
  ms: number;
  urls?: string[];
  host_id?: string | null;
}

export interface HostJob {
  id: string;
  job_id?: string | null;
  cmd: string;
  workdir: string;
  urls: string[];
  running: boolean;
  exit: number | null;
  started: number;
  ms: number;
}

export interface NoteMeta {
  path: string;
  title: string;
  projects: string[];
  tags: string[];
  folder?: string | null;
  source?: string | null;
  pinned: boolean;
  links: string[];
  modified: number;
  bytes: number;
  summary: string;
  conflict_of?: string | null;
}

export interface Project {
  slug: string;
  title: string;
  /** The first of `folders`: where a new session in the project starts. */
  folder: string;
  /** Every folder of the project on this computer. */
  folders: string[];
  /** Its icon: a palette colour name and up to two characters, when chosen. */
  color?: string;
  icon?: string;
  note: string;
  notes: string[];
}

interface BrainContext {
  project: Project | null;
  text: string;
  attached: string[];
  listed: string[];
  overflow: string[];
  chars: number;
  tokens: number;
}

interface NoteCandidate {
  source: string;
  title: string;
  kind: "instructions" | "memory" | "skill";
  project_folder?: string | null;
  bytes: number;
}

interface ToolSource {
  id: string;
  name: string;
  found: boolean;
  notes: NoteCandidate[];
}

interface FolderCandidate {
  path: string;
  name: string;
  sources: string[];
  last_used?: number | null;
  exists: boolean;
}

export interface Scan {
  tools: ToolSource[];
  folders: FolderCandidate[];
}

interface ImportReport {
  notes: number;
  projects: number;
  skipped: string[];
}

export const brain = {
  dir: () => invoke<string>("brain_dir"),
  read: (path: string) => invoke<string>("brain_read", { path }),
  write: (path: string, content: string) => invoke<NoteMeta>("brain_write", { path, content }),
  remove: (path: string) => invoke<void>("brain_delete", { path }),
  projects: () => invoke<Project[]>("brain_projects"),
  upsertProject: (title: string, folder: string, slug?: string) =>
    invoke<Project>("brain_project_upsert", { title, folder, slug: slug ?? null }),
  /** A project's folders on this computer, the first being where it starts. */
  setProjectFolders: (slug: string, folders: string[]) => invoke<Project>("brain_project_folders", { slug, folders }),
  /** A project's icon colour (palette name) and characters; null puts back the default. */
  setProjectLook: (slug: string, color: string | null, icon: string | null) => invoke<Project>("brain_project_look", { slug, color, icon }),
  /** Removes a project: its note goes, its folders and files stay. */
  deleteProject: (slug: string) => invoke<string>("brain_project_delete", { slug }),
  context: (cwd: string) => invoke<BrainContext | null>("brain_context", { cwd }),
  open: (path: string, target: "file" | "folder" | "obsidian") => invoke<void>("brain_open", { path, target }),
};

export const onboard = {
  scan: () => invoke<Scan>("onboard_scan"),
  importTools: (notes: string[], folders: string[]) => invoke<ImportReport>("onboard_import", { notes, folders }),
  install: (provider: string) => invoke<TerminalInfo>("agent_install", { provider }),
  /** The terminal to finish it in, or null when it is done. */
  login: (provider: string) => invoke<TerminalInfo | null>("agent_login", { provider }),
};

export type { TerminalInfo };

/** The terminals in the side pane (src-tauri/src/terminal.rs). */
export const terminal = {
  /** The person's own shell, in folder `cwd`. */
  open: (cwd: string) => invoke<TerminalInfo>("terminal_open", { cwd }),
  list: () => invoke<TerminalInfo[]>("terminal_list"),
  /** What it has shown from byte `from` on, base64. */
  read: (id: string, from: number) => invoke<{ at: number; data: string } | null>("terminal_read", { id, from }),
  write: (id: string, text: string) => invoke<boolean>("terminal_write", { id, text }),
  resize: (id: string, rows: number, cols: number) => invoke<void>("terminal_resize", { id, rows, cols }),
  /** Ends the program; what it showed stays. */
  stop: (id: string) => invoke<boolean>("terminal_stop", { id }),
  /** Ends it if it runs, and forgets it. */
  close: (id: string) => invoke<void>("terminal_close", { id }),
};

export function onTerminal(cb: (t: TerminalInfo) => void) {
  return listen<TerminalInfo>("parzi://terminal", (ev) => cb(ev.payload));
}

export function onTerminals(cb: (list: TerminalInfo[]) => void) {
  return listen<TerminalInfo[]>("parzi://terminals", (ev) => cb(ev.payload));
}

export function onTerminalClosed(cb: (id: string) => void) {
  return listen<string>("parzi://terminal-closed", (ev) => cb(ev.payload));
}

export function onTerminalOut(cb: (o: { id: string; at: number; data: string }) => void) {
  return listen<{ id: string; at: number; data: string }>("parzi://terminal-out", (ev) => cb(ev.payload));
}

export interface PageEvent {
  tab: string;
  url?: string;
  title?: string;
  loading?: boolean;
  /** The document is parsed: it can be shown while the rest still loads. */
  ready?: boolean;
  canGoBack?: boolean;
  canGoForward?: boolean;
  fullscreen?: boolean;
  zoom?: number;
  bg?: string;
  ok?: boolean;
  favicon?: string;
  crashed?: "browser" | "exited" | "unresponsive";
  popupBlocked?: string;
}

export interface BrowserAsk {
  kind: "external";
  id: string;
  tab: string;
  url?: string;
}

export interface BrowserPrefs {
  devtools: boolean;
  agentSignIns: boolean;
  windows: boolean;
}

export interface NoticeClick {
  id: string;
  session: string;
  /** "open", "reply", or the action of the button. */
  action: string;
  text: string;
}

/** Notifications outside the window (src-tauri/src/notices.rs). */
export const notices = {
  /** "front": Parzi is in front, so nothing was sent. "off": the system shows none. */
  show: (notice: {
    id: string;
    session: string;
    title: string;
    lines: string[];
    buttons: { action: string; label: string }[];
    reply: string | null;
    stays: boolean;
    sound: boolean;
    anyway?: boolean;
  }) => invoke<"front" | "sent" | "off">("notice_show", { notice }),
  clear: (id: string) => invoke<void>("notice_clear", { id }),
  /** Null where Parzi cannot send any. */
  allowed: () => invoke<boolean | null>("notice_allowed"),
  systemSettings: () => invoke<void>("notice_settings"),
  waiting: (count: number, badge: string) => invoke<void>("notice_waiting", { count, badge }),
  onClick: (cb: (c: NoticeClick) => void) => listen<NoticeClick>("parzi://notice", (e) => cb(e.payload)),
};

export const browserPrefs = {
  get: () => invoke<BrowserPrefs>("browser_prefs"),
  set: (name: "devtools" | "agentSignIns", on: boolean) => invoke<BrowserPrefs>("browser_set_pref", { name, on }),
};

export function onBrowserAsk(cb: (a: BrowserAsk) => void) {
  return listen<BrowserAsk>("parzi://browser-ask", (ev) => cb(ev.payload));
}

export function onBrowserOpen(cb: (e: { tab: string; url: string }) => void) {
  return listen<{ tab: string; url: string }>("parzi://browser-open", (ev) => cb(ev.payload));
}

export function onBrowserKey(cb: (key: string) => void) {
  return listen<{ key: string }>("parzi://browser-key", (ev) => cb(ev.payload.key));
}

export function onRunEvent(cb: (e: UiEvent) => void) {
  return listen<UiEvent>("parzi://run-event", (ev) => cb(ev.payload));
}

export function onResync(cb: () => void) {
  return listen("parzi://resync", () => cb());
}

export function onProviders(cb: (board: ProviderStatus[]) => void) {
  return listen<ProviderStatus[]>("parzi://providers", (ev) => cb(ev.payload));
}

export interface SignInStep {
  provider: string;
  step: "starting" | "browser";
}

export function onSignIn(cb: (s: SignInStep) => void) {
  return listen<SignInStep>("parzi://sign-in", (ev) => cb(ev.payload));
}

export function onBrowser(cb: (page: PageEvent) => void) {
  return listen<PageEvent>("parzi://browser", (ev) => cb(ev.payload));
}

/** The window's answer to a question the desk sent it (control.rs ui_call). */
export function deskAnswer(id: string, result: unknown) {
  return invoke<void>("desk_answer", { id, result });
}

export function deskSync(tabs: DeskTab[], rev: number, active: string) {
  return invoke<void>("desk_sync", { tabs, rev, active });
}

export function onDesk(cb: (cmd: DeskCmd) => void) {
  return listen<DeskCmd>("parzi://desk", (ev) => cb(ev.payload));
}

export function onOpenFiles(cb: () => void) {
  return listen("parzi://open-files", () => cb());
}


/** An entry of one folder, for the Files tree. */
export interface DirEntry {
  name: string;
  dir: boolean;
}
