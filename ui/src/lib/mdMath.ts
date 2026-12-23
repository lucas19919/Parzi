import type { StateInline } from "markdown-it";

export interface MathSpan {
  display: boolean;
  tex: string;
  next: number;
}

// Inline math draws fractions, sums and integrals in KaTeX's compact text
// style, about two thirds size: De/Dt in a sentence is too small to read. They
// get display size instead; an author's \tfrac (asked small) stays small.
const TALL = /\\(?:frac|dfrac|sum|prod|int|iint|iiint|oint|lim|binom)(?![a-zA-Z])/;

export function readableTex(tex: string, display: boolean): string {
  if (display || !TALL.test(tex) || /\\(?:displaystyle|textstyle|scriptstyle)/.test(tex)) return tex;
  return `\\displaystyle ${tex}`;
}

function isEscaped(src: string, pos: number): boolean {
  let count = 0;
  for (let i = pos - 1; i >= 0 && src[i] === "\\"; i--) count++;
  return count % 2 === 1;
}

export function mathAt(src: string, pos: number): MathSpan | null {
  if (src[pos] === "\\" && !isEscaped(src, pos)) {
    const ch = src[pos + 1];
    if (ch === "(" || ch === "[") {
      const display = ch === "[";
      const closeCh = display ? "]" : ")";
      const open = pos + 2;
      for (let end = open; end < src.length - 1; end++) {
        if (src[end] === "\n" && src[end + 1] === "\n") return null;
        if (src[end] === "\\" && src[end + 1] === closeCh && !isEscaped(src, end)) {
          const tex = src.slice(open, end);
          if (!tex.trim()) return null;
          return { display, tex, next: end + 2 };
        }
      }
      return null;
    }
  }

  if (src[pos] !== "$" || isEscaped(src, pos)) return null;
  const display = src[pos + 1] === "$";
  const open = display ? pos + 2 : pos + 1;
  if (!display && /\s/.test(src[open] ?? " ")) return null;
  for (let end = open; end < src.length; end++) {
    const c = src[end];
    if (c === "\n") {
      if (!display || src[end + 1] === "\n") return null;
      continue;
    }
    if (c !== "$" || isEscaped(src, end)) continue;
    if (display) {
      if (src[end + 1] !== "$") continue;
    } else if (src[end + 1] === "$" || /\s/.test(src[end - 1]) || /\d/.test(src[end + 1] ?? "")) {
      continue;
    }
    const tex = src.slice(open, end);
    if (!tex.trim()) return null;
    return { display, tex, next: display ? end + 2 : end + 1 };
  }
  return null;
}

// Math is drawn by the webview as MathML: a formula is a handful of elements
// instead of KaTeX's ~50 nested spans, which is what made long, math-heavy
// threads slow to scroll and resize. Chromium's MathML has no boxes or
// strike-outs (menclose) and ignores column alignment, so formulas that use
// them keep KaTeX's drawing.
const NEEDS_SPANS =
  /\\(?:boxed|cancel|bcancel|xcancel|sout|fbox|colorbox|fcolorbox|phase|angl|enclose|tag)(?![a-zA-Z])|\\begin\{(?:aligned|alignedat|align\*?|alignat\*?|cases|dcases|rcases|drcases|array|darray|split|eqnarray\*?|CD)\}/;

export function mathmlDraws(tex: string): boolean {
  return !NEEDS_SPANS.test(tex);
}

