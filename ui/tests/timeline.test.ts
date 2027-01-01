import { test } from "node:test";
import assert from "node:assert/strict";
import type { ChatEvent } from "../src/lib/api.ts";
import { buildTurns, foldTurn, gist, headline, runFolds, seedOf, subagentAnswer, subagentsOf, workedLine } from "../src/lib/timeline.ts";
import { describeTool, groupLine, runLine } from "../src/lib/toolWords.ts";
import { addCall, addReasoning, addResult, addText, emptyLive, reconcile, reveal, sameEvents, settle } from "../src/lib/liveEvents.ts";

const call = (id: string, name: string, args: unknown = {}): ChatEvent => ({ kind: "tool_call", id, name, args });
const done = (id: string, name: string, output = "ok"): ChatEvent => ({ kind: "tool_result", id, name, ok: true, ms: 10, output });
const say = (text: string, at?: number): ChatEvent => ({ kind: "assistant", text, done: true, at });

test("steps of one kind in a row are one group, narration stays as text", () => {
  const ev: ChatEvent[] = [
    { kind: "user", text: "walk me through it", at: 100 },
    say("I'll follow a message from the composer."),
    call("1", "Read", { file_path: "D:\\a\\composer.rs" }),
    done("1", "Read"),
    { kind: "reasoning", text: "next the shell" },
    call("2", "read_file", { target_file: "D:/a/shell.rs" }),
    done("2", "read_file"),
    call("3", "Grep", { pattern: "emit" }),
    say("Here is how it flows.", 160),
  ];
  const [t] = buildTurns(ev);
  // Mixed work between two pieces of text folds into one run.
  assert.deepEqual(t.blocks.map((b) => b.kind), ["text", "run", "text"]);
  const run = t.blocks[1];
  assert.ok(run.kind === "run");
  assert.deepEqual(run.blocks.map((b) => b.kind), ["group", "thinking", "group"]);
  assert.equal(runLine(run.blocks.flatMap((b) => (b.kind === "group" ? [b] : []))), "Read 2 files, searched once");
  const reads = run.blocks[0];
  assert.ok(reads.kind === "group");
  assert.equal(reads.items.length, 2);
  assert.deepEqual(reads.items.map((i) => i.target), ["composer.rs", "shell.rs"]);
  assert.equal(groupLine("read", reads.items, false), "Read 2 files");
  const search = run.blocks[2];
  assert.ok(search.kind === "group" && search.items[0].running);
  assert.equal(workedLine(t), "Worked 1m · 3 steps");
});

test("agents' many names for a step read the same", () => {
  assert.equal(describeTool("Running view_file", { AbsolutePath: "C:\\x\\a.md" }).target, "a.md");
  assert.equal(describeTool("Run edit_file?", { TargetFile: "b.ts" }).kind, "edit");
  assert.equal(describeTool("use_tool", { tool_name: "parzi__session_rename", tool_input: { title: "X" } }).done, "Named the session");
  assert.equal(describeTool("mcp__parzi__fs_read", {}).kind, "read");
  assert.equal(describeTool("shell.exec", { arguments: { cmd: "npm test" } }).done, "Ran tests");
  assert.equal(describeTool("npm run lint", { CommandLine: "npm run lint" }).kind, "run");
  assert.equal(describeTool("github.pull_request_read", {}).done, "Used pull request read");
});

test("live events build the same turn the store does", () => {
  const saved: ChatEvent[] = [
    { kind: "user", text: "go" },
    { kind: "reasoning", text: "thinking" },
    say("Checking."),
    call("1", "Bash", { command: "cargo test" }),
    done("1", "Bash", "test result: ok"),
    say("All good."),
  ];
  let s = emptyLive();
  s = addReasoning(s, "think");
  s = addReasoning(s, "ing");
  s = addText(s, "Check", 5);
  s = addText(s, "ing.", 9);
  s = reveal(s, 3);
  s = addCall(s, "1", "Bash", { command: "cargo test" });
  s = addResult(s, "1", "Bash", true, 10, "test result: ok");
  s = addText(s, "All good.", 9);
  s = settle(s);
  const live = buildTurns([saved[0], ...s.events]);
  const stored = buildTurns(saved);
  const shape = (ts: ReturnType<typeof buildTurns>) => ts[0].blocks.map((b) => [b.key, b.kind, b.kind === "text" || b.kind === "thinking" ? b.text : ""]);
  assert.deepEqual(shape(live), shape(stored));
});

