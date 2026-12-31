import type { UsageWindow } from "./api";

const norm = (s: string) => s.toLowerCase().replace(/[\s_]+/g, "-");

function matchesModel(id: string, word: string): boolean {
  const nId = norm(id);
  const nWord = norm(word);
  if (!nWord) return false;
  if (nId.includes(nWord)) return true;
  // Multi-word group names like "gemini-3-pro" still match "gemini-pro-orchestrator" when all non-numeric words match.
  const parts = nWord.split("-").filter((p) => p && !/^\d+(\.\d+)?$/.test(p));
  return parts.length > 1 && parts.every((p) => nId.includes(p));
}

/** The plan limits that apply to `model` ("antigravity/gemini-4-neon"): every
 *  window, less those scoped to other models (Opus-only, Claude/GPT-only).
 *  When `model` names only a provider ("antigravity"), pass `defaultId` so its
 *  default model's scoped windows still show. */
export function limitsFor(windows: UsageWindow[], model: string, defaultId = ""): UsageWindow[] {
  const raw = model.split("/").slice(1).join("/") || "";
  const id = (raw || defaultId).toLowerCase();
  return windows.filter((w) => !w.models?.length || (!!id && w.models.some((word) => matchesModel(id, word))));
}

/** The plan limits an agent's own models are under: a window scoped to models it doesn't offer
 *  (Antigravity's Claude/GPT quota while it lists Gemini only) is left out. */
export function offeredLimits(windows: UsageWindow[], models: { id: string }[]): UsageWindow[] {
  if (!models.length) return windows;
  return windows.filter((w) => !w.models?.length || models.some((m) => w.models!.some((word) => matchesModel(m.id, word))));
}

/** The window the composer's ring shows: the session (5-hour) one when there
 *  is one, else the shortest the plan has (Grok's weekly credits). */
export function ringWindow(windows: UsageWindow[]): UsageWindow | null {
  return windows.find((w) => w.label === "Session") ?? windows[0] ?? null;
}
