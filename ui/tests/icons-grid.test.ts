import { test } from "node:test";
import assert from "node:assert/strict";
import { ICONS, ICONS_SMALL } from "../src/lib/icons.ts";

// The top bar's icons are drawn at 16px with a 1px line: 1.5 grid units a
// pixel. A straight line only draws crisp when it runs along a pixel's centre
// (0.75 + 1.5k); anywhere else it smears into two soft grey rows, and that
// icon looks lighter and blurrier than its neighbours.
const TOP_BAR = ["menu", "sessions", "panel", "maximize", "minimize", "winMin", "winMax", "winRestore", "winClose", "home", "plus", "globe", "arrowUp", "file", "folder", "plan", "bot", "server"];
const gridOf = (base: number, step: number) => (v: number) => {
  const f = ((((v - base) / step) % 1) + 1) % 1;
  return f < 1e-6 || 1 - f < 1e-6;
};
const onGrid = gridOf(0.75, 1.5);
// At 12px a pixel is two units: centres on the odd numbers.
const onSmallGrid = gridOf(1, 2);

/** The box around a shape's corners, line ends and round parts. */
function bounds(svg: string) {
  const xs: number[] = [], ys: number[] = [];
  const num = (attrs: string, k: string) => Number(new RegExp(`\\b${k}="([\\d.]+)"`).exec(attrs)?.[1] ?? 0);
  for (const r of svg.matchAll(/<rect ([^>]*)\/>/g)) {
    xs.push(num(r[1], "x"), num(r[1], "x") + num(r[1], "width"));
    ys.push(num(r[1], "y"), num(r[1], "y") + num(r[1], "height"));
  }
  for (const c of svg.matchAll(/<(circle|ellipse) ([^>]*)\/>/g)) {
    const cx = num(c[2], "cx"), cy = num(c[2], "cy");
    const rx = c[1] === "circle" ? num(c[2], "r") : num(c[2], "rx"), ry = c[1] === "circle" ? num(c[2], "r") : num(c[2], "ry");
    xs.push(cx - rx, cx + rx);
    ys.push(cy - ry, cy + ry);
  }
  for (const p of points(svg)) {
    xs.push(p.x);
    ys.push(p.y);
  }
  return { cx: (Math.min(...xs) + Math.max(...xs)) / 2, cy: (Math.min(...ys) + Math.max(...ys)) / 2 };
}

/** Every point a path's pen visits. */
function points(svg: string): { x: number; y: number }[] {
  const out: { x: number; y: number }[] = [];
  for (const m of svg.matchAll(/<path d="([^"]+)"/g)) {
    let x = 0, y = 0;
    const toks = m[1].match(/[a-zA-Z]|-?\d*\.?\d+/g) ?? [];
    let i = 0, cmd = "";
    const n = () => Number(toks[i++]);
    while (i < toks.length) {
      if (/[a-zA-Z]/.test(toks[i])) cmd = toks[i++];
      const rel = cmd === cmd.toLowerCase();
      switch (cmd.toUpperCase()) {
        case "M": case "L": { const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; if (cmd === "M") cmd = "L"; if (cmd === "m") cmd = "l"; break; }
        case "H": { const a = n(); x = rel ? x + a : a; break; }
        case "V": { const a = n(); y = rel ? y + a : a; break; }
        case "A": { n(); n(); n(); n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "C": { n(); n(); n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "Q": { n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "Z": continue;
        default: throw new Error(`path command ${cmd} not handled`);
      }
      out.push({ x, y });
    }
  }
  return out;
}

/** Every horizontal or vertical stroke in a shape, as the coordinate it runs along. */
function straightLines(svg: string): { axis: "x" | "y"; at: number }[] {
  const out: { axis: "x" | "y"; at: number }[] = [];
  for (const r of svg.matchAll(/<rect ([^>]*)\/>/g)) {
    const a = (k: string) => Number(new RegExp(`\\b${k}="([\\d.]+)"`).exec(r[1])?.[1] ?? 0);
    out.push({ axis: "x", at: a("x") }, { axis: "x", at: a("x") + a("width") }, { axis: "y", at: a("y") }, { axis: "y", at: a("y") + a("height") });
  }
  for (const m of svg.matchAll(/<path d="([^"]+)"/g)) {
    let x = 0, y = 0, sx = 0, sy = 0;
    const toks = m[1].match(/[a-zA-Z]|-?\d*\.?\d+/g) ?? [];
    let i = 0, cmd = "";
    const n = () => Number(toks[i++]);
    while (i < toks.length) {
      if (/[a-zA-Z]/.test(toks[i])) cmd = toks[i++];
      const rel = cmd === cmd.toLowerCase();
      switch (cmd.toUpperCase()) {
        case "M": { const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; sx = x; sy = y; cmd = rel ? "l" : "L"; break; }
        case "L": { const a = n(), b = n(); const nx = rel ? x + a : a, ny = rel ? y + b : b; if (nx === x && ny !== y) out.push({ axis: "x", at: x }); if (ny === y && nx !== x) out.push({ axis: "y", at: y }); x = nx; y = ny; break; }
        case "H": { const a = n(); const nx = rel ? x + a : a; if (Math.abs(nx - x) > 0.1) out.push({ axis: "y", at: y }); x = nx; break; }
        case "V": { const a = n(); const ny = rel ? y + a : a; if (Math.abs(ny - y) > 0.1) out.push({ axis: "x", at: x }); y = ny; break; }
        case "A": { n(); n(); n(); n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "C": { n(); n(); n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "Q": { n(); n(); const a = n(), b = n(); x = rel ? x + a : a; y = rel ? y + b : b; break; }
        case "Z": { if (x === sx && y !== sy) out.push({ axis: "x", at: x }); if (y === sy && x !== sx) out.push({ axis: "y", at: y }); x = sx; y = sy; break; }
        default: throw new Error(`path command ${cmd} not handled`);
      }
    }
  }
  return out;
}

test("every icon draws every straight line on a whole pixel, at 16px and at 12px", () => {
  for (const name of Object.keys(ICONS)) {
    assert.deepEqual(straightLines(ICONS[name]).filter((l) => !onGrid(l.at)), [], `${name} has a line between pixels at 16px`);
    assert.deepEqual(straightLines(ICONS_SMALL[name]).filter((l) => !onSmallGrid(l.at)), [], `${name} has a line between pixels at 12px`);
  }
});

test("the top bar's icons share one centre pixel, so none sits higher or lower", () => {
  for (const name of TOP_BAR) {
    const { cx, cy } = bounds(ICONS[name]);
    assert.ok(Math.abs(cx - 12.75) < 0.01 && Math.abs(cy - 12.75) < 0.01, `${name} is centred at ${cx}, ${cy}, not 12.75`);
  }
});

test("the grid check catches a line between pixels", () => {
  assert.equal(straightLines('<path d="M3 12h18" />').some((l) => !onGrid(l.at)), true);
});
