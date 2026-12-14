import { readFile, writeFile } from "node:fs/promises";

const MAP = {
  close: "x",
  search: "search",
  settings: "settings",
  chat: "message-square",
  more: "ellipsis",
  pencil: "pencil",
  paperclip: "paperclip",
  fork: "git-fork",
  copy: "copy",
  trash: "trash-2",
  arrowLeft: "arrow-left",
  arrowRight: "arrow-right",
  reload: "refresh-cw",
  pin: "pin",
  brain: "book-open",
  chevDown: "chevron-down",
  chevRight: "chevron-right",
  check: "check",
  lock: "lock",
  unlock: "lock-open",
  spark: "sparkles",
  wrench: "wrench",
  project: "layers",
  image: "image",
  chart: "chart-line",
  branch: "git-branch",
  alert: "triangle-alert",
  download: "download",
  external: "external-link",
  browser: "app-window",
  rewind: "undo-2",
  terminal: "terminal",
  send: "send",
  desktop: "monitor",
  xCircle: "circle-x",
  phone: "smartphone",
  duo: "tablet-smartphone",
  rotate: "rotate-cw",
  laptop: "laptop",
  panelRight: "panel-right",
  question: "message-circle-question",
  camera: "camera",
};

// Drawn here, not taken from Lucide: every icon in the top bar, and the
// window's own buttons, on one grid so they read as one set.
//
// At 16px a grid unit is 2/3 of a pixel, and pixel k's centre is at
// 0.75 + 1.5k. Every straight line runs along a pixel centre, so it draws as
// one crisp 1px row. Every icon is an odd number of pixels wide and tall
// around the same centre pixel (8, at 12.75), so none sits higher or lower
// than its neighbours. Sizes: 11px for most, 9px for the window buttons,
// fullscreen and +. tests/icons-grid.test.ts checks both rules.
const CUSTOM = {
  menu: '<path d="M5.25 6.75h15" /><path d="M5.25 12.75h15" /><path d="M5.25 18.75h9" />',
  sessions: '<rect width="15" height="10.5" x="5.25" y="9.75" rx="3" /><path d="M8.25 5.25h9" />',
  panel: '<rect width="15" height="12" x="5.25" y="6.75" rx="3" /><path d="M9.75 6.75v12" />',
  // Fullscreen: the window button's own 9px square, as four 3px corners,
  // out to fill and in to leave.
  maximize: '<path d="M6.75 9.75v-3h3" /><path d="M15.75 6.75h3v3" /><path d="M18.75 15.75v3h-3" /><path d="M9.75 18.75h-3v-3" />',
  minimize: '<path d="M9.75 6.75v3h-3" /><path d="M15.75 6.75v3h3" /><path d="M18.75 15.75h-3v3" /><path d="M6.75 15.75h3v3" />',
  winMin: '<path d="M6.75 12.75h12" />',
  winMax: '<path d="M6.75 6.75h12v12h-12z" />',
  winRestore: '<path d="M6.75 9.75h9v9h-9z" /><path d="M9.75 9.75v-3h9v9h-3" />',
  winClose: '<path d="m6.75 6.75 12 12" /><path d="m18.75 6.75-12 12" />',
  home: '<path d="M6.75 11.25v6.75a2.25 2.25 0 0 0 2.25 2.25h7.5a2.25 2.25 0 0 0 2.25-2.25v-6.75" /><path d="m5.25 12.75 7.5-7.5 7.5 7.5" /><path d="M11.25 20.25v-3a1.5 1.5 0 0 1 3 0v3" />',
  plus: '<path d="M12.75 6.75v12" /><path d="M6.75 12.75h12" />',
  globe: '<circle cx="12.75" cy="12.75" r="7.5" /><ellipse cx="12.75" cy="12.75" rx="3" ry="7.5" /><path d="M5.25 12.75h15" />',
  arrowUp: '<path d="M12.75 20.25v-15" /><path d="m7.5 10.5 5.25-5.25 5.25 5.25" />',
  file: '<path d="M6.75 6.75a1.5 1.5 0 0 1 1.5-1.5h6l4.5 4.5v9a1.5 1.5 0 0 1-1.5 1.5h-9a1.5 1.5 0 0 1-1.5-1.5z" /><path d="M14.25 5.25v3a1.5 1.5 0 0 0 1.5 1.5h3" />',
  folder: '<path d="M5.25 17.25v-9a1.5 1.5 0 0 1 1.5-1.5h3.75l3 3h5.25a1.5 1.5 0 0 1 1.5 1.5v6a1.5 1.5 0 0 1-1.5 1.5h-12a1.5 1.5 0 0 1-1.5-1.5z" />',
  plan: '<path d="m5.25 6.75 1.5 1.5 3-3" /><path d="m5.25 18.75 1.5 1.5 3-3" /><path d="M12.75 6.75h7.5" /><path d="M12.75 18.75h7.5" />',
  bot: '<rect width="12" height="10.5" x="6.75" y="9.75" rx="3" /><path d="M12.75 9.75v-4.5" /><path d="M9.75 14.25v1.5" /><path d="M15.75 14.25v1.5" />',
  server: '<rect width="15" height="6" x="5.25" y="5.25" rx="2.25" /><rect width="15" height="6" x="5.25" y="14.25" rx="2.25" /><path d="M8.25 8.25h.01" /><path d="M8.25 17.25h.01" />',
};

