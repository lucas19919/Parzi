import type { ChatEvent } from "./api";
import { readLetter } from "./letters.ts";
import { describeTool, messageSent, onlyShows, questionAsked, type ToolKind, type ToolWords } from "./toolWords.ts";

/** One step inside a group. */
export interface ToolItem extends ToolWords {
  id: string;
  running: boolean;
  ok?: boolean;
  ms?: number;
  output?: string;
}

/** What the thread shows, in the order it happened. Saved events and live ones go through the
 *  same `buildTurns`, so the end of a turn changes nothing on screen. */
export type Block =
  | { key: string; kind: "user"; text: string; at?: number }
  | { key: string; kind: "text"; text: string; at?: number }
  | { key: string; kind: "thinking"; text: string }
  | { key: string; kind: "group"; tool: ToolKind; items: ToolItem[] }
  /** A stretch of work between two pieces of text. With more than one group
   *  in it, one line ("Read 7 files, ran 9 commands") over its groups. */
  | { key: string; kind: "run"; blocks: RunPart[] }
  /** An agent's echo of a tool call, said as text. */
  | { key: string; kind: "echo"; text: string }
  /** A message to or from another session, or word of what this one waited for. */
  | Letter
  | { key: string; kind: "asked"; question: string; options: string[]; answer: string; at?: number }
  | { key: string; kind: "stop"; at?: number }
  | { key: string; kind: "error"; class: string; message: string; at?: number }
  | { key: string; kind: "widget"; fence: string; payload: unknown }
  | { key: string; kind: "artifact"; id: string; title: string; artifact_kind: string; version: number; payload: unknown; at?: number }
  | {
      key: string;
      kind: "delegate";
      /** Spawned Parzi subsession id (from session_spawn tool_result), if any. */
      sessionId?: string;
      /** Tool call id (for native subagent fallback / opening as agent tab). */
      callId: string;
      title: string;
      role?: string;
      model?: string;
      prompt: string;
      answer: string;
      running: boolean;
      ok?: boolean;
      ms?: number;
      at?: number;
    };

export interface Letter {
  key: string;
  kind: "letter";
  sent: boolean;
  /** The other session, or "wait" and "tm-1" for what was left running. */
  who: string;
  text: string;
  at?: number;
}

/** What a run holds: its groups, thinking and echoes, in order. */
export type RunPart = Extract<Block, { kind: "group" | "thinking" | "echo" }>;

const inRun = (b: Block): b is RunPart => b.kind === "group" || b.kind === "thinking" || b.kind === "echo";

/** Gathers each stretch of work (thinking, steps, echoes) between two pieces of text into one
 *  run, keyed by its first part. */
export function foldRuns(blocks: Block[]): Block[] {
  const out: Block[] = [];
  for (let i = 0; i < blocks.length; ) {
    if (!inRun(blocks[i])) {
      out.push(blocks[i++]);
      continue;
    }
    const parts: RunPart[] = [];
    while (i < blocks.length && inRun(blocks[i])) parts.push(blocks[i++] as RunPart);
    out.push({ key: parts[0].key, kind: "run", blocks: parts });
  }
  return out;
}

/** A run with more than one group folds under one line; one with a single
 *  group or only thinking shows its parts as they are. */
export const runFolds = (parts: RunPart[]): boolean => parts.filter((p) => p.kind === "group").length > 1;

export interface Turn {
  key: string;
  /** The person's message that opened it; the first turn may have none. */
  user: Extract<Block, { kind: "user" }> | null;
  blocks: Block[];
  /** What woke the session, when that was no message of the person. */
  news: Letter[];
  /** Seconds from the message to the last thing saved, or 0. */
  secs: number;
  steps: number;
  stopped: boolean;
}

/** Fences that are kept but not shown (old plan, task and tidy cards). */
const UNSHOWN = new Set(["parzi-todo", "parzi-task", "parzi-tidy"]);

