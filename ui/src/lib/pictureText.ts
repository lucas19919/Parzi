// Pictures an agent writes into its reply as ![caption](path), on this
// computer. They stand in the text where it put them. reply_pictures.rs reads
// the same words to keep a copy of each with the session.
const CAPTION = String.raw`((?:[^\[\]\n]|\[[^\[\]\n]*\])*)`;
// Folders with spaces and brackets are common on Windows, so the path goes on
// to a closing bracket that follows a picture's ending.
const PATH = String.raw`((?!(?:[a-z][a-z0-9+.-]+:)(?<!file:))(?:(?!\]\()[^\n])+?\.(?:png|jpe?g|webp|gif|svg|bmp))`;
const PICTURE = String.raw`!\[${CAPTION}\]\([ \t]*<?${PATH}>?(?:[ \t]+"[^"\n]*")?[ \t]*\)`;
const HERE = new RegExp(PICTURE, "iy");
const ALL = new RegExp(PICTURE, "gi");

export interface Picture {
  caption: string;
  path: string;
  length: number;
}

/** The picture written at `at` in `src`, if one is. */
export function pictureAt(src: string, at: number): Picture | null {
  HERE.lastIndex = at;
  const m = HERE.exec(src);
  return m ? { caption: m[1].trim(), path: m[2].trim(), length: m[0].length } : null;
}

/** One spelling for a path, whichever slashes, case or escapes it is written with. */
export function samePath(path: string): string {
  const plain = path.trim().replace(/^file:\/\/\/?(?=[a-z]:)/i, "").replace(/^file:\/\//i, "");
  let out = plain;
  try {
    out = decodeURIComponent(plain);
  } catch {}
  return out.replace(/\\+/g, "/").replace(/\/{2,}/g, "/").toLowerCase();
}

/** The pictures a text shows, each in one spelling. */
export function picturesWritten(text: string): string[] {
  if (!text.includes("![")) return [];
  const said = text.replace(/^[ \t]*(```|~~~)[\s\S]*?(?:^[ \t]*\1|$(?![\s\S]))/gm, "");
  return [...said.matchAll(ALL)].map((m) => samePath(m[2]));
}

/** A reply still being written, without a picture that is only half there:
 *  its brackets and path would show as text for a moment. */
export function withoutHalfPicture(text: string): string {
  const at = text.lastIndexOf("![");
  if (at < 0 || text.length - at > 600 || text.indexOf("\n", at) >= 0 || pictureAt(text, at)) return text;
  return /^!\[[^\n]*?\]\([^\n]*\)/.test(text.slice(at)) && /\]\((?:https?|data):/i.test(text.slice(at)) ? text : text.slice(0, at);
}
