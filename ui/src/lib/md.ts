import MarkdownIt from "markdown-it";
import DOMPurify from "dompurify";
import { writable } from "svelte/store";
import { toast } from "./toast";
import { reportMarkdown } from "./mdReport";
import { mathmlDraws, mathRule, readableTex, webMathml } from "./mdMath";
import { readSafely } from "./mdSafe";
import { splitBlocks } from "./liveBlocks";
import { bareWebRefs, chipLabel, fileRefHref, fileRefs, gitRefs, vaultRefs, wholeRef, wikiRefs } from "./linkRules";
import { createSlugger } from "./headings";
import { pictureAt, withoutHalfPicture, type Picture } from "./pictureText";

export const richReady = writable(false);

type Katex = { renderToString: (tex: string, opts: Record<string, unknown>) => string };
type Hljs = { getLanguage: (name: string) => { name?: string } | undefined; highlight: (code: string, opts: { language: string }) => { value: string } };

let katex: Katex | null = null;
let hljs: Hljs | null = null;
let richPromise: Promise<void> | null = null;

export function ensureRich(): Promise<void> {
  if (!richPromise) {
    richPromise = (async () => {
      const [k, h, langs] = await Promise.all([
        import("katex"),
        import("highlight.js/lib/core"),
        Promise.all([
          import("highlight.js/lib/languages/rust"),
          import("highlight.js/lib/languages/python"),
          import("highlight.js/lib/languages/javascript"),
          import("highlight.js/lib/languages/typescript"),
          import("highlight.js/lib/languages/bash"),
          import("highlight.js/lib/languages/json"),
          import("highlight.js/lib/languages/ini"),
          import("highlight.js/lib/languages/xml"),
          import("highlight.js/lib/languages/css"),
          import("highlight.js/lib/languages/sql"),
          import("highlight.js/lib/languages/go"),
          import("highlight.js/lib/languages/markdown"),
          import("highlight.js/lib/languages/yaml"),
          import("highlight.js/lib/languages/diff"),
          import("highlight.js/lib/languages/c"),
          import("highlight.js/lib/languages/cpp"),
        ]),
        import("katex/dist/katex.min.css"),
      ]);
      katex = ((k as any).default ?? k) as Katex;
      const core = ((h as any).default ?? h) as Hljs & { registerLanguage: (name: string, lang: unknown) => void };
      const [rust, python, javascript, typescript, bash, json, ini, xml, css, sql, go, markdown, yaml, diff, c, cpp] =
        langs.map((m) => (m as any).default ?? m);
      core.registerLanguage("rust", rust);
      core.registerLanguage("rs", rust);
      core.registerLanguage("python", python);
      core.registerLanguage("py", python);
      core.registerLanguage("javascript", javascript);
      core.registerLanguage("js", javascript);
      core.registerLanguage("jsx", javascript);
      core.registerLanguage("typescript", typescript);
      core.registerLanguage("ts", typescript);
      core.registerLanguage("tsx", typescript);
      core.registerLanguage("bash", bash);
      core.registerLanguage("sh", bash);
      core.registerLanguage("shell", bash);
      core.registerLanguage("zsh", bash);
      core.registerLanguage("ps1", bash);
      core.registerLanguage("powershell", bash);
      core.registerLanguage("json", json);
      core.registerLanguage("jsonc", json);
      core.registerLanguage("toml", ini);
      core.registerLanguage("ini", ini);
      core.registerLanguage("xml", xml);
      core.registerLanguage("html", xml);
      core.registerLanguage("svg", xml);
      core.registerLanguage("svelte", xml);
      core.registerLanguage("css", css);
      core.registerLanguage("scss", css);
      core.registerLanguage("sql", sql);
      core.registerLanguage("go", go);
      core.registerLanguage("golang", go);
      core.registerLanguage("markdown", markdown);
      core.registerLanguage("md", markdown);
      core.registerLanguage("yaml", yaml);
      core.registerLanguage("yml", yaml);
      core.registerLanguage("diff", diff);
      core.registerLanguage("patch", diff);
      core.registerLanguage("c", c);
      core.registerLanguage("h", c);
      core.registerLanguage("cpp", cpp);
      core.registerLanguage("cc", cpp);
      core.registerLanguage("hpp", cpp);
      hljs = core;
      mdCache.clear();
      richReady.set(true);
    })().catch((e) => {
      toast(`Code highlighting and math are off: ${e}`, true);
    });
  }
  return richPromise;
}