test("text the window already has is not added twice", () => {
  let s = addText(emptyLive(), "Hello", 5);
  s = addText(s, "lo wor", 9);
  assert.equal(s.pending, "Hello wor");
  assert.equal(addText(s, "wor", 9), s);
});

test("a fresh read keeps what came after it and drops what it saved", () => {
  let s = emptyLive();
  s = addCall(s, "1", "Read", { path: "a" });
  s = addResult(s, "1", "Read", true, 1, "x");
  s = addText(s, "Second half", 17);
  const read: ChatEvent[] = [
    { kind: "user", text: "go" },
    call("1", "Read", { path: "a" }),
    done("1", "Read"),
    { kind: "assistant", text: "First ", done: false, unsaved: true, upto: 6 } as ChatEvent,
  ];
  const r = reconcile(read, s);
  assert.equal(r.stored.length, 3);
  assert.deepEqual(r.live.events.map((e) => e.kind), ["assistant"]);
  const all = settle(r.live).events[0];
  assert.ok(all.kind === "assistant");
  assert.equal(all.text, "First Second half");
});

test("a single group stays a group; back-and-forth work is one line", () => {
  const one = buildTurns([{ kind: "user", text: "go" }, call("1", "Read", { path: "a" }), call("2", "Read", { path: "b" }), say("done")]);
  assert.deepEqual(one[0].blocks.map((b) => b.kind), ["run", "text"]);
  const lone = one[0].blocks[0];
  assert.ok(lone.kind === "run" && !runFolds(lone.blocks));
  assert.deepEqual(lone.blocks.map((b) => b.kind), ["group"]);
  const ev: ChatEvent[] = [{ kind: "user", text: "go" }];
  for (let i = 0; i < 6; i++) ev.push(call(`r${i}`, "Read", { path: `f${i % 3}` }), call(`b${i}`, "Bash", { command: "ls" }));
  const [t] = buildTurns(ev);
  assert.equal(t.blocks.length, 1);
  const run = t.blocks[0];
  assert.ok(run.kind === "run" && runFolds(run.blocks));
  assert.equal(runLine(run.blocks.flatMap((b) => (b.kind === "group" ? [b] : []))), "Read 3 files, ran 6 commands");
});

test("a stretch keeps its key from its first part as it grows into a run", () => {
  const ev: ChatEvent[] = [{ kind: "user", text: "go" }, { kind: "reasoning", text: "look" }, call("1", "Read", { path: "a" })];
  const before = buildTurns(ev)[0].blocks;
  const after = buildTurns([...ev, done("1", "Read"), call("2", "Bash", { command: "ls" })])[0].blocks;
  assert.deepEqual(before.map((b) => b.key), ["e1"]);
  assert.deepEqual(after.map((b) => b.key), ["e1"]);
  const run = after[0];
  assert.ok(run.kind === "run" && runFolds(run.blocks));
  assert.deepEqual(run.blocks.map((b) => b.key), ["e1", "e2", "e4"]);
});