// Chromium ignores mathvariant, so \mathbb{R} or \mathbf{v} would come out
// as a plain letter. The letters become their Unicode math forms instead.
type Starts = { upper: number; lower: number; digit?: number; greekUpper?: number; greekLower?: number };
const VARIANTS: Record<string, Starts> = {
  bold: { upper: 0x1d400, lower: 0x1d41a, digit: 0x1d7ce, greekUpper: 0x1d6a8, greekLower: 0x1d6c2 },
  italic: { upper: 0x1d434, lower: 0x1d44e, greekUpper: 0x1d6e2, greekLower: 0x1d6fc },
  "bold-italic": { upper: 0x1d468, lower: 0x1d482, greekUpper: 0x1d71c, greekLower: 0x1d736 },
  script: { upper: 0x1d49c, lower: 0x1d4b6 },
  "bold-script": { upper: 0x1d4d0, lower: 0x1d4ea },
  fraktur: { upper: 0x1d504, lower: 0x1d51e },
  "double-struck": { upper: 0x1d538, lower: 0x1d552, digit: 0x1d7d8 },
  "bold-fraktur": { upper: 0x1d56c, lower: 0x1d586 },
  "sans-serif": { upper: 0x1d5a0, lower: 0x1d5ba, digit: 0x1d7e2 },
  "bold-sans-serif": { upper: 0x1d5d4, lower: 0x1d5ee, digit: 0x1d7ec },
  "sans-serif-italic": { upper: 0x1d608, lower: 0x1d622 },
  "sans-serif-bold-italic": { upper: 0x1d63c, lower: 0x1d656 },
  monospace: { upper: 0x1d670, lower: 0x1d68a, digit: 0x1d7f6 },
};
// Letters Unicode had already placed elsewhere before the math block.
const HOLES: Record<string, Record<string, string>> = {
  italic: { h: "ℎ" },
  script: { B: "ℬ", E: "ℰ", F: "ℱ", H: "ℋ", I: "ℐ", L: "ℒ", M: "ℳ", R: "ℛ", e: "ℯ", g: "ℊ", o: "ℴ" },
  fraktur: { C: "ℭ", H: "ℌ", I: "ℑ", R: "ℜ", Z: "ℨ" },
  "double-struck": { C: "ℂ", H: "ℍ", N: "ℕ", P: "ℙ", Q: "ℚ", R: "ℝ", Z: "ℤ" },
};

function styled(ch: string, variant: string): string {
  const hole = HOLES[variant]?.[ch];
  if (hole) return hole;
  const s = VARIANTS[variant];
  const c = ch.codePointAt(0) ?? 0;
  const at = (start: number | undefined, from: number) => (start === undefined ? ch : String.fromCodePoint(start + c - from));
  if (c >= 0x41 && c <= 0x5a) return at(s.upper, 0x41);
  if (c >= 0x61 && c <= 0x7a) return at(s.lower, 0x61);
  if (c >= 0x30 && c <= 0x39) return at(s.digit, 0x30);
  if (c >= 0x391 && c <= 0x3a9 && c !== 0x3a2) return at(s.greekUpper, 0x391);
  if (c >= 0x3b1 && c <= 0x3c9) return at(s.greekLower, 0x3b1);
  return ch;
}

/** KaTeX's MathML made ready for the webview: styled letters spelled out,
 *  and the TeX source it carries dropped (the sanitiser would otherwise leave
 *  it in the formula as text). */
export function webMathml(html: string): string {
  return html
    .replace(/<\/?semantics>/g, "")
    .replace(/<annotation[^>]*>[\s\S]*?<\/annotation>/g, "")
    // TeX sets a thin space after \ln, \sin and the like unless a bracket
    // follows; Chromium leaves none.
    .replace(/<mo>\u2061<\/mo>(?!<mo[^>]*>[([{|])/g, '<mo rspace="0.1667em">\u2061</mo>')
    .replace(/<(mi|mn|mo|mtext)([^>]*?) mathvariant="([a-z-]+)"([^>]*)>([^<]*)<\/\1>/g, (all, tag, a, variant, b, text) => {
      if (!VARIANTS[variant]) return all;
      const spelled = text
        .split(/(&[#a-z0-9]+;)/i)
        .map((part: string) => (part.startsWith("&") ? part : [...part].map((ch) => styled(ch, variant)).join("")))
        .join("");
      // A single styled letter would still be slanted as a variable.
      const upright = tag === "mi" && [...spelled].length === 1 ? ' mathvariant="normal"' : "";
      return `<${tag}${a}${b}${upright}>${spelled}</${tag}>`;
    });
}

/** The markdown rule for a formula in a line. Asked only whether one is here
 *  (`silent`, as inside a link's brackets), it moves past it all the same:
 *  markdown-it throws at a rule that says yes and stays where it was. */
export function mathRule(state: StateInline, silent: boolean): boolean {
  const span = mathAt(state.src, state.pos);
  if (!span) return false;
  if (!silent) {
    const tok = state.push("parzi_math", "span", 0);
    tok.content = span.tex;
    tok.meta = { display: span.display };
  }
  state.pos = span.next;
  return true;
}