// ---- Fitting Lucide's 24px drawings onto the same grid ----------------
//
// A Lucide icon spans 2..22 on its grid. Scaled by 3/4 about the middle it
// spans 5.25..20.25: the same 11px as ours. Every point a line starts, ends
// or turns at is then moved to the nearest pixel centre (a tie goes toward
// the middle, so nothing grows), and curve handles move with their point, so
// straight lines come out crisp and curves keep their shape.
//
// The 12px set is made the same way on its own grid: two units a pixel,
// centres on odd numbers, 9px across around pixel 6 (13).
const R = { step: 1.5, base: 0.75, mid: 12.75 };
const S = { step: 2, base: 1, mid: 13 };
const LUCIDE_TO_R = (v) => 0.75 * v + 3.75;
const LUCIDE_TO_S = (v) => 0.8 * v + 3.4;
const R_TO_S = (v) => (16 / 15) * v - 0.6;

function snapper(grid) {
  return (v) => {
    const k = (v - grid.base) / grid.step;
    const lo = Math.floor(k + 1e-9);
    const frac = k - lo;
    let pick;
    if (Math.abs(frac - 0.5) < 1e-6) pick = grid.base + grid.step * lo < grid.mid ? lo + 1 : lo;
    else pick = frac < 0.5 ? lo : lo + 1;
    return grid.base + grid.step * pick;
  };
}

const fmt = (v) => String(Math.round(v * 1000) / 1000);

