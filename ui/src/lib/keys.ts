import type { Tab } from "./tabs";

/** The pure parts of Parzi's shortcuts and named actions (lib/commands). */

/** The shortcut a key press names, or "" for none. Ctrl and Cmd are the same. */
export function keyName(e: { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }): string {
  const mod = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (key === "f11") return "f11";
  if (!mod) return "";
  if (key === "tab") return e.shiftKey ? "ctrl+shift+tab" : "ctrl+tab";
  if (key === ",") return "ctrl+comma";
  if (e.shiftKey && key === "t") return "ctrl+shift+t";
  if (e.shiftKey && key === "a") return "ctrl+shift+a";
  if (e.shiftKey && key === "n") return "ctrl+shift+n";
  if (e.shiftKey && key === "x") return "ctrl+shift+x";
  if (e.shiftKey && key === "m") return "ctrl+shift+m";
  return ["p", "k", "t", "w", "l", "j", "f", "b"].includes(key) ? `ctrl+${key}` : "";
}

/** The tab Ctrl+Tab (step 1) or Ctrl+Shift+Tab (step -1) moves to. */
export function cycledTab(strip: { id: string }[], active: string, step: 1 | -1): string | null {
  if (!strip.length) return null;
  const idx = strip.findIndex((t) => t.id === active);
  return strip[idx < 0 ? (step > 0 ? 0 : strip.length - 1) : (idx + step + strip.length) % strip.length].id;
}

/** A tab by id, session id or title (whole, then part); the one in front when none is named. */
export function tabNamed(raw: unknown, list: Tab[], current: Tab): Tab | undefined {
  const want = String(raw ?? "").trim().toLowerCase();
  if (!want) return current;
  return (
    list.find((t) => t.id === want || t.sessionId === want) ??
    list.find((t) => (t.title || "").toLowerCase() === want) ??
    list.find((t) => (t.title || "").toLowerCase().includes(want))
  );
}
