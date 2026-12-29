// What the window does when the desk (the backend, and agents through it)
// asks: open, show or close tabs, load a theme, ring, and answer an agent
// listing, running or looking at Parzi's controls (control.rs app_call).

import { tick } from "svelte";
import { get } from "svelte/store";
import { api, deskAnswer } from "./api";
import { describeActions, runAction } from "./actions";
import { click as clickControl, screen as readScreen, type as typeControl } from "./appScreen";
import type { DeskCmd } from "./desk";
import { clip } from "./noticeRules";
import { ring, tell } from "./notices";
import { freshNotice } from "./notifyPrefs";
import { act, bellWhenDone, dropApproval, dropCachedThread, refreshThreads, threadList } from "./sessionController";
import { activeId, closeTab, patchTab, selectTab, tabs } from "./tabStore";
import { displayTitle, hostOf, placeTab, sessionTab } from "./tabs";
import { applyThemeCss, refreshBackground } from "./theme";
import { notify, toast } from "./toast";

/** What the window lends the desk. */
export interface DeskHost {
  openPage(url: string, id?: string, owner?: string | null, background?: boolean): void;
  openSession(id: string): void;
  openSettings(section?: string): void;
  newSession(): void;
  /** Session `id` is the one in front. */
  inFront(id: string): boolean;
  /** Where the window is, in a line, for an agent looking at it. */
  whereNow(): string;
  /** An agent's ui.show_file. */
  showFile(session: string, path: string, note: boolean): Promise<{ text: string }>;
}

async function headsUp(session: string, text: string, host: DeskHost) {
  const title = get(threadList).find((t) => t.id === session)?.title || "Parzi";
  const told = await tell({ id: `said:${session}`, session, title, about: "ends", lines: [clip(text, 220)], buttons: [] });
  if (told === "sent" || told === "gone") return;
  notify(text, session);
  if (told === "off" || !host.inFront(session)) ring(true);
}

export function runDeskCmd(cmd: DeskCmd, host: DeskHost) {
  if (cmd.op === "open" && cmd.url) {
    host.openPage(cmd.url, cmd.id, cmd.owner ?? null, !cmd.focus);
  }
  else if (cmd.op === "navigate" && cmd.id && cmd.url) patchTab(cmd.id, { url: cmd.url, title: hostOf(cmd.url) });
  else if (cmd.op === "focus" && cmd.id) selectTab(cmd.id);
  else if (cmd.op === "close" && cmd.id) closeTab(cmd.id);
  else if (cmd.op === "show") showFromDesk(cmd, host);
  else if (cmd.op === "call" && cmd.id) void answerCall(cmd.id, cmd.call ?? {}, host);
  else if (cmd.op === "theme") {
    // An agent changed the look: load it, and the wallpaper a pack may bring.
    void api
      .getThemeCss()
      .then(applyThemeCss)
      .then(() => refreshBackground())
      .then(() => document.dispatchEvent(new CustomEvent("parzi:theme")))
      .catch((e) => toast(`Couldn't load the new theme: ${e}`, true));
  }
  else if (cmd.op === "notify" && cmd.text) {
    // An agent's own heads-up: at most one a minute per session, and no
    // tone while the person is looking at that session.
    const sid = cmd.session ?? "";
    if (freshNotice(`notify:${sid}`, "", Date.now(), 60_000)) void headsUp(sid, cmd.text, host);
  } else if (cmd.op === "approval" && cmd.key) {
    dropApproval(cmd.key);
    if (cmd.label) toast(`${cmd.allow ? "Allowed" : "Denied"} from the command line: ${cmd.label}`);
  } else if (cmd.op === "deleted" && cmd.id) {
    const gone = cmd.id;
    dropCachedThread(gone);
    act({ type: "deleted", key: gone });
    for (const t of get(tabs).filter((x) => x.sessionId === gone)) closeTab(t.id);
    void refreshThreads();
  }
}

/** Answers the desk: an agent listing or running Parzi's actions, or
 *  looking at and using its controls (control.rs app_call). */
async function answerCall(id: string, call: Record<string, unknown>, host: DeskHost) {
  const n = (k: string) => Number(call[k]);
  const str = (k: string) => (typeof call[k] === "string" ? (call[k] as string) : "");
  let result: unknown;
  try {
    switch (call.kind) {
      case "actions":
        result = { text: `${host.whereNow()}\n${describeActions(str("query"))}` };
        break;
      case "do":
        result = await runAction(str("action"), (call.args as Record<string, unknown>) ?? {}, call.confirmed === true);
        await tick();
        break;
      case "screen":
        result = { text: readScreen(str("query"), host.whereNow()) };
        break;
      case "click":
        result = clickControl(n("ref"), call.confirmed === true);
        await tick();
        break;
      case "type":
        result = typeControl(n("ref"), str("text"), call.enter === true);
        break;
      case "show_file":
        result = await host.showFile(str("session"), str("path"), call.note === true);
        break;
      default:
        result = { ok: false, error: `unknown call ${String(call.kind)}` };
    }
  } catch (e) {
    result = { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
  await deskAnswer(id, result).catch(() => {});
}

function showFromDesk(cmd: DeskCmd, host: DeskHost) {
  if (cmd.what === "session" && cmd.id) {
    const id = cmd.id;
    if (cmd.quick) bellWhenDone(id);
    if (cmd.focus !== false) host.openSession(id);
    else if (!get(tabs).some((t) => t.sessionId === id)) {
      const t = sessionTab(id, displayTitle(cmd.title, "Session"));
      tabs.set(placeTab(get(tabs), t, get(activeId)));
    }
  } else if (cmd.what === "settings") host.openSettings(cmd.section || "general");
  else if (cmd.what === "home") host.newSession();
}