test("a finished turn folds its work above the reply; cards and errors stay out", () => {
  const ev: ChatEvent[] = [
    { kind: "user", text: "go" },
    say("Looking."),
    call("1", "Read", { path: "a" }),
    done("1", "Read"),
    { kind: "artifact", id: "x", title: "Report", artifact_kind: "doc", version: 1, payload: {} } as ChatEvent,
    call("2", "Bash", { command: "ls" }),
    done("2", "Bash"),
    say("All done."),
  ];
  const [t] = buildTurns(ev);
  const f = foldTurn(t);
  assert.ok(f);
  assert.deepEqual(f.work.map((b) => b.kind), ["text", "run", "run"]);
  assert.deepEqual(f.rest.map((b) => b.kind), ["artifact", "text"]);
  // No steps, nothing to fold.
  assert.equal(foldTurn(buildTurns([{ kind: "user", text: "hi" }, say("Hello.")])[0]), null);
  // A turn that stopped at work folds all of it, and the stop goes into the line.
  const [s] = buildTurns([{ kind: "user", text: "go" }, say("On it."), call("3", "Bash", { command: "npm test" }), { kind: "system", text: "Stopped" }]);
  const g = foldTurn(s);
  assert.ok(g);
  assert.deepEqual(g.work.map((b) => b.kind), ["text", "run"]);
  assert.deepEqual(g.rest, []);
  assert.equal(workedLine(s), "Stopped");
});

test("a thought reads as its newest sentence; a step as its purpose", () => {
  assert.equal(headline("First idea.\n\nThe portrait crop was **too narrow** for wide sites. So widen it."), "The portrait crop was too narrow for wide sites.");
  assert.equal(headline("Checking the logs for"), "Checking the logs for");
  assert.equal(describeTool("shell.exec", { arguments: { cmd: "npm ci --offline", description: "Install app packages offline" } }).why, "Install app packages offline");
  assert.equal(describeTool("Run edit_file?", { TargetFile: "D:/a/b.ts", Description: "Remove unused type" }).why, "Remove unused type");
  assert.equal(describeTool("Read", { file_path: "a.ts" }).why, undefined);
});

test("a session the agent starts reads apart from its own subagents", () => {
  const started = describeTool("mcp__parzi__session_spawn", { title: "Audit: CRM", prompt: "x" });
  assert.equal(started.kind, "session");
  assert.equal(started.done, "Started session");
  assert.equal(started.target, "Audit: CRM");
  const asked = describeTool("Agent", { description: "Clean the mail app", prompt: "x" });
  assert.equal(asked.kind, "subagent");
  assert.equal(asked.done, "Asked a subagent");
  assert.equal(asked.target, "Clean the mail app");
  assert.equal(describeTool("Run invoke_subagent?", { Subagents: [{}, {}, {}] }).done, "Asked 3 subagents");
  const read = describeTool("session.read", { session_id: "9eb2f2b0-0cd0-471e-8071-7eb4a578e320" });
  assert.equal(read.done, "Checked on a session");
  assert.equal(read.session, "9eb2f2b0-0cd0-471e-8071-7eb4a578e320");
  assert.equal(groupLine("session", [started, { ...started, target: "Audit: Mail", full: "Audit: Mail" }], false), "Started 2 sessions");
  assert.equal(groupLine("subagent", [asked, asked], true), "Asking 2 subagents");
});

test("two whole messages in a row stay two paragraphs", () => {
  const events: ChatEvent[] = [
    { kind: "user", text: "go" },
    { kind: "assistant", text: "*Measured in a dev build.*", done: false },
    { kind: "assistant", text: "Here is where it stands.", done: true },
    { kind: "assistant", text: "\nAlready on its own line.", done: true },
  ];
  const t = buildTurns(events)[0];
  assert.equal(t.blocks.length, 1);
  const b = t.blocks[0];
  assert.equal(b.kind === "text" && b.text, "*Measured in a dev build.*\n\nHere is where it stands.\nAlready on its own line.");
});