/** A path's segments with absolute points: M, L, C, Q, A, Z. */
function absolute(d) {
  const toks = d.match(/[a-zA-Z]|-?(?:\d*\.\d+|\d+\.?)(?:e-?\d+)?/g) ?? [];
  const out = [];
  let i = 0, cmd = "", x = 0, y = 0, sx = 0, sy = 0, lastC = null, lastQ = null;
  const n = () => Number(toks[i++]);
  while (i < toks.length) {
    if (/[a-zA-Z]/.test(toks[i])) cmd = toks[i++];
    const rel = cmd !== cmd.toUpperCase();
    const ax = (v) => (rel ? x + v : v), ay = (v) => (rel ? y + v : v);
    const C = cmd.toUpperCase();
    if (C === "Z") { out.push({ c: "Z" }); x = sx; y = sy; lastC = lastQ = null; continue; }
    if (C === "M") { x = ax(n()); y = ay(n()); sx = x; sy = y; out.push({ c: "M", p: [x, y] }); cmd = rel ? "l" : "L"; lastC = lastQ = null; continue; }
    if (C === "L") { x = ax(n()); y = ay(n()); out.push({ c: "L", p: [x, y] }); lastC = lastQ = null; continue; }
    if (C === "H") { x = ax(n()); out.push({ c: "L", p: [x, y] }); lastC = lastQ = null; continue; }
    if (C === "V") { y = rel ? y + n() : n(); out.push({ c: "L", p: [x, y] }); lastC = lastQ = null; continue; }
    if (C === "C" || C === "S") {
      let c1;
      if (C === "C") c1 = [ax(n()), ay(n())];
      else c1 = lastC ? [2 * x - lastC[0], 2 * y - lastC[1]] : [x, y];
      const c2 = [ax(n()), ay(n())];
      const e = [ax(n()), ay(n())];
      out.push({ c: "C", c1, c2, p: e });
      lastC = c2; lastQ = null; x = e[0]; y = e[1];
      continue;
    }
    if (C === "Q" || C === "T") {
      let q;
      if (C === "Q") q = [ax(n()), ay(n())];
      else q = lastQ ? [2 * x - lastQ[0], 2 * y - lastQ[1]] : [x, y];
      const e = [ax(n()), ay(n())];
      out.push({ c: "Q", q, p: e });
      lastQ = q; lastC = null; x = e[0]; y = e[1];
      continue;
    }
    if (C === "A") {
      const rx = n(), ry = n(), rot = n(), large = n(), sweep = n();
      const e = [ax(n()), ay(n())];
      out.push({ c: "A", r: [rx, ry, rot, large, sweep], p: e });
      x = e[0]; y = e[1]; lastC = lastQ = null;
      continue;
    }
    throw new Error(`path command ${cmd} not handled`);
  }
  return out;
}

/** Moves an icon's shapes by `map`, then onto the grid by `snap`. */
function fit(shapes, map, scale, snap) {
  const pt = ([x, y]) => [map(x), map(y)];
  const out = [];
  for (const m of shapes.matchAll(/<(\w+)\s([^>]*?)\/?>/g)) {
    const [, tag, attrs] = m;
    const at = (k) => Number(new RegExp(`(?:^|\\s)${k}="([^"]+)"`).exec(attrs)?.[1] ?? 0);
    if (tag === "circle" || tag === "ellipse") {
      // Round shapes blend across pixels anyway: moved, never snapped.
      const cx = map(at("cx")), cy = map(at("cy"));
      if (tag === "circle") out.push(`<circle cx="${fmt(cx)}" cy="${fmt(cy)}" r="${fmt(at("r") * scale)}" />`);
      else out.push(`<ellipse cx="${fmt(cx)}" cy="${fmt(cy)}" rx="${fmt(at("rx") * scale)}" ry="${fmt(at("ry") * scale)}" />`);
      continue;
    }
    if (tag === "rect") {
      const x0 = snap(map(at("x"))), y0 = snap(map(at("y")));
      const x1 = snap(map(at("x") + at("width"))), y1 = snap(map(at("y") + at("height")));
      const rx = at("rx") * scale;
      out.push(`<rect width="${fmt(x1 - x0)}" height="${fmt(y1 - y0)}" x="${fmt(x0)}" y="${fmt(y0)}"${rx ? ` rx="${fmt(rx)}"` : ""} />`);
      continue;
    }
    let d;
    if (tag === "path") d = /(?:^|\s)d="([^"]+)"/.exec(attrs)[1];
    else if (tag === "line") d = `M${at("x1")} ${at("y1")}L${at("x2")} ${at("y2")}`;
    else if (tag === "polyline" || tag === "polygon") {
      const nums = /points="([^"]+)"/.exec(attrs)[1].trim().split(/[\s,]+/).map(Number);
      d = nums.reduce((acc, v, i) => acc + (i % 2 ? ` ${v}` : `${i ? "L" : "M"}${v}`), "") + (tag === "polygon" ? "Z" : "");
    } else throw new Error(`shape <${tag}> not handled`);
    // Only the coordinate a straight line runs along is snapped: x for an
    // upright line, y for a level one. Diagonals and curves keep their shape.
    const segs = absolute(d).map((g) => ({ ...g, p: g.p && pt(g.p), c1: g.c1 && pt(g.c1), c2: g.c2 && pt(g.c2), q: g.q && pt(g.q) }));
    const snapX = new Set(), snapY = new Set();
    let start = -1;
    const same = (u, v) => Math.abs(u - v) < 1e-6;
    const straight = (i, j) => {
      const [x0, y0] = segs[i].p, [x1, y1] = segs[j].p;
      if (same(x0, x1) && !same(y0, y1)) snapX.add(i).add(j);
      if (same(y0, y1) && !same(x0, x1)) snapY.add(i).add(j);
    };
    segs.forEach((g, i) => {
      if (g.c === "M") start = i;
      else if (g.c === "L") straight(i - 1, i);
      else if (g.c === "Z") { const last = i - 1; if (start >= 0 && segs[last].p) straight(last, start); g.p = segs[start].p; }
    });
    const delta = segs.map((g, i) => (g.p ? [snapX.has(i) ? snap(g.p[0]) - g.p[0] : 0, snapY.has(i) ? snap(g.p[1]) - g.p[1] : 0] : [0, 0]));
    const at2 = (p, dd) => `${fmt(p[0] + dd[0])} ${fmt(p[1] + dd[1])}`;
    const parts = segs.map((g, i) => {
      if (g.c === "Z") return "Z";
      const end = at2(g.p, delta[i]);
      const before = delta[i - 1] ?? [0, 0];
      if (g.c === "M" || g.c === "L") return `${g.c}${end}`;
      if (g.c === "C") return `C${at2(g.c1, before)} ${at2(g.c2, delta[i])} ${end}`;
      if (g.c === "Q") return `Q${at2(g.q, [(before[0] + delta[i][0]) / 2, (before[1] + delta[i][1]) / 2])} ${end}`;
      const [rx, ry, rot, large, sweep] = g.r;
      return `A${fmt(rx * scale)} ${fmt(ry * scale)} ${rot} ${large} ${sweep} ${end}`;
    });
    out.push(`<path d="${parts.join("")}" />`);
  }
  return out.join("");
}

