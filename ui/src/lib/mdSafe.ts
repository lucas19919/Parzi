import MarkdownIt from "markdown-it";

const plain = new MarkdownIt("zero");

/** Makes `md` read any text without throwing. A rule that fails on some
 *  message would throw while the page draws, and Svelte then never draws
 *  again: the whole window stops answering, on every start, for as long as
 *  that message is on screen. Such a text shows as it was written instead. */
export function readSafely(md: MarkdownIt, failed: (e: unknown) => void): void {
  const parse = md.parse.bind(md);
  const render = md.renderer.render.bind(md.renderer);
  const written = (src: string) => plain.parse(src, {});
  md.parse = (src, env) => {
    try {
      const tokens = parse(src, env);
      if (env && typeof env === "object") env.src = src;
      return tokens;
    } catch (e) {
      failed(e);
      return written(src);
    }
  };
  md.renderer.render = (tokens, options, env) => {
    try {
      return render(tokens, options, env);
    } catch (e) {
      failed(e);
      return plain.renderer.render(written(String(env?.src ?? "")), plain.options, {});
    }
  };
}
