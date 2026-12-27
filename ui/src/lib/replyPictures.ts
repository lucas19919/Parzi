// Loads the pictures in a reply (pictureText.ts) into the text drawn from it.
import { api } from "./api";
import { samePath } from "./pictureText";

interface Shot {
  url: string;
  w: number;
  h: number;
}

/** Loaded pictures, so a reply drawn again (it ended, the thread was
 *  reopened) has them, at their size, in the same frame. */
const shots = new Map<string, Shot>();
const ROOM = 60_000_000;

function remember(key: string, shot: Shot) {
  shots.delete(key);
  shots.set(key, shot);
  let size = 0;
  for (const s of shots.values()) size += s.url.length;
  for (const [k, s] of shots) {
    if (size <= ROOM || k === key) break;
    shots.delete(k);
    size -= s.url.length;
  }
}

function measured(url: string): Promise<Shot> {
  return new Promise((done, fail) => {
    const img = new Image();
    img.onload = () => done({ url, w: img.naturalWidth, h: img.naturalHeight });
    img.onerror = () => fail(new Error("not a picture"));
    img.src = url;
  });
}

/** The tallest a picture stands in the text; its width follows. */
const TALL = 520;

function put(img: HTMLImageElement, shot: Shot) {
  if (shot.w && shot.h) {
    img.style.aspectRatio = `${shot.w} / ${shot.h}`;
    img.style.width = `${Math.round(Math.min(shot.w, (TALL * shot.w) / shot.h))}px`;
  }
  img.src = shot.url;
  img.removeAttribute("title");
}

function missing(img: HTMLImageElement, path: string) {
  const name = samePath(path).split("/").pop() ?? path;
  const note = document.createElement("span");
  note.className = "shot-gone";
  note.title = path;
  note.textContent = `Picture not found: ${name}`;
  img.replaceWith(note);
}

export interface PictureHome {
  session: string;
  folder: string;
  /** The block the text belongs to: it keeps its key when the reply is saved. */
  block: string;
  /** When the reply was saved. Without it the reply is still being written. */
  at?: number;
  /** What was drawn: the pictures are looked for again when it changes. */
  html: unknown;
}

/** Fills in the pictures of the reply text drawn into `node`. */
export function replyPictures(node: HTMLElement, home: PictureHome) {
  const asked = new Set<string>();
  const failed = new Set<string>();
  let gone = false;
  const waiting = (path: string) =>
    Array.from(node.querySelectorAll<HTMLImageElement>("img[data-pic]:not([src])")).filter((i) => i.dataset.pic === path);

  function fill(h: PictureHome) {
    for (const img of node.querySelectorAll<HTMLImageElement>("img[data-pic]:not([src])")) {
      const path = img.dataset.pic ?? "";
      const key = `${h.session}|${h.block}|${path}`;
      if (failed.has(path)) {
        missing(img, path);
        continue;
      }
      // A new reply may show a new picture under an old name.
      if (h.at === undefined && !asked.has(path)) shots.delete(key);
      const known = shots.get(key);
      if (known) {
        put(img, known);
        continue;
      }
      if (asked.has(path)) continue;
      asked.add(path);
      api
        .replyImage(h.session, path, h.folder, h.at ?? null)
        .then(measured)
        .then(
          (shot) => {
            remember(key, shot);
            if (!gone) for (const i of waiting(path)) put(i, shot);
          },
          () => {
            failed.add(path);
            if (!gone) for (const i of waiting(path)) missing(i, path);
          },
        );
    }
  }
  fill(home);
  return {
    update: fill,
    destroy() {
      gone = true;
    },
  };
}
