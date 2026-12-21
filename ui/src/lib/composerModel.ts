import type { TabComposerState } from "./tabs.ts";

/** The composer takes the session's model when the session moved to another
 *  one (a run on a new agent, another window), not every time the session is
 *  shown: a model picked for the next message, not sent yet, used to snap
 *  back on any switch of tab. Returns whether the composer changed. */
export function takeSessionModel(c: TabComposerState, sessionModel: string | undefined): boolean {
  if (!sessionModel || c.seenModel === sessionModel) return false;
  c.seenModel = sessionModel;
  if (c.model === sessionModel) return false;
  c.model = sessionModel;
  return true;
}
