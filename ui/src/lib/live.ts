import type { AgentRequest, ApprovalCall, Question, SessionMeta } from "./api";
import { waitingFor, type TerminalInfo } from "./terminalRules.ts";

export interface Approval {
  key: string;
  session: string;
  call: ApprovalCall;
}

/** What a session waits on the person for, as its thread shows it. */
export interface Asks {
  approval: Approval | null;
  question: Question | null;
  proposal: NonNullable<SessionMeta["proposal"]> | null;
  request: AgentRequest | null;
  /** A terminal its agent opened, waiting for an answer. */
  terminal: TerminalInfo | null;
}

/** A plan the agent proposed waits on the session itself (meta.proposal) and
 *  shows where a question would; a question from a tool call comes first. */
export function asksOf(
  id: string | null | undefined,
  all: { approvals: Approval[]; questions: Question[]; requests: AgentRequest[]; terminals: TerminalInfo[]; meta: SessionMeta | null | undefined },
): Asks {
  if (!id) return { approval: null, question: null, proposal: null, request: null, terminal: null };
  const mine = <T extends { session: string | null }>(list: T[]) => list.find((x) => x.session === id) ?? null;
  const question = mine(all.questions);
  const proposal = all.meta?.id === id && all.meta.proposal?.items?.length ? all.meta.proposal : null;
  return {
    approval: mine(all.approvals),
    question,
    proposal: question ? null : proposal,
    request: mine(all.requests),
    terminal: mine(waitingFor(all.terminals)),
  };
}

export const waits = (a: Asks): boolean => !!(a.approval ?? a.question ?? a.proposal ?? a.request ?? a.terminal);