function isStop(text: string): boolean {
  return /^stopped$/i.test(text.trim());
}

/** An agent that writes its tool call out as text ("read_file({...})"). */
function echoLine(text: string): string {
  const t = text.trim();
  if (/^[\w.]+\(\s*['"`{]/.test(t) || (t.length < 500 && /"(session_id|response)"\s*:/.test(t))) {
    const line = t.split("\n")[0].trim();
    return line.length > 140 ? `${line.slice(0, 140)}…` : line;
  }
  return "";
}

/** Splits events into turns: each of the person's messages opens one. `base` is the index of
 *  `events[0]` in the whole thread, so keys stay the same when a thread is built in pieces. */
export function buildTurns(events: ChatEvent[], base = 0): Turn[] {
  const turns: Turn[] = [];
  let turn: Turn | null = null;
  const items = new Map<string, ToolItem>();
  const results = new Map<string, Extract<ChatEvent, { kind: "tool_result" }>>();
  for (const e of events) if (e.kind === "tool_result") results.set(e.id, e);
  let first = 0;
  let last = 0;
  /** The turn has had its last word: news after it opens the next one. */
  let over = false;

  const close = () => {
    if (!turn) return;
    turn.secs = first && last > first ? last - first : 0;
    turn.blocks = foldRuns(turn.blocks);
    turns.push(turn);
  };
  const open = (key: string, user: Turn["user"]) => {
    close();
    over = false;
    turn = { key, user, news: [], blocks: [], secs: 0, steps: 0, stopped: false };
    first = user?.at ?? 0;
    last = first;
  };
  /** Blocks since the last words or card: where thinking and steps gather. */
  const run = (t: Turn): Block[] => {
    let i = t.blocks.length;
    while (i > 0 && (t.blocks[i - 1].kind === "group" || t.blocks[i - 1].kind === "thinking")) i--;
    return t.blocks.slice(i);
  };

  events.forEach((e, n) => {
    const key = `e${base + n}`;
    const at = "at" in e ? e.at : undefined;
    if (e.kind === "user") {
      open(key, { key, kind: "user", text: e.text, at });
      return;
    }
    const letter = e.kind === "system" ? readLetter(e.text) : null;
    if (!turn || (letter && over)) open(letter ? key : `t${key}`, null);
    const t = turn as unknown as Turn;
    if (at) {
      if (!first) first = at;
      last = Math.max(last, at);
    }
    if (letter) {
      const l: Letter = { key, kind: "letter", sent: false, who: letter.from, text: letter.body, at };
      if (!t.user && !t.blocks.length) t.news.push(l);
      else t.blocks.push(l);
      return;
    }
    if (e.kind === "assistant") over = e.done === true;
    else if (e.kind === "error" || (e.kind === "system" && isStop(e.text))) over = true;
    else if (e.kind === "tool_call" || e.kind === "reasoning") over = false;
    const tail = t.blocks[t.blocks.length - 1];
    switch (e.kind) {
      case "assistant": {
        const echo = echoLine(e.text);
        if (echo) t.blocks.push({ key, kind: "echo", text: echo });
        // Saved messages are whole (cut only at a tool call, compaction or the
        // turn's end), so two in a row are two paragraphs, not one run-on line.
        else if (tail?.kind === "text") tail.text += /\n\s*$/.test(tail.text) || /^\s*\n/.test(e.text) ? e.text : `\n\n${e.text}`;
        else if (e.text.trim()) t.blocks.push({ key, kind: "text", text: e.text, at });
        return;
      }
      case "reasoning": {
        if (!e.text.trim()) return;
        const thought = run(t).find((b) => b.kind === "thinking");
        if (thought && thought.kind === "thinking") {
          if (!thought.text.includes(e.text)) thought.text = `${thought.text}\n\n${e.text}`;
        } else t.blocks.push({ key, kind: "thinking", text: e.text });
        return;
      }
      case "tool_call": {
        if (items.has(e.id)) return;
        const r = results.get(e.id);
        // One that failed shows as a step, or nothing would say so.
        if (r?.ok !== false && onlyShows(e.name, e.args)) return;
        const said = r?.ok !== false && messageSent(e.name, e.args);
        if (said) {
          t.blocks.push({ key, kind: "letter", sent: true, who: said.to, text: said.body, at });
          return;
        }
        const asked = r?.ok ? questionAsked(e.name, e.args, r.output) : null;
        if (r && asked) {
          t.blocks.push({ key, kind: "asked", ...asked, at: r.at ?? at });
          return;
        }
        const words = describeTool(e.name, e.args);
        const spawn = /session[._]spawn$/i.test(e.name) || (words.kind === "session" && words.done === "Started session");
        if (spawn || (words.kind === "subagent" && !words.done.startsWith("Messaged"))) {
          const rawArgs = e.args && typeof e.args === "object" && !Array.isArray(e.args) ? (e.args as Record<string, unknown>) : {};
          const args = rawArgs.arguments && typeof rawArgs.arguments === "object" && !Array.isArray(rawArgs.arguments)
            ? { ...rawArgs, ...(rawArgs.arguments as Record<string, unknown>) }
            : rawArgs;
          let parsed: Record<string, unknown> | null = null;
          if (r) {
            try {
              const body: unknown = JSON.parse(r.output);
              if (body && typeof body === "object" && !Array.isArray(body)) parsed = body as Record<string, unknown>;
            } catch {
              // Plain-text subagent reports and launch lines are not JSON.
            }
          }
          const str = (...vals: unknown[]) => vals.find((v): v is string => typeof v === "string" && v.trim().length > 0)?.trim() ?? "";
          const sid = str(parsed?.session_id, args.session_id, args.sessionId) || /"session_id"\s*:\s*"([^"]+)"/.exec(r?.output ?? "")?.[1] || "";
          const away = spawn ? parsed?.status === "running" : !!r?.ok && LAUNCHED.test(r.output);
          const role = str(args.subagent_type, args.TypeName, args.type_name, args.role, args.Role);
          const rawModel = str(args.model, args.Model, parsed?.model);
          const model = rawModel && !/^inherit$/i.test(rawModel) ? rawModel : "";
          t.steps++;
          t.blocks.push({
            key,
            kind: "delegate",
            ...(sid ? { sessionId: sid } : {}),
            callId: e.id,
            title: spawn ? str(args.title, args.Title, parsed?.title) || words.target || "Helper session" : words.target || "Subagent",
            ...(role && role !== "general-purpose" ? { role } : {}),
            ...(model ? { model } : {}),
            prompt: str(args.prompt, args.Prompt, args.task, args.Task, args.brief, args.Brief, args.message),
            answer: spawn ? str(parsed?.answer, parsed?.summary) : r && !away ? subagentAnswer(r.output) : "",
            running: !r || away,
            ok: r?.ok,
            ...(r && !away && !awayRunning(parsed, spawn) ? { ms: r.ms } : {}),
            at: r?.at ?? at,
          });
          items.set(e.id, { id: e.id, ...words, running: false });
          return;
        }
        const item: ToolItem = { id: e.id, ...words, running: !r, ok: r?.ok, ms: r?.ms, output: r?.output };
        items.set(e.id, item);
        t.steps++;
        const group = [...run(t)].reverse().find((b) => b.kind === "group");
        if (group && group.kind === "group" && group.tool === words.kind) group.items.push(item);
        else t.blocks.push({ key, kind: "group", tool: words.kind, items: [item] });
        return;
      }
      case "tool_result":
      case "checkpoint":
        return;
      case "system":
        if (isStop(e.text)) {
          t.stopped = true;
          t.blocks.push({ key, kind: "stop", at });
        }
        return;
      case "error":
        t.blocks.push({ key, kind: "error", class: e.class, message: e.message, at });
        return;
      case "widget":
        if (!UNSHOWN.has(e.fence)) t.blocks.push({ key, kind: "widget", fence: e.fence, payload: e.payload });
        return;
      case "artifact":
        t.blocks.push({ key, kind: "artifact", id: e.id, title: e.title, artifact_kind: e.artifact_kind, version: e.version, payload: e.payload, at });
        return;
    }
  });
  close();
  return turns;
}

