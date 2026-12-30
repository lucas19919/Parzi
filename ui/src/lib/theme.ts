import { api, type Theme } from "./api";

const GENERIC_FAMILIES = new Set([
  "system-ui", "sans-serif", "serif", "monospace", "ui-monospace",
  "ui-sans-serif", "ui-serif", "ui-rounded", "cursive", "fantasy", "inherit",
]);

function cssFontList(s: string): string {
  const parts = s
    .split(",")
    .map((p) => p.trim().replace(/^["']|["']$/g, "").trim())
    .filter(Boolean)
    .map((p) => (GENERIC_FAMILIES.has(p.toLowerCase()) ? p : `"${p.replace(/["\\;{}]/g, "")}"`));
  return parts.length ? parts.join(", ") : "inherit";
}

export function isHex(s: string): boolean {
  return /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(s.trim());
}

export function normalizeHex(s: string): string {
  const h = s.trim();
  if (h.length === 4) return ("#" + h[1] + h[1] + h[2] + h[2] + h[3] + h[3]).toUpperCase();
  return h.toUpperCase();
}

/** Matches DITHER_MAX_OPACITY in the engine's theme.rs. */
const DITHER_MAX_OPACITY = 0.22;

function themeVars(t: Theme): Record<string, string> {
  return {
    "--font": cssFontList(t.font.family),
    "--font-size": `${t.font.size}px`,
    "--mono": cssFontList(t.font.mono),
    "--mono-size": `${t.font.mono_size}px`,
    "--bg": t.colors.stage,
    "--accent": t.colors.accent,
    "--text": t.colors.text,
    // Left empty, card, raised and outline are worked out in theme.css (as theme.rs writes them).
    "--card": t.colors.card?.trim() ? t.colors.card : "var(--auto-card)",
    "--raised": t.colors.raised?.trim() ? t.colors.raised : "var(--auto-raised)",
    "--outline": t.colors.outline?.trim() ? t.colors.outline : "var(--auto-outline)",
    "--bg-height": `${Math.round(t.background.height * 100)}%`,
    "--bg-y": `${Math.round(t.background.y * 100)}%`,
    "--art-fill": t.background.fill ?? "band",
    "--vignette": Math.min(1, Math.max(0, t.background.vignette ?? 0.25)).toFixed(2),
    // As the engine writes them: strength times the most it ever shows.
    "--dither": (Math.min(1, Math.max(0, t.background.dither ?? 0.25)) * DITHER_MAX_OPACITY).toFixed(3),
    "--dither-size": `${Math.min(6, Math.max(1, Math.round(t.background.dither_size ?? 1)))}px`,
  };
}

/** The wallpaper's fill arrives as a theme variable; as an attribute on
 *  the page, plain CSS can style by it. */
function syncArt() {
  const root = document.documentElement;
  const css = getComputedStyle(root);
  const fill = css.getPropertyValue("--art-fill").trim();
  root.dataset.artFill = fill === "full" ? "full" : "band";
  // The tone of the theme: light themes keep their own colours over a
  // picture too (glass is the same colours, see-through; theme.css).
  root.dataset.tone = isLight(css.getPropertyValue("--bg")) ? "light" : "dark";
  delete root.dataset.scene;
}

function rgbOf(colour: string): number[] | null {
  const c = document.createElement("canvas").getContext("2d");
  if (!c || !colour.trim()) return null;
  c.fillStyle = "#000";
  c.fillStyle = colour.trim();
  c.fillRect(0, 0, 1, 1);
  const [r, g, b] = c.getImageData(0, 0, 1, 1).data;
  return [r, g, b];
}

function luminanceOf(r: number, g: number, b: number): number {
  const lin = (v: number) => {
    const x = v / 255;
    return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** Relative luminance of any CSS colour (0 dark, 1 light); the canvas turns
 *  it into RGB. */
function luminance(colour: string): number {
  const c = rgbOf(colour);
  return c ? luminanceOf(c[0], c[1], c[2]) : 0;
}

/** Whether a theme with this window colour is a light one. */
export const isLight = (bg: string) => luminance(bg) > 0.4;

export function previewTheme(t: Theme) {
  const s = document.documentElement.style;
  for (const [k, v] of Object.entries(themeVars(t))) s.setProperty(k, v);
  syncArt();
}

const THEME_VARS = ["--font", "--font-size", "--mono", "--mono-size", "--bg", "--accent", "--text", "--muted", "--card", "--raised", "--outline", "--bg-height", "--bg-y", "--art-fill", "--vignette", "--dither", "--dither-size"];

function clearPreview() {
  const s = document.documentElement.style;
  for (const n of THEME_VARS) s.removeProperty(n);
}

const THEME_CACHE = "parzi.theme.css";

/** The theme the window last showed, put back before the first paint, so a
 *  reload doesn't flash the built-in colours until the backend answers. */
export function applyCachedTheme() {
  try {
    const css = localStorage.getItem(THEME_CACHE);
    if (css) applyThemeCss(css, false);
  } catch {}
}

export function applyThemeCss(css: string, remember = true) {
  if (remember) {
    try {
      localStorage.setItem(THEME_CACHE, css);
    } catch {}
  }
  document.querySelectorAll("style[data-parzi]").forEach((s) => s.remove());
  const style = document.createElement("style");
  style.setAttribute("data-parzi", "1");
  style.textContent = css;
  document.head.appendChild(style);
  clearPreview();
  syncArt();
}

export async function refreshBackground() {
  const url = await api.backgroundUrl();
  document.dispatchEvent(new CustomEvent("parzi:bg", { detail: url }));
}