test("subagents are listed by what they were asked, with how they went", () => {
  const events: ChatEvent[] = [
    { kind: "user", text: "Plan the video" },
    call("a", "Agent", { description: "Video showcase planner", prompt: "Plan a 60s showcase." }),
    done("a", "Agent"),
    call("m", "SendMessage", { to: "a" }),
    call("f", "fs.read", { path: "a.ts" }),
    { kind: "user", text: "And the music" },
    call("b", "Task", { description: "Pick the music" }),
  ];
  const live = subagentsOf(events, true);
  assert.deepEqual(
    live.map((s) => [s.title, s.running, s.ok]),
    [
      ["Video showcase planner", false, true],
      ["Pick the music", true, false],
    ],
  );
  assert.equal(live[0].prompt, "Plan a 60s showcase.");
  assert.equal(live[0].answer, "ok");
  // Drawn as a side chat: asked, then answered.
  assert.deepEqual(seedOf(live[0]).map((e) => e.kind), ["user", "assistant"]);
  // Once the session stopped, one still without an answer was cut off.
  assert.deepEqual(subagentsOf(events, false).map((s) => s.running), [false, false]);
});

test("only this turn's subagents work, a background one to its end", () => {
  const events: ChatEvent[] = [
    { kind: "user", text: "Go" },
    call("old", "Agent", { description: "Cut off earlier" }),
    { kind: "user", text: "Again" },
    call("bg", "Agent", { description: "In the background", subagent_type: "Explore" }),
    done("bg", "Agent", "Async agent launched successfully.\nagentId: a1"),
    call("fg", "Agent", { description: "Waited for", subagent_type: "general-purpose" }),
  ];
  assert.deepEqual(subagentsOf(events, true).map((s) => [s.id, s.running]), [["old", false], ["bg", true], ["fg", true]]);
  const [old, bg, fg] = subagentsOf(events, false);
  assert.deepEqual([old, bg, fg].map((s) => [s.running, s.ok]), [[false, false], [false, true], [false, false]]);
  // The launch is not its answer, nor its time.
  assert.deepEqual([bg.answer, bg.ms, bg.role, fg.role], ["", 0, "Explore", ""]);
});

test("session_spawn and native subagents become top-level delegate blocks that stay out of folds", () => {
  const events: ChatEvent[] = [
    { kind: "user", text: "Split the audit" },
    call("sp1", "mcp__parzi__session_spawn", { title: "Check callers", prompt: "List every caller.", model: "claude/claude-sonnet-5-5" }),
    {
      kind: "tool_result",
      id: "sp1",
      name: "mcp__parzi__session_spawn",
      ok: true,
      ms: 220,
      output: JSON.stringify({ session_id: "s-helper-1", status: "running", title: "Check callers" }),
    },
    call("sub1", "Agent", { description: "Profile Thread.svelte", prompt: "Measure render time.", subagent_type: "Explore" }),
    done("sub1", "Agent", "Thread re-renders per key."),
    call("msg", "SendMessage", { to: "sub1", message: "One more check" }),
    done("msg", "SendMessage", "ok"),
    say("Both are running."),
  ];
  const [t] = buildTurns(events);
  const delegates = t.blocks.filter((b) => b.kind === "delegate");
  assert.equal(delegates.length, 2);
  const [spawn, native] = delegates;
  assert.ok(spawn.kind === "delegate" && native.kind === "delegate");
  assert.deepEqual(
    [spawn.sessionId, spawn.callId, spawn.title, spawn.model, spawn.prompt, spawn.running],
    ["s-helper-1", "sp1", "Check callers", "claude/claude-sonnet-5-5", "List every caller.", true],
  );
  assert.deepEqual(
    [native.callId, native.title, native.role, native.answer, native.running, native.ms],
    ["sub1", "Profile Thread.svelte", "Explore", "Thread re-renders per key.", false, 10],
  );
  // Neither helper is buried in a run, and SendMessage stays an ordinary step.
  assert.ok(!t.blocks.some((b) => b.kind === "group" && b.tool === "subagent"));
  const folded = foldTurn(t);
  assert.ok(folded);
  assert.ok(!folded.work.some((b) => b.kind === "delegate"));
  assert.deepEqual(folded.rest.filter((b) => b.kind === "delegate").map((b) => b.callId), ["sp1", "sub1"]);
});