/** Index of the event that opens the last turn (its message), or 0. */
export function lastTurnStart(events: ChatEvent[]): number {
  for (let i = events.length - 1; i >= 0; i--) if (events[i].kind === "user") return i;
  return 0;
}

/** The turn's words for its footer: "Worked 2m · 12 steps", "Stopped after 4s". */
export function workedLine(t: Turn): string {
  const took = t.secs >= 1 ? spent(t.secs) : "";
  if (t.stopped) return took ? `Stopped after ${took}` : "Stopped";
  if (!t.steps) return "";
  const head = took ? `Worked ${took}` : "Worked";
  return `${head} · ${t.steps} step${t.steps === 1 ? "" : "s"}`;
}

/** "42s", "2m", "1h 5m"; `fine` keeps the seconds past a minute. */
function spent(secs: number, fine = false): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return fine ? `${m}m ${s % 60}s` : `${m}m`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}

/** A finished turn's work under one line ("Worked 14m · 63 steps") above its reply: every step,
 *  thought and in-between word before the reply. */
export function foldTurn(t: Turn): { work: Block[]; rest: Block[] } | null {
  if (!t.steps) return null;
  let end = t.blocks.length;
  for (let i = t.blocks.length - 1; i >= 0; i--) {
    const k = t.blocks[i].kind;
    if (k === "run" || k === "group") break;
    if (k === "text") end = i;
  }
  const work: Block[] = [];
  const rest: Block[] = [];
  t.blocks.forEach((b, i) => {
    if (b.kind === "stop") return;
    if (i < end && (b.kind === "text" || b.kind === "run" || b.kind === "group" || b.kind === "thinking" || b.kind === "echo")) work.push(b);
    else rest.push(b);
  });
  return work.length ? { work, rest } : null;
}

