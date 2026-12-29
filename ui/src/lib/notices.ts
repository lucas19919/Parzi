import { get, writable } from "svelte/store";
import { notices as desk, type NoticeClick } from "./api";
import type { NoticeText } from "./noticeRules";
import { readJSON, writeJSON } from "./storage";
import { chime, toastError } from "./toast";

/** Notifications outside the window, for when the person is in another app
 *  (src-tauri/src/notices.rs). In front, nothing is sent: `tell` says so,
 *  and the window shows it its own way. */

export interface NoticePrefs {
  /** When an agent needs the person. */
  needs: boolean;
  /** When one finishes or fails. */
  ends: boolean;
  sound: boolean;
}

const KEY = "parzi.notices";
const ALL: NoticePrefs = { needs: true, ends: true, sound: true };

export const noticePrefs = writable<NoticePrefs>({ ...ALL, ...readJSON<Partial<NoticePrefs>>(KEY, {}, (v) => !!v && typeof v === "object") });

export function setNoticePref(name: keyof NoticePrefs, on: boolean) {
  noticePrefs.update((p) => ({ ...p, [name]: on }));
  writeJSON(KEY, get(noticePrefs));
}

/** Parzi's own tone, unless the person turned sounds off. */
export function ring(ok: boolean) {
  if (get(noticePrefs).sound) chime(ok);
}

export interface Told extends NoticeText {
  id: string;
  session: string;
  title: string;
  about: "needs" | "ends";
  /** Answers with a button's action, or what was typed ("reply"). */
  answer?: (action: string, text: string) => Promise<void>;
  /** After its session was opened from the notification. */
  opened?: () => void;
}

/** What was sent and still counts. A click on anything else opens its session. */
const up = new Map<string, Told>();

/** "gone": it was answered before it could be shown. */
export async function tell(n: Told): Promise<"front" | "sent" | "off" | "gone"> {
  const prefs = get(noticePrefs);
  if (!prefs[n.about]) return document.hasFocus() ? "front" : "off";
  up.set(n.id, n);
  const told = await desk
    .show({
      id: n.id,
      session: n.session,
      title: n.title,
      lines: n.lines,
      buttons: n.buttons,
      reply: n.reply ?? null,
      stays: n.about === "needs",
      sound: prefs.sound,
    })
    .catch(() => "off" as const);
  if (up.get(n.id) !== n) {
    if (told === "sent" && !up.has(n.id)) void desk.clear(n.id);
    return "gone";
  }
  if (told !== "sent") up.delete(n.id);
  return told;
}

/** Answered, seen or over: takes it off the screen too. */
export function forget(id: string) {
  if (up.delete(id)) void desk.clear(id).catch(() => {});
}

/** Forgets what a session said about its last run: the person is looking at it. */
export function sawSession(session: string) {
  forget(`run:${session}`);
  forget(`said:${session}`);
}

async function clicked(click: NoticeClick, open: (session: string) => void) {
  const n = up.get(click.id);
  up.delete(click.id);
  if (click.action === "open" || !n?.answer) {
    if (click.session) open(click.session);
    n?.opened?.();
    return;
  }
  // Sent without a word: the question comes back.
  if (click.action === "reply" && !click.text.trim()) return void tell(n);
  try {
    await n.answer(click.action, click.text.trim());
  } catch (e) {
    const text = "Your answer came too late or didn't arrive. Open the session to see where it is.";
    const told = await tell({ ...n, answer: undefined, reply: undefined, lines: [text], buttons: [{ action: "open", label: "Open" }] });
    if (told !== "sent") toastError(e);
  }
}

export function watchNotices(open: (session: string) => void, shown: () => string | null): () => void {
  const un = desk.onClick((c) => void clicked(c, open));
  const focus = () => {
    const id = shown();
    if (id) sawSession(id);
  };
  window.addEventListener("focus", focus);
  return () => {
    window.removeEventListener("focus", focus);
    void un.then((f) => f()).catch(() => {});
  };
}

let waiting = 0;
/** How many sessions wait for the person, on Parzi's icon in the taskbar. */
export function showWaiting(count: number) {
  if (count === waiting) return;
  waiting = count;
  void desk.waiting(count, count ? drawBadge(count) : "").catch(() => {});
}

function drawBadge(count: number): string {
  const size = 32;
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const g = c.getContext("2d");
  if (!g) return "";
  const style = getComputedStyle(document.documentElement);
  g.fillStyle = style.getPropertyValue("--warn").trim() || "orange";
  g.beginPath();
  g.arc(size / 2, size / 2, size / 2, 0, Math.PI * 2);
  g.fill();
  g.fillStyle = "black";
  g.font = `700 ${count > 9 ? 18 : 23}px ${getComputedStyle(document.body).fontFamily || "sans-serif"}`;
  g.textAlign = "center";
  g.textBaseline = "alphabetic";
  const text = count > 9 ? "9+" : String(count);
  const m = g.measureText(text);
  g.fillText(text, size / 2, size / 2 + (m.actualBoundingBoxAscent - m.actualBoundingBoxDescent) / 2);
  const px = g.getImageData(0, 0, size, size).data;
  let raw = "";
  for (let i = 0; i < px.length; i++) raw += String.fromCharCode(px[i]);
  return btoa(raw);
}