const md = new MarkdownIt({
  html: false,
  linkify: true,
});
// Told once each: a reply being written is read again on every frame.
const told = new Set<string>();
readSafely(md, (e) => {
  if (told.has(String(e))) return;
  told.add(String(e));
  reportError(e);
});
// linkify takes any two-letter country code as a domain, so README.md, main.rs and app.py became
// web links to http://README.md.
const WEB_ENDINGS = new Set(
  "com net org edu gov int mil io dev app ai co me info biz xyz tech site online page cloud blog news shop store wiki de uk us eu fr nl be ch at es it pt pl se no dk fi ie ca au nz jp kr cn in br mx ru ua tv fm gg ly".split(" "),
);
md.core.ruler.after("linkify", "parzi-bare-names", (state) => {
  for (const block of state.tokens) {
    const kids = block.type === "inline" ? block.children : null;
    if (!kids) continue;
    for (let i = 0; i + 2 < kids.length; i++) {
      const [open, text, close] = [kids[i], kids[i + 1], kids[i + 2]];
      if (open.type !== "link_open" || open.markup !== "linkify" || close.type !== "link_close") continue;
      const shown = text.content;
      if (/^[a-z][a-z0-9+.-]*:|^www\./i.test(shown) || shown.includes("@")) continue;
      const host = shown.split(/[/?#:]/)[0];
      if (WEB_ENDINGS.has(host.slice(host.lastIndexOf(".") + 1).toLowerCase())) continue;
      // A path, query or fragment never belongs to a filename: keep it a link.
      if (/[/?#]/.test(shown)) continue;
      kids.splice(i, 3, text);
    }
  }
});

// Schemeless intranet hosts, localhost and bare IPs never survive linkify,
md.core.ruler.after("parzi-bare-names", "parzi-bare-links", (state) => {
  for (const block of state.tokens) {
    if (block.type !== "inline" || !block.children) continue;
    const kids = block.children;
    let depth = 0;
    for (let i = 0; i < kids.length; i++) {
      const tok = kids[i];
      if (tok.type === "link_open") { depth++; continue; }
      if (tok.type === "link_close") { depth = Math.max(0, depth - 1); continue; }
      if (depth > 0 || tok.type !== "text") continue;
      const refs = bareWebRefs(tok.content);
      if (!refs.length) continue;
      const nodes: typeof kids = [];
      let at = 0;
      for (const r of refs) {
        if (r.index > at) {
          const plain = new state.Token("text", "", 0);
          plain.content = tok.content.slice(at, r.index);
          nodes.push(plain);
        }
        const open = new state.Token("link_open", "a", 1);
        open.attrs = [["href", r.href]];
        const label = new state.Token("text", "", 0);
        label.content = tok.content.slice(r.index, r.index + r.length);
        const close = new state.Token("link_close", "a", -1);
        nodes.push(open, label, close);
        at = r.index + r.length;
      }
      if (at < tok.content.length) {
        const tail = new state.Token("text", "", 0);
        tail.content = tok.content.slice(at);
        nodes.push(tail);
      }
      kids.splice(i, 1, ...nodes);
      i += nodes.length - 1;
    }
  }
});

const defaultValidateLink = md.validateLink.bind(md);
md.validateLink = (url: string) => {
  if (/^(?:file|brain|parzi|asset):|^[a-z]:[\\/]/i.test(url)) return true;
  return defaultValidateLink(url);
};

function texHtml(tex: string, display: boolean): string | null {
  if (!tex.trim() || !katex) return null;
  try {
    const mathml = mathmlDraws(tex);
    const html = katex.renderToString(readableTex(tex, display), {
      displayMode: display,
      throwOnError: false,
      output: mathml ? "mathml" : "html",
      strict: false,
    });
    // The TeX stays on the formula, so a copy or a quote of it reads as TeX
    // (selectionText.ts) rather than one symbol per line.
    const tagged = html.replace('<span class="katex">', `<span class="katex" data-tex="${escapeAttr(tex)}">`);
    return mathml ? webMathml(tagged) : tagged;
  } catch {
    return null;
  }
}

function escapeAttr(v: string): string {
  return v.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

md.block.ruler.before(
  "fence",
  "parzi-math-block",
  (state, start, end, silent) => {
    if (state.sCount[start] - state.blkIndent >= 4) return false;
    const firstPos = state.bMarks[start] + state.tShift[start];
    const firstMax = state.eMarks[start];
    const first = state.src.slice(firstPos, firstMax).trim();
    let openDelim: "$$" | "\\[" | null = null;
    let closeDelim: "$$" | "\\]" | null = null;
    if (first.startsWith("$$")) {
      openDelim = "$$";
      closeDelim = "$$";
    } else if (first.startsWith("\\[")) {
      openDelim = "\\[";
      closeDelim = "\\]";
    } else {
      return false;
    }
    let line = start;
    let body = first.slice(openDelim.length);
    const inlineClose = body.indexOf(closeDelim);
    if (inlineClose >= 0) {
      if (body.slice(inlineClose + closeDelim.length).trim()) return false;
      body = body.slice(0, inlineClose);
    } else {
      line++;
      const parts: string[] = [body];
      let closed = false;
      for (; line < end; line++) {
        const pos = state.bMarks[line] + state.tShift[line];
        const max = state.eMarks[line];
        const text = state.src.slice(pos, max);
        const cut = text.indexOf(closeDelim);
        if (cut >= 0) {
          parts.push(text.slice(0, cut));
          closed = true;
          break;
        }
        parts.push(text);
      }
      if (!closed) return false;
      body = parts.join("\n");
    }
    if (!body.trim()) return false;
    if (silent) return true;
    const tok = state.push("parzi_math", "div", 0);
    tok.content = body;
    tok.meta = { display: true };
    tok.map = [start, line + 1];
    state.line = line + 1;
    return true;
  },
  { alt: ["paragraph", "reference", "blockquote", "list"] },
);

md.inline.ruler.before("escape", "parzi-math-inline", mathRule);

// A picture on this computer, ![caption](C:\shots\page 1.png): Markdown's own
// rule stops at the space and eats the backslashes.
md.inline.ruler.before("image", "parzi-picture", (state, silent) => {
  if (state.src.charCodeAt(state.pos) !== 0x21) return false;
  const pic = pictureAt(state.src, state.pos);
  if (!pic) return false;
  if (!silent) state.push("parzi_picture", "img", 0).meta = pic;
  state.pos += pic.length;
  return true;
});

function pictureHtml(pic: Picture): string {
  const src = fileRefHref(pic.path).replace(/[?#]/g, encodeURIComponent);
  return `<img src="${escapeAttr(src)}" data-pic="${escapeAttr(pic.path)}" alt="${escapeAttr(pic.caption)}">`;
}

md.renderer.rules.parzi_picture = (tokens, idx) => pictureHtml(tokens[idx].meta as Picture);

// On a line of its own it is a figure with its caption; several on one line
// stand side by side.
md.core.ruler.push("parzi-figures", (state) => {
  const toks = state.tokens;
  for (let i = 0; i + 2 < toks.length; i++) {
    if (toks[i].type !== "paragraph_open" || toks[i + 1].type !== "inline") continue;
    const kids = (toks[i + 1].children ?? []).filter((t) => t.type !== "softbreak" && !(t.type === "text" && !t.content.trim()));
    if (!kids.length || kids.some((t) => t.type !== "parzi_picture")) continue;
    const fig = new state.Token("parzi_figures", "", 0);
    fig.block = true;
    fig.level = toks[i].level;
    fig.map = toks[i].map;
    fig.meta = kids.map((t) => t.meta as Picture);
    toks.splice(i, 3, fig);
  }
});

md.renderer.rules.parzi_figures = (tokens, idx) => {
  const pics = tokens[idx].meta as Picture[];
  const all = pics.map((p) => `<figure class="shot">${pictureHtml(p)}${p.caption ? `<figcaption>${md.renderInline(p.caption)}</figcaption>` : ""}</figure>`).join("");
  return pics.length > 1 ? `<div class="shots">${all}</div>` : all;
};

md.renderer.rules.parzi_math = (tokens, idx) => {
  const tok = tokens[idx];
  const html = texHtml(tok.content, !!tok.meta?.display);
  if (html) return tok.meta?.display ? `<div class="md-math">${html}</div>` : html;
  const esc = tok.content.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  return tok.meta?.display ? `$$${esc}$$` : `$${esc}$`;
};

const PLAIN_FENCES = new Set([
  "",
  "code",
  "text",
  "txt",
  "ascii",
  "tree",
  "console",
  "terminal",
  "log",
]);

let streamingFence = false;
/** Lines a code block shows before it folds; theme.css sizes .clamped to the same. */
const CLAMP_LINES = 20;

function linkWholeLine(l: string): string {
  // Fenced code stays code: only a line that is exactly one vault/file/SHA/
  // branch/UUID ref becomes the same file-ref chip used in prose.
  const ref = wholeRef(l);
  if (!ref) return escapeHtml(l) || " ";
  const m = /^(\s*)(.*?)(\s*)$/.exec(l) ?? ["", "", l, ""];
  const label = ref.label ?? chipLabel(ref.path, ref.vault);
  return `${escapeHtml(m[1])}<a class="file-ref" href="${escapeHtml(ref.path)}" title="${escapeHtml(label)}">${escapeHtml(label)}</a>${escapeHtml(m[3])}`;
}

md.renderer.rules.fence = (tokens, idx) => {
  const tok = tokens[idx];
  const lang = (tok.info || "").trim().split(/\s+/)[0] || "";
  const safeLang = lang.replace(/[^\w+#.-]/g, "");
  const body = tok.content.replace(/\n$/, "");
  const lines = body.split("\n");
  let code: string;
  if (safeLang === "diff" || safeLang === "patch") {
    code = lines
      .map((l) => {
        const cls = l.startsWith("+") && !l.startsWith("+++") ? " dl-add" : l.startsWith("-") && !l.startsWith("---") ? " dl-del" : "";
        return `<span class="dl-line${cls}">${linkWholeLine(l)}</span>`;
      })
      .join("\n");
  } else {
    const plain = streamingFence || !hljs || PLAIN_FENCES.has(lang.toLowerCase()) || !hljs.getLanguage(lang);
    try {
      code =
        plain || !hljs
          ? lines.map(linkWholeLine).join("\n")
          : hljs.highlight(body, { language: lang }).value;
    } catch {
      code = lines.map(linkWholeLine).join("\n");
    }
  }
  const cols = isDiagram(lang, body) ? Math.max(...lines.map((l) => [...l].length)) : 0;
  // A long block is clamped while it is written too, showing its newest lines, so it stops
  // growing at the clamp instead of jumping back up to it when its fence closes.
  const long = !cols && lines.length > CLAMP_LINES;
  const expand = long ? `<button class="code-expand" data-expand data-label="Show all ${lines.length} lines">Show all ${lines.length} lines</button>` : "";
  // A command still being written counts as one line, so its box keeps its shape when it is done.
  const named = !PLAIN_FENCES.has(lang.toLowerCase());
  const one = lines.length === 1 && !cols && (!streamingFence || SHELL.has(lang.toLowerCase()));
  const copy = `<button class="code-copy" data-copy>Copy</button>`;
  const head = named && !one ? `<div class="code-head"><span>${langName(lang, safeLang)}</span>${copy}</div>` : "";
  const shape = one ? " one" : named ? "" : " bare";
  const cls = cols ? " diagram" : long ? (streamingFence ? " clamped writing" : " clamped") : "";
  const style = cols ? ` style="--cols:${cols}"` : "";
  return `<div class="codeblock${shape}${cls}"${style}>${head}<pre><code>${code}</code></pre>${head ? "" : copy}${expand}</div>`;
};

const SHELL = new Set(["bash", "sh", "shell", "zsh", "console", "powershell", "pwsh", "ps1", "bat", "cmd"]);

/** "TypeScript" for ts, once the highlighter is there to ask. */
function langName(lang: string, safe: string): string {
  const known = hljs?.getLanguage(lang)?.name?.split(",")[0];
  return known ? escapeHtml(known) : safe;
}

const BOX = /[─-╿▀-▟]/g;

export function isDiagram(lang: string, body: string): boolean {
  if (!PLAIN_FENCES.has(lang.toLowerCase())) return false;
  return (body.match(BOX)?.length ?? 0) >= 6;
}

export function codeBlockClick(el: HTMLElement): boolean {
  const copyBtn = el.closest<HTMLElement>("[data-copy]");
  if (copyBtn) {
    const code = copyBtn.closest(".codeblock")?.querySelector("code")?.textContent ?? "";
    navigator.clipboard.writeText(code).then(
      () => {
        copyBtn.textContent = "Copied";
        setTimeout(() => (copyBtn.textContent = "Copy"), 1200);
      },
      (e) => toast(`Couldn't copy: ${e}`, true),
    );
    return true;
  }
  const expand = el.closest<HTMLElement>("[data-expand]");
  if (expand) {
    const block = expand.closest(".codeblock");
    block?.classList.toggle("clamped");
    expand.textContent = block?.classList.contains("clamped") ? (expand.dataset.label ?? "Show all") : "Show less";
    return true;
  }
  return false;
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

const TASK_MARK = /^\[([ xX])\]\s+/;

md.core.ruler.before("inline", "parzi-tasklists", (state) => {
  const toks = state.tokens;
  for (let i = 0; i < toks.length; i++) {
    const tok = toks[i];
    if (tok.type !== "inline") continue;
    const m = TASK_MARK.exec(tok.content);
    if (!m) continue;
    let j = i - 1;
    while (j >= 0 && toks[j].type === "paragraph_open") j--;
    if (j < 0 || toks[j].type !== "list_item_open") continue;
    const done = m[1] !== " ";
    tok.content = (done ? "☑ " : "☐ ") + tok.content.slice(m[0].length);
    toks[j].attrJoin("class", done ? "task done" : "task");
  }
});

const FRONT_LINE = /^([A-Za-z][A-Za-z0-9 _-]*):[ \t]+(\S.*)$/;

md.core.ruler.push("parzi-front", (state) => {
  const toks = state.tokens;
  let at = 0;
  if (toks[at]?.type === "heading_open") at += 3;
  if (toks[at]?.type !== "paragraph_open" || toks[at + 1]?.type !== "inline") return;
  const lines = toks[at + 1].content.split("\n");
  if (lines.length < 2 || !lines.every((l) => FRONT_LINE.test(l))) return;
  const front = new state.Token("parzi_front", "", 0);
  front.content = toks[at + 1].content;
  toks.splice(at, 3, front);
});

md.renderer.rules.parzi_front = (tokens, idx) => {
  const rows = tokens[idx].content
    .split("\n")
    .map((l) => FRONT_LINE.exec(l))
    .filter((m): m is RegExpExecArray => !!m)
    .map((m) => `<dt>${escapeHtml(m[1])}</dt><dd>${escapeHtml(m[2])}</dd>`)
    .join("");
  return `<dl class="md-front">${rows}</dl>`;
};

md.core.ruler.push("parzi-file-links", (state) => {
  for (const block of state.tokens) {
    if (block.type !== "inline" || !block.children) continue;
    const kids = block.children;
    let depth = 0;
    for (let i = 0; i < kids.length; i++) {
      const tok = kids[i];
      if (tok.type === "link_open") {
        depth++;
        continue;
      }
      if (tok.type === "link_close") {
        depth = Math.max(0, depth - 1);
        continue;
      }
      if (depth > 0) continue;
      if (tok.type === "code_inline") {
        // Inline code stays code — unless the whole span is one ref, in
        // which case it becomes the same chip used in prose.
        const ref = wholeRef(tok.content);
        if (!ref) continue;
        const shown = ref.label ?? chipLabel(ref.path, ref.vault);
        const open = new state.Token("link_open", "a", 1);
        open.attrs = [
          ["href", ref.path],
          ["class", "file-ref"],
          ["title", shown],
        ];
        const label = new state.Token("text", "", 0);
        label.content = shown;
        const close = new state.Token("link_close", "a", -1);
        kids.splice(i, 1, open, label, close);
        i += 2;
        continue;
      }
      if (tok.type !== "text") continue;
      // Wikilinks and vault notes win ties over workspace paths and git refs.
      const refs = [
        ...wikiRefs(tok.content).map((r) => ({ index: r.index, length: r.length, href: r.path, label: r.label, title: r.label, pri: 0 })),
        ...vaultRefs(tok.content).map((r) => ({ index: r.index, length: r.length, href: r.path, label: chipLabel(r.path, true), title: r.path, pri: 1 })),
        ...fileRefs(tok.content).map((r) => ({ index: r.index, length: r.length, href: fileRefHref(r.path), label: r.path, title: r.path, pri: 2 })),
        ...gitRefs(tok.content).map((r) => ({ index: r.index, length: r.length, href: r.path, label: chipLabel(r.path, false), title: r.path, pri: 3 })),
      ]
        .sort((a, b) => a.index - b.index || a.pri - b.pri || b.length - a.length)
        .filter((r, idx, all) => !all.slice(0, idx).some((p) => r.index < p.index + p.length));
      if (!refs.length) continue;
      const nodes: typeof kids = [];
      let at = 0;
      for (const r of refs) {
        if (r.index > at) {
          const plain = new state.Token("text", "", 0);
          plain.content = tok.content.slice(at, r.index);
          nodes.push(plain);
        }
        const open = new state.Token("link_open", "a", 1);
        open.attrs = [
          ["href", r.href],
          ["class", "file-ref"],
          ["title", r.title],
        ];
        const label = new state.Token("text", "", 0);
        label.content = r.label;
        const close = new state.Token("link_close", "a", -1);
        nodes.push(open, label, close);
        at = r.index + r.length;
      }
      if (at < tok.content.length) {
        const tail = new state.Token("text", "", 0);
        tail.content = tok.content.slice(at);
        nodes.push(tail);
      }
      kids.splice(i, 1, ...nodes);
      i += nodes.length - 1;
    }
  }
});

reportMarkdown(md);

function headingPlainText(tokens: { type: string; content: string; children?: unknown[] | null }[] | null | undefined): string {
  if (!tokens) return "";
  let out = "";
  for (const t of tokens) {
    if (t.type === "text" || t.type === "code_inline") out += t.content;
    else if (t.type === "softbreak" || t.type === "hardbreak") out += " ";
    else if (Array.isArray(t.children) && t.children.length) {
      out += headingPlainText(t.children as { type: string; content: string; children?: unknown[] | null }[]);
    }
  }
  return out;
}

md.core.ruler.push("parzi-heading-ids", (state) => {
  const slug = createSlugger();
  const toks = state.tokens;
  for (let i = 0; i + 1 < toks.length; i++) {
    if (toks[i].type !== "heading_open" || toks[i + 1].type !== "inline") continue;
    const text = headingPlainText(toks[i + 1].children) || toks[i + 1].content;
    const id = slug(text);
    if (id) toks[i].attrSet("id", id);
  }
});

const mdCache = new Map<string, string>();
// Replies are cached block by block: room for a long thread's worth.
const MD_CACHE_MAX = 3000;

const LOCAL_IMAGE = /^(data:image\/|asset:|https?:\/\/asset\.localhost\/)/i;

DOMPurify.addHook("afterSanitizeAttributes", (node) => {
  const tag = (node.tagName ?? "").toLowerCase();
  if (tag === "a") {
    const href = node.getAttribute("href");
    if (href && /^data:/i.test(href.trim())) node.removeAttribute("href");
    if (!href || !href.trim().startsWith("#")) {
      node.setAttribute("target", "_blank");
      node.setAttribute("rel", "noopener noreferrer");
    }
  } else if (tag === "img" || tag === "image") {
    const rawSrc = node.getAttribute("src")?.trim() ?? "";
    const refs = ["src", "href", "xlink:href"].map((a) => node.getAttribute(a)).filter((v): v is string => v !== null);
    if (node.hasAttribute("srcset") || !refs.length || refs.some((v) => !LOCAL_IMAGE.test(v))) {
      for (const a of ["src", "srcset", "href", "xlink:href"]) node.removeAttribute(a);
      if (tag === "img" && rawSrc && !/^(?:https?:|data:|blob:|javascript:|\/\/|\\\\)/i.test(rawSrc)) {
        node.setAttribute("data-local-src", rawSrc);
      } else {
        node.setAttribute("title", "Remote image not loaded");
      }
    }
  }
});

/** Wraps text in a backtick fence longer than any backtick run inside it. */
export function fenced(text: string, lang = ""): string {
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((r) => r.length));
  const fence = "`".repeat(longest + 1);
  return `${fence}${lang}\n${text.replace(/\n$/, "")}\n${fence}`;
}

export function renderMarkdown(src: string, cache = true): string {
  if (src.includes("```") || src.includes("~~~") || src.includes("$") || src.includes("\\(") || src.includes("\\[")) void ensureRich();
  if (cache) {
    const hit = mdCache.get(src);
    if (hit !== undefined) {
      return hit;
    }
  }
  const res = DOMPurify.sanitize(md.render(src), {
    ALLOWED_URI_REGEXP: /^(?:(?:https?|parzi|brain|file|asset):|[a-z]:[\\/]|data:image\/|[^a-z]|[a-z+.\-]+(?:[^a-z+.\-:]|$))/i,
  });
  if (!cache) return res;
  if (mdCache.size >= MD_CACHE_MAX) {
    const first = mdCache.keys().next().value;
    if (first !== undefined) mdCache.delete(first);
  }
  mdCache.set(src, res);
  return res;
}

export function mdHtml(src: string, _rev: unknown, cache = true): string {
  return renderMarkdown(src, cache);
}

/** A reply in a thread as HTML, put together from its top-level blocks, each rendered on its own
 *  and cached. */
export function replyHtml(src: string, _rev: unknown): string {
  if (src.length < 600 || /^ {0,3}\[[^\]]+\]:/m.test(src)) return renderMarkdown(src);
  const key = "\u0002" + src;
  const hit = mdCache.get(key);
  if (hit !== undefined) return hit;
  const blocks = splitBlocks(src, md.parse(src, {}));
  const html = blocks.length < 2 ? renderMarkdown(src) : blocks.map((b) => renderMarkdown(b)).join("");
  if (mdCache.size >= MD_CACHE_MAX) {
    const first = mdCache.keys().next().value;
    if (first !== undefined) mdCache.delete(first);
  }
  mdCache.set(key, html);
  return html;
}

export { splitSegments } from "./segments";

/** True while the fence being rendered is still open: it stays plain and
 *  plain until it closes, so it does not recolour mid-way. */
function fenceOpen(text: string): boolean {
  let mark = "";
  for (const line of text.split("\n")) {
    const f = /^(`{3,}|~{3,})/.exec(line.trim());
    if (!f) continue;
    if (!mark) mark = f[1][0];
    else if (f[1][0] === mark) mark = "";
  }
  return !!mark;
}

/** The streaming reply's top-level blocks, as this renderer parses it. */
export function liveBlocks(text: string): string[] {
  const lines = text.split("\n");
  // Parses from two blocks back, not from the top: anything before that is finished.
  const from = text.startsWith(livePrev.text) && livePrev.starts.length > 2 ? livePrev.starts[livePrev.starts.length - 2] : 0;
  const tokens = md.parse(from ? lines.slice(from).join("\n") : text, {});
  const starts = [...livePrev.starts.slice(0, from ? livePrev.starts.length - 2 : 0), ...blockStarts(tokens, from)];
  livePrev = { text, starts };
  return splitBlocks(text, starts.map((s) => ({ level: 0, nesting: 1, map: [s, s] as [number, number] })), lines);
}

/** Where the last streamed reply's blocks start, by line. */
let livePrev: { text: string; starts: number[] } = { text: "\u0000", starts: [] };

/** The lines top-level blocks start on, shifted by `base`. */
function blockStarts(tokens: { level: number; nesting: number; map: [number, number] | null }[], base: number): number[] {
  const out: number[] = [];
  for (const t of tokens) {
    if (t.level === 0 && t.map && t.nesting !== -1 && t.map[0] + base !== out[out.length - 1]) out.push(t.map[0] + base);
  }
  if (out.length) out[0] = base;
  return out;
}

/** The live reply as HTML, one string per block. */
export function liveHtml(text: string, _rev: unknown): string[] {
  const blocks = liveBlocks(text);
  return blocks.map((b, i) => {
    if (i < blocks.length - 1) return renderMarkdown(b);
    streamingFence = fenceOpen(b);
    try {
      return renderMarkdown(streamingFence ? b : withoutHalfPicture(b), false);
    } finally {
      streamingFence = false;
    }
  });
}

/** Keeps a container's children in step with a list of HTML blocks, replacing only the blocks
 *  whose HTML changed. */
export function htmlBlocks(node: HTMLElement, blocks: string[]) {
  let shown: { html: string; nodes: Node[] }[] = [];
  const parse = (html: string): Node[] => {
    const t = document.createElement("template");
    t.innerHTML = html;
    return Array.from(t.content.childNodes);
  };
  function update(next: string[]) {
    for (let i = 0; i < next.length; i++) {
      if (shown[i]?.html === next[i]) continue;
      const nodes = parse(next[i]);
      const old = shown[i]?.nodes ?? [];
      if (!old.length) {
        for (const n of nodes) if (n instanceof Element) n.classList.add("stream-in");
      }
      const before = old[0] ?? shown[i + 1]?.nodes[0] ?? null;
      for (const n of nodes) node.insertBefore(n, before && before.parentNode === node ? before : null);
      for (const n of old) n.parentNode?.removeChild(n);
      shown[i] = { html: next[i], nodes };
    }
    for (const gone of shown.slice(next.length)) for (const n of gone.nodes) n.parentNode?.removeChild(n);
    shown = shown.slice(0, next.length);
  }
  update(blocks);
  return { update };
}