/** The newest thing a thought says, as one line: the first sentence of its
 *  last paragraph ("The portrait crop was too narrow for wide websites."). */
export function headline(text: string, max = 110): string {
  const paras = text.split(/\n\s*\n/).map((p) => p.trim()).filter(Boolean);
  const last = paras[paras.length - 1] ?? "";
  const plain = last.replace(/[*_`#>]+/g, "").replace(/\s+/g, " ").trim();
  const first = /^(.+?[.!?])(?:\s|$)/.exec(plain)?.[1] ?? plain;
  return first.length > max ? `${first.slice(0, max - 1).trimEnd()}…` : first;
}

/** The last text block of a turn: the reply its footer copies. */
export function replyOf(t: Turn): Extract<Block, { kind: "text" }> | null {
  for (let i = t.blocks.length - 1; i >= 0; i--) {
    const b = t.blocks[i];
    if (b.kind === "text") return b;
  }
  return null;
}

/** A subagent the agent started in this session, as the side pane lists it. */
export interface SubagentRow {
  id: string;
  /** What it was asked to do ("Video showcase planner"), or how many. */
  title: string;
  running: boolean;
  ok: boolean;
  /** What the agent told it to do, in full. */
  prompt: string;
  /** What it answered, once it did. */
  answer: string;
  ms: number;
  /** The kind of agent, when it is a particular one ("Explore"). */
  role: string;
  /** When it was started, in seconds; 0 when the session didn't note it. */
  at: number;
}

/** A subagent's answer without what Claude wraps it in for the agent that asked: a line saying
 *  it is a report, each line of it indented, and after it the subagent's id and usage. */
export function subagentAnswer(output: string): string {
  let text = output
    .replace(/\s*<usage>(?:(?!<usage>)[\s\S])*<\/usage>\s*$/, "")
    .replace(/(^|\n)agentId: \S+ \([^\n]*\)\s*$/, "");
  if (text.startsWith("[Subagent hand-back]")) {
    const lines = text.split("\n").slice(1);
    const framed = lines.every((l) => !l.trim() || l.startsWith("  "));
    text = (framed ? lines.map((l) => l.slice(2)) : lines).join("\n");
  }
  return text.trim();
}

/** The first words of a text as one plain line, its markdown left out. */
export function gist(text: string, max = 200): string {
  const lines = text.split("\n").map((l) => l.trim());
  const says = (l: string) => /[\p{L}\p{N}]/u.test(l) && !/^(```|~~~|\|)/.test(l);
  // A heading only names what follows: the line after it says more.
  const line = lines.find((l) => says(l) && !/^#{1,6}\s/.test(l)) ?? lines.find(says) ?? "";
  const plain = line
    .replace(/^(?:#{1,6}|>|[-*+]|\d+[.)])\s+/, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|`)(.+?)\1/g, "$2")
    .trim();
  return plain.length > max ? `${plain.slice(0, max - 1).trimEnd()}…` : plain;
}

/** Claude's reply to starting a subagent in the background: not an answer. */
const LAUNCHED = /^Async agent launched/;
const awayRunning = (parsed: Record<string, unknown> | null, spawn: boolean): boolean => spawn && parsed?.status === "running";

/** Every subagent the agent started, oldest first. One of this turn still without an answer runs
 *  while the session streams; once the turn stopped, it was cut off. */
export function subagentsOf(events: ChatEvent[], streaming: boolean): SubagentRow[] {
  const results = new Map<string, Extract<ChatEvent, { kind: "tool_result" }>>();
  let turn = 0;
  events.forEach((e, i) => {
    if (e.kind === "tool_result") results.set(e.id, e);
    else if (e.kind === "user") turn = i;
  });
  const out: SubagentRow[] = [];
  const seen = new Set<string>();
  for (const [i, e] of events.entries()) {
    if (e.kind !== "tool_call" || seen.has(e.id)) continue;
    const w = describeTool(e.name, e.args);
    if (w.kind !== "subagent" || w.done.startsWith("Messaged")) continue;
    seen.add(e.id);
    const many = /^Asked (\d+) subagents$/.exec(w.done);
    const title = w.target || (many ? `${many[1]} subagents` : "Subagent");
    const r = results.get(e.id);
    const args = (e.args && typeof e.args === "object" ? e.args : {}) as Record<string, unknown>;
    const said = [args.prompt, args.Prompt, args.task, args.Task, args.brief, args.Brief, args.message].find((v) => typeof v === "string") as string | undefined;
    const rawRole = [args.subagent_type, args.TypeName, args.type_name, args.role, args.Role].find((v) => typeof v === "string" && v.trim()) as string | undefined;
    const role = rawRole && rawRole !== "general-purpose" ? rawRole.trim() : "";
    const away = !!r?.ok && LAUNCHED.test(r.output);
    out.push({
      id: e.id,
      title,
      running: streaming && i >= turn && (!r || away),
      ok: r ? r.ok : false,
      prompt: said ?? "",
      answer: r && !away ? subagentAnswer(r.output) : "",
      ms: r && !away ? r.ms : 0,
      role,
      at: e.at ?? 0,
    });
  }
  return out;
}

/** A subagent as a side chat's thread: what it was asked, then its answer. */
export function seedOf(s: SubagentRow): ChatEvent[] {
  const out: ChatEvent[] = [{ kind: "user", text: s.prompt || s.title }];
  if (s.answer) out.push({ kind: "assistant", text: s.answer, done: true });
  return out;
}
