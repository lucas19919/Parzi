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
    "--panel": t.colors.panel?.trim() ? t.colors.panel : "color-mix(in srgb, var(--text) 6%, var(--bg))",
    "--bg-height": `${Math.round(t.background.height * 100)}%`,
    "--bg-y": `${Math.round(t.background.y * 100)}%`,
    "--art-fill": t.background.fill ?? "band",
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
  // A light theme with the picture filling the window shows Home as a dark
  // scene: white text and dark glass over the picture, like a lock screen.
  // The rest of the app stays light. data-tone is the tone over the picture.
  const light = luminance(css.getPropertyValue("--bg")) > 0.4;
  const scene = light && root.dataset.artFill === "full";
  root.dataset.tone = light && !scene ? "light" : "dark";
  if (scene) root.dataset.scene = "dark";
  else delete root.dataset.scene;
  // In the scene the theme's own colours swap (its text is the scene's
  // ground); an accent too dark to see there turns to the theme's ground.
  const accent = css.getPropertyValue("--accent");
  const ground = css.getPropertyValue("--bg").trim();
  root.style.setProperty("--scene-bg", css.getPropertyValue("--text").trim());
  root.style.setProperty("--scene-text", ground);
  root.style.setProperty("--theme-accent", accent.trim());
  root.style.setProperty("--scene-accent", luminance(accent) < 0.18 ? ground : accent.trim());
  root.style.setProperty("--float-mix", `${floatMix(ground, css.getPropertyValue("--text"), light)}%`);
}

/** How the composer and Home's open tab stand off the ground, as a contrast
 *  ratio: the same on every theme. Dark needs more, the eye reads small steps
 *  near black poorly. */
const FLOAT_CONTRAST = { dark: 1.3, light: 1.16 };
const FLOAT_ALPHA = 0.6;

/** The share of the text colour that, mixed into the ground and laid on it
 *  at the glass's 60%, reaches FLOAT_CONTRAST. A pure black ground needs far
 *  more than graphite does for the same step. */
function floatMix(ground: string, text: string, light: boolean): number {
  const g = rgbOf(ground);
  const t = rgbOf(text);
  if (!g || !t) return 16;
  const target = light ? FLOAT_CONTRAST.light : FLOAT_CONTRAST.dark;
  const lum = (c: number[]) => luminanceOf(c[0], c[1], c[2]);
  const lg = lum(g);
  for (let p = 4; p <= 60; p++) {
    const k = (p / 100) * FLOAT_ALPHA;
    const l = lum(g.map((v, i) => v + (t[i] - v) * k));
    const ratio = (Math.max(l, lg) + 0.05) / (Math.min(l, lg) + 0.05);
    if (ratio >= target) return p;
  }
  return 60;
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

export function previewTheme(t: Theme) {
  const s = document.documentElement.style;
  for (const [k, v] of Object.entries(themeVars(t))) s.setProperty(k, v);
  syncArt();
}

const THEME_VARS = ["--font", "--font-size", "--mono", "--mono-size", "--bg", "--accent", "--text", "--muted", "--panel", "--bg-height", "--bg-y", "--art-fill", "--dither", "--dither-size"];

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