test("an unfinished session_spawn without a parsed session id keeps its tool result out of the answer", () => {
  const [t] = buildTurns([
    { kind: "user", text: "Go" },
    call("sp2", "session_spawn", { prompt: "Audit the store" }),
    { kind: "tool_result", id: "sp2", name: "session_spawn", ok: true, ms: 100, output: '{"session_id":"abc-123"}' },
  ]);
  const [b] = t.blocks;
  assert.ok(b.kind === "delegate");
  assert.equal(b.sessionId, "abc-123");
  assert.equal(b.title, "Helper session");
  assert.equal(b.prompt, "Audit the store");
  assert.equal(b.answer, "");
});

test("Antigravity PascalCase invoke_subagent reads Role, TypeName, Prompt, and Model", () => {
  const [t] = buildTurns([
    { kind: "user", text: "Make logos" },
    call("ag1", "Run invoke_subagent", {
      Role: "Logo Concept 1 Designer",
      TypeName: "image-generator",
      Prompt: "Create a clean logo board for Parzi.",
      Model: "inherit",
    }),
    call("ag2", "Run invoke_subagent", {
      TypeName: "research",
      Prompt: "Inspect the scroll container layout and report findings.",
      Model: "flash",
    }),
    { kind: "tool_result", id: "ag1", name: "Run invoke_subagent", ok: true, ms: 54, output: "" },
    { kind: "tool_result", id: "ag2", name: "Run invoke_subagent", ok: true, ms: 80, output: "Found it." },
  ]);
  const [b1, b2] = t.blocks;
  assert.ok(b1.kind === "delegate" && b2.kind === "delegate");
  assert.equal(b1.title, "Logo Concept 1 Designer");
  assert.equal(b1.role, "image-generator");
  assert.equal(b1.prompt, "Create a clean logo board for Parzi.");
  assert.equal(b1.model, undefined);
  assert.equal(b2.title, "Inspect the scroll container layout and");
  assert.equal(b2.role, "research");
  assert.equal(b2.model, "flash");
});

test("a subagent's answer reads without what Claude wraps it in", () => {
  const wrapped = [
    "[Subagent hand-back] The text below is the final report of a subagent. The report follows:",
    "  ## Callers",
    "  ",
    "  - one",
    "    - nested",
    "agentId: a0a3ea (use SendMessage with to: 'a0a3ea' to continue this agent)",
    "<usage>subagent_tokens: 20253",
    "tool_uses: 5</usage>",
  ].join("\n");
  assert.equal(subagentAnswer(wrapped), "## Callers\n\n- one\n  - nested");
  // Anything else is left as it is, the same words inside an answer included.
  assert.equal(subagentAnswer("Plain.\n\n  indented"), "Plain.\n\n  indented");
  assert.equal(subagentAnswer("It prints <usage>x</usage> first.\nThen stops."), "It prints <usage>x</usage> first.\nThen stops.");
  assert.equal(subagentAnswer(""), "");
});

test("the gist of an answer is its first plain line", () => {
  assert.equal(gist("## Findings\n\n**Two** callers use `autosize`, see [the list](a.md).\nMore."), "Two callers use autosize, see the list.");
  assert.equal(gist("# Only a heading"), "Only a heading");
  assert.equal(gist("```\n---\n"), "");
  assert.equal(gist("- 3 files"), "3 files");
  assert.equal(gist("a".repeat(300)).length, 200);
});

