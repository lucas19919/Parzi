import { readJSON, readStrings, writeJSON } from "./storage.ts";
import type { Quote } from "./quotes.ts";

type TabKind = "session" | "page" | "artifact" | "files" | "terminal";

export interface TabComposerState {
  input: string;
  model: string;
  effort: string;
  attachments: string[];
  quotes?: Quote[];
  remote?: boolean;
  remoteCwd?: string;
  worktree?: string;
  /** The session's model when this composer last took it (composerModel.ts). */
  seenModel?: string;
}

function defaultComposer(): TabComposerState {
  return ensureComposer();
}

const LAST_MODEL = "parzi.lastModel.v1";
const RECENT_MODELS = "parzi.recentModels.v1";

function lastModel(): { model: string; effort: string } {
  const v = readJSON<{ model?: unknown; effort?: unknown } | null>(LAST_MODEL, null);
  if (v && typeof v.model === "string") return { model: v.model, effort: typeof v.effort === "string" ? v.effort : "" };
  return { model: "", effort: "" };
}

export function recentModels(): string[] {
  return readStrings(RECENT_MODELS);
}

export function rememberModel(model: string, effort: string) {
  if (!model) return;
  writeJSON(LAST_MODEL, { model, effort });
  writeJSON(RECENT_MODELS, [model, ...recentModels().filter((m) => m !== model)].slice(0, 3));
}

export function ensureComposer(c?: Partial<TabComposerState> | null): TabComposerState {
  const full = c as TabComposerState | null | undefined;
  // Already whole: an attachment list and text.
  if (full && Array.isArray(full.attachments) && typeof full.input === "string" && typeof full.effort === "string" && typeof full.model === "string") {
    if (!full.model) Object.assign(full, lastModel());
    return full;
  }
  const last = lastModel();
  const next: TabComposerState = {
    input: typeof c?.input === "string" ? c.input : "",
    model: typeof c?.model === "string" && c.model ? c.model : last.model,
    effort: typeof c?.effort === "string" && c.effort ? c.effort : last.effort || "medium",
    remote: c?.remote,
    remoteCwd: c?.remoteCwd,
    attachments: Array.isArray(c?.attachments) ? c.attachments : [],
  };
  if (c) {
    Object.assign(c, next);
    return c as TabComposerState;
  }
  return next;
}

export interface Tab {
  id: string;
  kind: TabKind;
  title: string;
  sessionId?: string | null;
  terminalId?: string;
  url?: string;
  cwd?: string;
  owner?: string | null;
  group?: string | null;
  loading?: boolean;
  /** A page loading but already readable (its document is parsed). */
  ready?: boolean;
  canGoBack?: boolean;
  canGoForward?: boolean;
  bg?: string;
  favicon?: string;
  zoom?: number;
  crashed?: string;
  doc?: ArtifactDoc;
  /** An artifact tab holding a file or note, shown in the file reader. */
  file?: boolean;
  /** Path kept across restarts for restorable file/note tabs (hydrated from disk/vault on launch). */
  filePath?: string;
  /** Ephemeral heading jump request for the file reader (`file.md#section`). */
  anchor?: { hash: string; seq: number };
  /** A page that lives in its session tab's side pane (group is that tab's id), not the top strip. */
  pane?: boolean;
  composer: TabComposerState;
}

export interface ArtifactDoc {
  id: string;
  title: string;
  kind: string;
  language?: string;
  content: string;
  version: number;
}

let seq = 0;

function tabId(): string {
  seq += 1;
  return `tab-${Date.now().toString(36)}-${seq}`;
}

const ID_LIKE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export function looksLikeId(title: string): boolean {
  return ID_LIKE.test(title.trim());
}
export function displayTitle(title: string | null | undefined, fallback = "New session"): string {
  const t = (title ?? "").trim();
  if (!t || looksLikeId(t)) return fallback;
  return t;
}
export function sessionTab(sessionId: string | null = null, title = "New session"): Tab {
  return { id: tabId(), kind: "session", title, sessionId, composer: defaultComposer() };
}

export function pageTab(url = "", id = tabId(), owner: string | null = null, group: string | null = null): Tab {
  return { id, kind: "page", title: hostOf(url) || "New page", url, owner, group, composer: defaultComposer() };
}

export function filesTab(cwd?: string): Tab {
  return { id: tabId(), kind: "files", title: "Files", cwd, composer: defaultComposer() };
}

export function terminalTab(terminalId: string, title = "Terminal", cwd?: string): Tab {
  return { id: tabId(), kind: "terminal", title, terminalId, cwd, composer: defaultComposer() };
}

const RESTORED = new Set(["session", "page"]);

/** True when a file/note id names something on disk or in the brain vault that can be reopened after restart. */
export function isRestorableFilePath(path: string | undefined): boolean {
  return !!path && (/[\\/]/.test(path) || /\.(md|markdown)$/i.test(path));
}

export function restoreTab<T extends { kind?: unknown; title?: unknown; file?: unknown; filePath?: unknown }>(t: T): T | null {
  if (typeof t.kind !== "string") return null;
  if (RESTORED.has(t.kind)) return t;
  if (t.kind === "artifact" && t.file === true && typeof t.filePath === "string" && isRestorableFilePath(t.filePath)) {
    return t;
  }
  return null;
}

export function artifactTab(doc: ArtifactDoc, group: string | null, file = false): Tab {
  const filePath = file && isRestorableFilePath(doc.id) ? doc.id : undefined;
  return { id: tabId(), kind: "artifact", title: doc.title, group, doc, file: file || undefined, filePath, composer: defaultComposer() };
}

/** The host and port a URL points at, without "www.", or "" when it has none. */
export function hostOf(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./i, "");
  } catch {
    return "";
  }
}

/** What an address box holds: a full address, a server on this machine, a
 *  bare domain, or words to search for. The one place that decides it. */
export type AddressKind = "empty" | "full" | "local" | "domain" | "search";

export function addressKind(raw: string): AddressKind {
  const t = raw.trim();
  if (!t) return "empty";
  if (/^https?:\/\//i.test(t)) return "full";
  if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/|$)/i.test(t)) return "local";
  if (!/\s/.test(t) && /^[\w-]+(\.[\w-]+)+(:\d+)?(\/\S*)?$/.test(t)) return "domain";
  return "search";
}

export function toAddress(raw: string): string {
  const t = raw.trim();
  switch (addressKind(t)) {
    case "empty":
      return "";
    case "full":
      return t;
    case "local":
      return `http://${t}`;
    case "domain":
      return `https://${t}`;
    default:
      return `https://duckduckgo.com/?q=${encodeURIComponent(t)}`;
  }
}

export function folderName(path: string): string {
  const parts = path.replace(/[/\\]+$/, "").split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

/** The list with `t` added where it belongs: after the last tab of `group`
 *  (a session with its pages and helpers), else right after the tab `after`. */
export function placeTab(list: Tab[], t: Tab, after: string, group?: string | null): Tab[] {
  const mine = group ? list.map((x, i) => (x.sessionId === group || x.owner === group || x.group === group ? i : -1)).filter((i) => i >= 0) : [];
  const at = mine.length ? Math.max(...mine) + 1 : list.findIndex((x) => x.id === after) + 1;
  return [...list.slice(0, at), t, ...list.slice(at)];
}
