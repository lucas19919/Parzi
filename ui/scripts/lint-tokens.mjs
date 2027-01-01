import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const root = new URL("../src", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const styled = [];
const code = [];
function walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if (/\.(svelte|css)$/.test(name)) styled.push(p);
    else if (/\.ts$/.test(name)) code.push(p);
  }
}
walk(root);

const relOf = (file) => file.replace(/\\/g, "/").split("/src/")[1];
const spaceProp = /(?:^|[;{\s])((?:padding|margin|gap)(?:-(?:top|right|bottom|left|inline|block))?)\s*:\s*([^;]+);/g;
const radiusProp = /(?:^|[;{\s])border-radius\s*:\s*([^;]+);/g;
const sizeProp = /(?:^|[;{\s])font-size\s*:\s*([^;]+);/g;
const weightProp = /(?:^|[;{\s])font-weight\s*:\s*([^;]+);/g;

// Only the switch and the slider track are pills. Corners go by what a thing is: boxes are
// --radius, controls (buttons, tabs, inputs, rows, chips) are
const PILLS = new Set(["lib/settings/shared.css", "lib/settings/Slider.svelte", "theme.css"]);
const WEIGHTS = new Set(["400", "500", "600", "inherit"]);
const RAW_SIZE_OK = new Set(["theme.css"]);
// Marks drawn with a border: a spinner, a tree's branches, a quote's bar, a
// small picture of a theme.
const LINES_OK = new Set(["theme.css", "lib/WorkRun.svelte", "lib/SidePane.svelte", "lib/settings/ProjectsSection.svelte", "lib/settings/AppearanceSection.svelte"]);
// Glass comes from .glass, .float and .pop in theme.css. These add blur to something that is not one of them.
const BLURS = new Set(["theme.css", "App.svelte", "lib/SidePane.svelte", "lib/FileReader.svelte"]);

// The palette (docs/design.md). A new look uses one of these.
const PALETTE = new Set([
  ...["bg", "card", "raised", "top", "hover", "press"], // surfaces
  ...["text", "muted", "faint", "outline", "edge"], // inks and the line
  ...["accent", "on-accent", "mark", "link", "ok", "bad"], // the accent, links and the two states
  ...["auto-card", "auto-raised", "auto-outline"], // what a theme leaves empty
  ...["surface", "surface-raised", "surface-hover", "well", "rim", "scrim", "shadow-float", "shadow-sheet", "shadow-knob"], // glass and depth
]);
// Colours that are data: the wallpaper's own, and the one a person picks for a project.
const OWN_COLOURS = new Set(["lib/DefaultArt.svelte", "lib/ProjectIcon.svelte", "lib/settings/ProjectIconMenu.svelte"]);

function stylesOf(text, file) {
  if (file.endsWith(".css")) return text;
  return [...text.matchAll(/<style[\s\S]*?<\/style>/g)].map((m) => m[0]).join("\n");
}

const problems = [];
const defined = new Set();
const rootTokens = new Set();
const used = new Map();

for (const file of styled) {
  const rel = relOf(file);
  const text = readFileSync(file, "utf8");
  const css = stylesOf(text, file).replace(/\/\*[\s\S]*?\*\//g, "");
  // Spacing steps are 1, 2, 3, 4, 6 and 8 times --space (either sign). A line
  // that is a sum (an indent, an edge) is written as one, or named.
  const STEPS = new Set(["1", "2", "3", "4", "6", "8"]);
  for (const m of css.matchAll(spaceProp)) {
    if (/px/.test(m[2])) problems.push(`${rel}: ${m[1]}: ${m[2].trim()}`);
    for (const s of m[2].matchAll(/calc\(var\(--space\) \* -?([\d.]+)\)/g)) {
      if (!STEPS.has(s[1])) problems.push(`${rel}: ${m[1]}: ${m[2].trim()} (off the spacing scale)`);
    }
  }
  for (const m of css.matchAll(radiusProp)) {
    const rest = m[1]
      .replace(/var\(--(?:radius|radius-sm|radius-ctl)\)/g, "")
      .replace(/\b0\b/g, "")
      .replace(/50%/g, "")
      .replace(/inherit/g, "")
      .replace(/!important/g, "")
      .replace(PILLS.has(rel) ? /999px/g : /$^/g, "")
      .trim();
    if (rest) problems.push(`${rel}: border-radius: ${m[1].trim()}`);
  }
  for (const m of css.matchAll(sizeProp)) {
    if (/\d(px|rem)/.test(m[1].replace(/clamp\(.*\)/, "")) && !RAW_SIZE_OK.has(rel)) {
      problems.push(`${rel}: font-size: ${m[1].trim()}`);
    }
  }
  // Motion goes by the four --dur tokens; only loops (seconds) set their own pace.
  for (const m of css.matchAll(/(?:^|[;{\s])((?:transition|animation)(?:-duration)?)\s*:\s*([^;]+);/g)) {
    if (/(?<![\d.])\d{2,}ms/.test(m[2]) && rel !== "theme.css") problems.push(`${rel}: ${m[1]}: ${m[2].trim()}`);
  }
  for (const m of css.matchAll(weightProp)) {
    if (!WEIGHTS.has(m[1].trim())) problems.push(`${rel}: font-weight: ${m[1].trim()}`);
  }
  // docs/design.md: lines, shadows and blur each have one meaning. A field in
  // error has a red line, an unticked mark a thicker muted one.
  for (const m of css.matchAll(/(?:^|[;{\s])(border(?:-(?:top|right|bottom|left))?)\s*:\s*([^;]+);/g)) {
    if (!/^(none|0|1px solid var\(--(edge|bad)\)|1\.5px solid var\(--muted\))$/.test(m[2].trim()) && !LINES_OK.has(rel)) {
      problems.push(`${rel}: ${m[1]}: ${m[2].trim()} (a line is 1px of --edge)`);
    }
  }
  for (const m of css.matchAll(/(?:^|[;{\s])box-shadow\s*:\s*([^;]+);/g)) {
    if (!/^(none( !important)?|var\(--shadow-(float|sheet|knob)\)|inset .*)$/s.test(m[1].trim())) problems.push(`${rel}: box-shadow: ${m[1].trim()}`);
  }
  if (/[^-]backdrop-filter\s*:\s*var\(--blur\)/.test(css) && !BLURS.has(rel)) {
    problems.push(`${rel}: backdrop-filter by hand (use .glass or .float)`);
  }
  if (rel !== "theme.css") {
    for (const m of css.matchAll(/(?:^|[;{\s])line-height\s*:\s*([^;]+);/g)) {
      if (!/^(0|1|1\.2|inherit|var\(--lh(-read)?\))$/.test(m[1].trim())) problems.push(`${rel}: line-height: ${m[1].trim()}`);
    }
  }
  if (rel !== "theme.css" && !OWN_COLOURS.has(rel)) {
    for (const m of css.matchAll(/#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?|oklch|color-mix)\(/g)) {
      problems.push(`${rel}: ${m[0]} (use a colour from theme.css)`);
    }
  }
  if (rel === "theme.css") {
    const block = css.match(/:root\s*\{([\s\S]*?)\n\}/)?.[1] ?? "";
    for (const m of block.matchAll(/^\s*--([\w-]+)\s*:\s*([^;]+);/gm)) {
      const colour = /#[0-9a-f]{3,8}\b|rgb|hsl|color-mix|\b(white|black)\b/i.test(m[2]) || PALETTE.has(m[2].match(/^var\(--([\w-]+)\)$/)?.[1]);
      if (colour && !PALETTE.has(m[1])) problems.push(`theme.css: --${m[1]} is a new colour (docs/design.md, The palette)`);
    }
  }
  if (rel === "theme.css") {
    const block = css.match(/:root\s*\{([\s\S]*?)\n\}/)?.[1] ?? "";
    for (const m of block.matchAll(/^\s*(--[\w-]+)\s*:/gm)) rootTokens.add(m[1]);
  }
  for (const m of text.matchAll(/(--[a-zA-Z][\w-]*)\s*[:=]/g)) defined.add(m[1]);
  for (const m of text.matchAll(/style:(--[\w-]+)/g)) defined.add(m[1]);
  for (const m of text.matchAll(/var\((--[\w-]+)/g)) {
    if (!used.has(m[1])) used.set(m[1], rel);
  }
}

for (const file of code) {
  const text = readFileSync(file, "utf8");
  for (const m of text.matchAll(/["'`](--[a-zA-Z][\w-]*)["'`:]/g)) defined.add(m[1]);
  for (const m of text.matchAll(/var\((--[\w-]+)/g)) {
    if (!used.has(m[1])) used.set(m[1], relOf(file));
  }
  for (const m of text.matchAll(/resolveColor\("(--[\w-]+)"/g)) {
    if (!used.has(m[1])) used.set(m[1], relOf(file));
  }
}

for (const [token, where] of used) {
  if (!defined.has(token)) problems.push(`${where}: var(${token}) is not defined anywhere`);
}
for (const token of rootTokens) {
  if (!used.has(token)) problems.push(`theme.css: ${token} is never used`);
}

if (problems.length) {
  console.error(problems.slice(0, 200).join("\n"));
  if (problems.length > 200) console.error(`... and ${problems.length - 200} more`);
  console.error(`\n${problems.length} token problems`);
  process.exit(1);
}
console.log("tokens ok");