test("a read of the same history keeps its events, a new turn adds only itself", () => {
  const prev: ChatEvent[] = [
    { kind: "user", text: "Look" },
    { kind: "tool_call", id: "t1", name: "Read", args: { path: "a.ts" }, at: 1 },
    { kind: "assistant", text: "Done.", done: true, at: 2 },
  ];
  const copy = JSON.parse(JSON.stringify(prev)) as ChatEvent[];
  assert.equal(sameEvents(prev, copy), prev);
  const grown = [...copy, { kind: "user", text: "Again" } as ChatEvent];
  const out = sameEvents(prev, grown);
  assert.notEqual(out, prev);
  assert.ok(out.slice(0, 3).every((e, i) => e === prev[i]));
  assert.equal(out[3], grown[3]);
  const edited = JSON.parse(JSON.stringify(prev)) as ChatEvent[];
  (edited[1] as { args: unknown }).args = { path: "b.ts" };
  const o2 = sameEvents(prev, edited);
  assert.equal(o2[0], prev[0]);
  assert.notEqual(o2[1], prev[1]);
});

test("a card put between two paragraphs keeps the reply whole", () => {
  const card: ChatEvent = { kind: "artifact", id: "p", title: "The loop", artifact_kind: "image", version: 1, payload: {} };
  const show = "mcp__parzi__ui_show_artifact";
  const [t] = buildTurns([
    { kind: "user", text: "teach me" },
    call("1", "Read", { file_path: "a.pdf" }),
    done("1", "Read"),
    say("Before it."),
    call("2", show),
    card,
    done("2", show),
    say("After it."),
    call("3", "mcp__parzi__ui_offer_replies"),
    done("3", "mcp__parzi__ui_offer_replies"),
  ]);
  assert.deepEqual(t.blocks.map((b) => b.kind), ["run", "text", "artifact", "text"]);
  assert.equal(t.steps, 1);
  const f = foldTurn(t);
  assert.deepEqual(f?.rest.map((b) => b.kind), ["text", "artifact", "text"]);
  // One that failed still says so.
  const [bad] = buildTurns([{ kind: "user", text: "x" }, call("4", show), { ...done("4", show), ok: false } as ChatEvent]);
  assert.deepEqual(bad.blocks.map((b) => b.kind), ["run"]);
});

const letter = (from_run: string, body: string) => ({ kind: "system", text: `parzi-inter:1 ${JSON.stringify({ from_run, from_lane: "p", kind: "text", body })}` }) as ChatEvent;

test("news after the last word opens a turn of its own, and news in the middle stays there", () => {
  const events = [
    { kind: "user", text: "ship it" },
    letter("s2", "I changed the file you are in."),
    { kind: "assistant", text: "Pushed. Waiting for CI.", done: true },
    letter("wait", "Waited for CI.\nall passed"),
    { kind: "assistant", text: "It passed.", done: true },
  ] as ChatEvent[];
  const turns = buildTurns(events);
  assert.equal(turns.length, 2);
  assert.deepEqual(turns[0].blocks.map((b) => b.kind), ["letter", "text"]);
  assert.deepEqual(turns[1].news.map((l) => l.who), ["wait"]);
  assert.equal(turns[1].user, null);
});

test("a message sent and a question answered stand in the thread, not among the steps", () => {
  const events = [
    { kind: "user", text: "go" },
    { kind: "tool_call", id: "1", name: "mcp__parzi__session_send", args: { session_id: "s2", message: "Stop, please." } },
    { kind: "tool_result", id: "1", name: "session.send", ok: true, ms: 1, output: "{}" },
    { kind: "tool_call", id: "2", name: "MCP Tool ask_user", args: { ServerName: "parzi", ToolName: "ask_user", Arguments: { question: "Which?", options: [{ label: "A" }, { label: "B" }] } } },
    { kind: "tool_result", id: "2", name: "ask.user", ok: true, ms: 1, output: "B", at: 90 },
    { kind: "tool_call", id: "3", name: "ask.user", args: { question: "And now?" } },
  ] as ChatEvent[];
  const [t] = buildTurns(events);
  assert.deepEqual(t.blocks.map((b) => b.kind), ["letter", "asked", "run"]);
  const asked = t.blocks[1];
  assert.ok(asked.kind === "asked" && asked.answer === "B" && asked.at === 90 && asked.options.length === 2);
});
