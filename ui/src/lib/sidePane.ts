/** What a session's side pane holds: browser pages (page tabs kept out of
 *  the top strip), the files list, files and notes opened in it, the
 *  session's plan, and a New tab that becomes one of them when you pick. */
export type PaneKind = "browser" | "files" | "file" | "plan" | "new";

export interface PaneItem {
  id: string;
  kind: PaneKind;
  /** A file item's path on disk. */
  path?: string;
  /** A file item that is a brain note, read from the vault. */
  note?: boolean;
}

export interface PaneState {
  items: PaneItem[];
  /** The item in front: INFO_TAB for session info, or an item id. */
  active: string;
  /** The pane fills the window, per tab: a file opened on its own starts so. */
  max?: boolean;
  /** Left open by folding a full pane back: it stays beside the composer
   *  on this tab, whatever Home's pane does. */
  open?: boolean;
}

/** Reserved active id for the pinned Session overview tab inside the unified right pane. */
export const INFO_TAB = "__info__";

export const EMPTY_PANE: PaneState = { items: [], active: INFO_TAB };

const KEY = "parzi.pane.v1";

export function loadPanes(): Record<string, PaneState> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

export function savePanes(panes: Record<string, PaneState>) {
  try {
    localStorage.setItem(KEY, JSON.stringify(panes));
  } catch {}
}

/** A file under the session folder, as a path the reader can open. */
export function underFolder(folder: string, rel: string): string {
  return `${folder.replace(/[\\/]+$/, "")}/${rel}`;
}

export function leafName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}
