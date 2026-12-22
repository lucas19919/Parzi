// What the native browser tells the window about its pages, kept on their
// tabs, and the window's asks of a page (go to an address, come back after
// a crash).

import { get } from "svelte/store";
import { api, type PageEvent } from "./api";
import { pagePatch } from "./appRules";
import { recordFavicon, recordVisit, titleVisit } from "./browserData";
import { addPrompt, dropTabPrompts } from "./browserState";
import { activeId, patchTab, tabs } from "./tabStore";
import { hostOf } from "./tabs";
import { toastError } from "./toast";

/** A handler for page events. `setImmersive` follows a page in front going full screen. */
export function pageEventHandler(setImmersive: (on: boolean) => void): (e: PageEvent) => void {
  // Titles heard while a page loads, recorded with its visit once it has.
  const pendingTitles = new Map<string, string>();
  return (e) => {
    const t = get(tabs).find((x) => x.id === e.tab) ?? null;
    if (!t) return;
    if (e.favicon) {
      const at = e.url ?? t.url;
      if (at) recordFavicon(at, e.favicon);
    }
    if (e.loading === true) dropTabPrompts(e.tab);
    if (e.popupBlocked) addPrompt({ id: `popup-${e.tab}-${Date.now()}`, tab: e.tab, kind: "popup", url: e.popupBlocked });
    if (e.title) {
      if (t.loading) pendingTitles.set(e.tab, e.title);
      else if (t.url) titleVisit(t.url, e.title);
    }
    const pending = pendingTitles.get(e.tab);
    const patch = pagePatch(e, t, pending);
    if (e.url && e.loading === false) {
      if (e.ok !== false) recordVisit(e.url, pending ?? "");
      pendingTitles.delete(e.tab);
    }
    patchTab(e.tab, patch);
    if (e.fullscreen !== undefined && e.tab === get(activeId)) void setImmersive(e.fullscreen);
  };
}

export async function recoverPage(id: string) {
  try {
    await api.browserRecover(id);
  } catch (e) {
    toastError(e);
  }
  await new Promise((r) => setTimeout(r, 250));
  patchTab(id, { crashed: undefined, loading: false });
}

export function navigatePage(id: string, url: string) {
  patchTab(id, { url, title: hostOf(url) });
  api.browserNavigate(id, url).catch(toastError);
}