const snapR = snapper(R);
const snapS = snapper(S);
const regular = {};
const small = {};

const dir = new URL("../node_modules/lucide-static/", import.meta.url);
for (const [name, lucide] of Object.entries(MAP)) {
  const svg = await readFile(new URL(`icons/${lucide}.svg`, dir), "utf8");
  const body = /<svg[^>]*>([\s\S]*)<\/svg>/.exec(svg)?.[1];
  if (!body) throw new Error(`no lucide icon "${lucide}" for ${name}`);
  regular[name] = fit(body, LUCIDE_TO_R, 0.75, snapR);
  small[name] = fit(body, LUCIDE_TO_S, 0.8, snapS);
}
for (const [name, shapes] of Object.entries({ ...CUSTOM, ...(typeof DRAWN === "undefined" ? {} : DRAWN) })) {
  regular[name] = fit(shapes, (v) => v, 1, snapR);
  small[name] = fit(shapes, R_TO_S, 16 / 15, snapS);
}

const { version } = JSON.parse(await readFile(new URL("package.json", dir), "utf8"));
const names = Object.keys(regular);
const rows = (set) => names.map((n) => `  ${n}: ${JSON.stringify(set[n])},`).join("\n");
await writeFile(
  new URL("../src/lib/icons.ts", import.meta.url),
  `// Generated by scripts/icons.mjs from lucide-static ${version} (ISC) and its own drawings. Don't edit by hand.
// Each icon's shapes on a 24-unit box, every line on a pixel centre: ICONS at 16px, ICONS_SMALL at 12px.
export const ICONS: Record<string, string> = {
${rows(regular)}
};

export const ICONS_SMALL: Record<string, string> = {
${rows(small)}
};

export type IconName =
${names.map((n) => `  | "${n}"`).join("\n")};
`,
);
console.log(`icons.ts: ${names.length} icons, each at 16px and 12px`);
