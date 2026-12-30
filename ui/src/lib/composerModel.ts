import type { TabComposerState } from "./tabs.ts";

/** Takes the session's model only when the session changed it, so a model picked but not sent
 *  stays. Returns whether the composer changed. */
export function takeSessionModel(c: TabComposerState, sessionModel: string | undefined): boolean {
  if (!sessionModel || c.seenModel === sessionModel) return false;
  c.seenModel = sessionModel;
  if (c.model === sessionModel) return false;
  c.model = sessionModel;
  return true;
}
