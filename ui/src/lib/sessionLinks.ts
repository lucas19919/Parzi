import { getContext, setContext } from "svelte";

/** How a step in the thread reaches the Parzi session it started or talks
 *  to: open it, or name it when the step only knows its id. */
export interface SessionLinks {
  open(id: string): void;
  title(id: string): string;
}

const KEY = Symbol("session-links");

export const provideSessionLinks = (links: SessionLinks): void => {
  setContext(KEY, links);
};

export const sessionLinks = (): SessionLinks | undefined => getContext<SessionLinks | undefined>(KEY);

/** The session a step names: from its arguments, or the id `session.spawn`
 *  answered with. */
export function sessionOf(step: { session?: string; output?: string }): string {
  if (step.session) return step.session;
  return /"session_id"\s*:\s*"([^"]+)"/.exec(step.output ?? "")?.[1] ?? "";
}
