/** Where a parsed markdown token starts, as markdown-it reports it. */
export interface BlockToken {
  level: number;
  nesting: number;
  map: [number, number] | null;
}

/** A reply still streaming, cut into its top-level markdown blocks (a
 *  paragraph, a list, a table, a code block…) from the tokens of the whole
 *  text, so a list or table stays one block however it grows. */
export function splitBlocks(text: string, tokens: BlockToken[], lines = text.split("\n")): string[] {
  const starts: number[] = [];
  for (const t of tokens) {
    if (t.level === 0 && t.map && t.nesting !== -1 && t.map[0] !== starts[starts.length - 1]) starts.push(t.map[0]);
  }
  if (!starts.length) return text.trim() ? [text] : [];
  starts[0] = 0;
  const blocks = starts.map((from, i) => lines.slice(from, starts[i + 1] ?? lines.length).join("\n")).filter((b) => b.trim());
  // An italic line under a table is that table's note (mdReport styles it
  // so): it stays in the table's block, where the renderer can see both.
  const out: string[] = [];
  for (const b of blocks) {
    const prev = out[out.length - 1];
    if (prev !== undefined && TABLE.test(prev) && NOTE.test(b)) out[out.length - 1] = `${prev}\n${b}`;
    else out.push(b);
  }
  return out;
}

const TABLE = /^\s*\|.*\|\s*\n\s*\|?\s*:?-+/;
const NOTE = /^\s*([*_])(?!\1)[^\n]*[^\s*_]\1\s*$/;
