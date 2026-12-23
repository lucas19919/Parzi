import { test } from "node:test";
import assert from "node:assert/strict";
import katex from "katex";
import MarkdownIt from "markdown-it";
import { readSafely } from "../src/lib/mdSafe.ts";
import { mathAt, mathRule, mathmlDraws, readableTex, webMathml } from "../src/lib/mdMath.ts";

test("inline fractions, sums and integrals render full size; a \\tfrac stays small", () => {
  assert.equal(readableTex("\\frac{De}{Dt}", false), "\\displaystyle \\frac{De}{Dt}");
  assert.equal(readableTex("\\oint q_j n_j \\, dA", false), "\\displaystyle \\oint q_j n_j \\, dA");
  assert.equal(readableTex("\\tfrac12 v^2", false), "\\tfrac12 v^2");
  assert.equal(readableTex("v_i v_i", false), "v_i v_i");
  assert.equal(readableTex("\\frac{a}{b}", true), "\\frac{a}{b}", "display math is full size already");
  assert.equal(readableTex("\\textstyle \\frac{a}{b}", false), "\\textstyle \\frac{a}{b}", "an author's choice wins");
});

function spans(line: string): string[] {
  const out: string[] = [];
  for (let i = 0; i < line.length; i++) {
    const m = mathAt(line, i);
    if (m) {
      out.push(m.tex);
      i = m.next - 1;
    }
  }
  return out;
}

test("money is text, even two amounts in a sentence", () => {
  assert.deepEqual(spans("Visa's net revenue rose 11% to $40.0 billion, or $24.0 billion before tax."), []);
  assert.deepEqual(spans("The litigation provision was $2.6 billion against $0.5 billion a year earlier."), []);
  assert.deepEqual(spans("It costs $5, $10 or $20."), []);
  assert.deepEqual(spans("Prices run $5-$10."), []);
});

test("math is math", () => {
  assert.deepEqual(spans("The area is $\\pi r^2$ here."), ["\\pi r^2"]);
  assert.deepEqual(spans("Both $a+b$ and $c$."), ["a+b", "c"]);
  assert.deepEqual(spans("Display $$E = mc^2$$ inline."), ["E = mc^2"]);
  assert.deepEqual(spans("Grows like $n^2$, about $10^6$ steps."), ["n^2", "10^6"]);
});

test("escaped and spaced dollars are not math", () => {
  assert.deepEqual(spans("A \\$5 fee and a \\$10 fee."), []);
  assert.deepEqual(spans("From $ x $ to y."), []);
});

test("backslash-paren and backslash-bracket LaTeX delimiters are recognized", () => {
  assert.deepEqual(spans("Given \\(x^2 + y^2 = r^2\\) and \\(\\alpha + \\beta\\)."), ["x^2 + y^2 = r^2", "\\alpha + \\beta"]);
  const disp = mathAt("\\[\\int_0^1 x^2 \\, dx = \\frac{1}{3}\\]", 0);
  assert.ok(disp);
  assert.equal(disp.display, true);
  assert.equal(disp.tex, "\\int_0^1 x^2 \\, dx = \\frac{1}{3}");
  const multi = mathAt("\\[\nE = mc^2\n\\]", 0);
  assert.ok(multi);
  assert.equal(multi.display, true);
  assert.equal(multi.tex.trim(), "E = mc^2");
  // Escaped backslash before ( does not open math
  assert.deepEqual(spans("Literal \\\\(not math\\\\)"), []);
});

const web = (tex: string) => webMathml(katex.renderToString(tex, { output: "mathml", throwOnError: false }));

test("math the webview draws carries no TeX source and spells out styled letters", () => {
  const r = web("\\mathbb{R}^n \\to \\mathbf{v} + \\mathcal{L} + \\boldsymbol{\\alpha} + \\mathbf{12}");
  assert.ok(!r.includes("annotation") && !r.includes("semantics") && !r.includes("\\mathbb"), r);
  assert.ok(r.includes("ℝ") && r.includes("𝐯") && r.includes("ℒ") && r.includes("𝜶") && r.includes("𝟏𝟐"), r);
  assert.ok(!/mathvariant="(?!normal)/.test(r), "only upright is left for the webview");
  assert.ok(web("\\text{a < b}").includes("&lt;"), "escapes stay escapes");
  assert.ok(web("R\\ln\\frac{p_2}{p_1}").includes('rspace="0.1667em"'), "a thin space after ln");
  assert.ok(!web("\\sin(x)").includes("rspace"), "none before a bracket");
  assert.equal(web("\\mathbf{x}").match(/<\w+/g)?.length, 4, "a handful of elements, not dozens");
});

test("boxes, strike-outs and aligned columns keep KaTeX's drawing", () => {
  assert.ok(mathmlDraws("\\frac{\\partial T}{\\partial v}"));
  assert.ok(mathmlDraws("\\begin{pmatrix}a&b\\end{pmatrix}"));
  for (const t of ["\\boxed{x}", "\\cancel{x}", "\\begin{aligned}a&=b\\end{aligned}", "\\begin{cases}1\\end{cases}", "x \\tag{1}"])
    assert.ok(!mathmlDraws(t), t);
});

const mathMd = () => {
  const md = new MarkdownIt();
  md.inline.ruler.before("escape", "parzi-math-inline", mathRule);
  md.renderer.rules.parzi_math = (t, i) => `<m>${t[i].content}</m>`;
  return md;
};

test("a formula inside brackets, links and images draws instead of throwing", () => {
  const md = mathMd();
  assert.equal(md.render("[the value $x$ here](https://a.b)"), '<p><a href="https://a.b">the value <m>x</m> here</a></p>\n');
  assert.equal(md.render("[a $x$ b] end"), "<p>[a <m>x</m> b] end</p>\n");
  for (const s of ["![pic $x$](a.png)", "[$x$]", "[[$x$](a) $y$](b)", "[open $x$", "*a [$$x$$] b*", "[\\(x\\)](a)"]) assert.doesNotThrow(() => md.render(s), s);
});

test("a text some rule fails on shows as it was written", () => {
  const md = mathMd();
  const failed: unknown[] = [];
  md.inline.ruler.before("escape", "bad", (s) => s.src.startsWith("!bad", s.pos) && (() => { throw new Error("rule"); })());
  md.renderer.rules.code_inline = () => { throw new Error("draw"); };
  readSafely(md, (e) => failed.push(e));
  assert.equal(md.render("fine *text*"), "<p>fine <em>text</em></p>\n");
  assert.equal(md.render("!bad <b>*text*"), "<p>!bad &lt;b&gt;*text*</p>\n");
  assert.equal(md.render("one `two`"), "<p>one `two`</p>\n");
  assert.equal(failed.length, 2);
});
