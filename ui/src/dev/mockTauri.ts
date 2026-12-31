import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";

const params = new URLSearchParams(location.search);
const mockKeys = new Set<string>();
const view = params.get("view") ?? "session";
const mockFolders: Record<string, string[]> = { "memory-ai": ["D:\\Repos\\memory-ai", "D:\\Repos\\memory-ai-web"] };
const turns = Math.max(1, Number(params.get("turns")) || 40);

const now = Date.now();
const iso = (ago: number) => new Date(now - ago).toISOString();
const MIN = 60_000;
const HOUR = 60 * MIN;

const outcome = (over: Record<string, unknown> = {}) => ({
  end: "completed",
  summary: "",
  files: [] as { path: string; via: string }[],
  files_more: 0,
  checks: [] as { cmd: string; ok: boolean }[],
  cost_usd: 0.12,
  ms: 5 * MIN,
  ended: now - 30 * MIN,
  ...over,
});
const files = (...paths: string[]) => paths.map((path) => ({ path, via: "tool" }));

const session = (id: string, title: string, ago: number, over: Record<string, unknown> = {}) => ({
  id,
  title,
  pinned: false,
  project: "parzi",

  model: "claude/claude-opus-5-5",
  status: "idle",
  tokens_in: 12000,
  tokens_out: 4000,
  cost_usd: 0.42,
  context_tokens: 48000,
  context_limit: 200000,
  cwd: "D:\\Repos\\Parzi",
  parent_id: null as string | null,
  created: iso(ago + 2 * HOUR),
  updated: iso(ago),
  last_run: null as ReturnType<typeof outcome> | null,
  plan: null as { items: { title: string; state: string }[]; doc?: string } | null,
  brief: null as string | null,
  branch: "",
  effort: "medium",
  ...over,
});
const sessions = [
  session("s20", "Retry flaky sync", 25 * MIN, {
    status: "draft",
    brief: "Make the sync retry with backoff when the server drops the connection, after the login fix lands. Keep the retry count in Settings.",
    plan: { items: [{ title: "Find the sync call", state: "pending" }, { title: "Add backoff", state: "pending" }, { title: "Test with a dropped connection", state: "pending" }] },
  }),
  session("s3", "Sidebar cleanup", MIN, { status: "active", branch: "plan/sidebar", model: "claude/claude-sonnet-5-5", plan: { items: [{ title: "Map the cards", state: "done" }, { title: "Merge Running", state: "done" }, { title: "Fold Details", state: "active" }, { title: "Check both themes", state: "pending" }] } }),
  session("s9", "Draw the plan panel", 2 * MIN, { status: "active", branch: "plan/panel" }),
  session("s10", "Fix the flaky queue test", 40 * MIN, {
    last_run: outcome({ end: "failed", summary: "The test waits on a timer the queue doesn't own; I couldn't make it fail on demand yet.", ended: now - 40 * MIN }),
  }),
  session("s7", "Name sessions in a few words", 55 * MIN, {
   
    branch: "plan/names",
    last_run: outcome({
      summary:
        "Sessions get a name from the first clause of the prompt, and agents rename their own session in the first turn.\n\n- `name_from_prompt` drops openers like *hey* and *can you*.\n- A quoted item names the session after the item.",
      files: files("crates/parzi-core/src/names.rs", "crates/parzi-runtime/src/launch.rs", "crates/parzi-core/src/tools.rs", "parzi.md", "ui/src/App.svelte", "ui/src/lib/Thread.svelte"),
      files_more: 2,
      checks: [
        { cmd: "cargo test -p parzi-core names", ok: true },
        { cmd: "npm test", ok: true },
      ],
      cost_usd: 0.31,
      ended: now - 55 * MIN,
    }),
  }),
  session("s1", "Fix the composer freeze", 70 * MIN, { last_run: outcome({ summary: "Autosize measures once per key now.", ended: now - 70 * MIN }), plan: params.get("plan") === "none" ? null : { items: [{ title: "Find where typing stalls", state: "done" }, { title: "Cache the markdown head", state: "done" }, { title: "Measure autosize once per key", state: "done" }, { title: "Run the UI tests", state: "active" }], doc: "C:\\Users\\dev\\.parzi\\sessions\\s1\\plan.md" } }),
  session("s2", "Lets test something", 3 * MIN, { status: "active", model: "codex/gpt-5" }),
  session("s1a", "Time autosize on long drafts", 2 * MIN, { parent_id: "s1", model: "codex/gpt-5", status: "active", plan: { items: [{ title: "Measure a 2 KB draft", state: "done" }, { title: "Measure 2,000 pasted lines", state: "active" }, { title: "Report timings", state: "pending" }] } }),
  session("s1b", "Check the other textareas", 5 * MIN, { parent_id: "s1", last_run: outcome({ summary: "Both other textareas measure once per frame already; nothing to change.", ended: now - 4 * MIN }) }),
  session("s6", "Trim the old panel tabs", 4 * MIN, { status: "active", parent_id: "s3", model: "codex/gpt-5" }),
  session("s5", "Badges from gh pr list", 90 * MIN, {
   
    branch: "plan/prs",
    last_run: outcome({ summary: "PR badges read `gh pr list`; the desk caches it for a minute.", checks: [{ cmd: "cargo test --bin parzi-app", ok: true }], ended: now - 90 * MIN }),
  }),
  session("s8", "Strip the Work view", 3 * HOUR, { status: "done", branch: "plan/strip", last_run: outcome({ ended: now - 3 * HOUR }) }),
  session("s11", "Store run outcomes on sessions", 5 * HOUR, { last_run: outcome({ ended: now - 5 * HOUR }) }),
  session("s4", "Draft release notes", 6 * HOUR, { project: "", model: "opencode", status: "done" }),
  session("r:a1", "Update outdated crates in memory-ai", 8 * HOUR, { project: "memory-ai" }),
  session("r:a2", "Bump them and run the tests", 7 * HOUR, { project: "memory-ai", parent_id: "r:a1", status: "active", model: "claude/claude-sonnet-5-5" }),
];
// ?proposal=1: the open session has a plan proposal waiting for an answer.
if (params.get("proposal")) {
  const s = sessions.find((x) => x.id === "s1") as Record<string, unknown> | undefined;
  if (s) {
    s.proposal = {
      summary: "Make the composer calm under load: find the stall, cache the head, then check at 300 turns.",
      items: [
        { title: "Find where typing stalls", detail: "Profile a 300-turn thread while typing." },
        { title: "Cache the markdown head", detail: "Render finished blocks once." },
        { title: "Check the thread at 300 turns" },
      ],
      doc: null,
    };
  }
}

const ANSWER = [
  "**Typing stalls because three things run on every keystroke; caching them takes a key from 38 ms to 4 ms.** [1](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserver) [2](https://svelte.dev/docs/svelte/$derived)",
  "",
  "The composer measures its own height twice per key, and each draft change re-renders the **model picker**. [1](https://developer.mozilla.org/en-US/docs/Web/API/ResizeObserver)",
  "",
  "- The thread re-parses markdown when nothing changed. [2](https://svelte.dev/docs/svelte/$derived)",
  "- The project chip re-reads git state on each render.",
  "",
  "```ts",
  "export function autosize(el: HTMLTextAreaElement) {",
  "  el.style.height = \"auto\";",
  "  el.style.height = `${Math.min(el.scrollHeight, 180)}px`;",
  "}",
  "```",
  "",
  "| Step | Before (ms) | After (ms) | Change (%) | Renders (per key) |",
  "| --- | --- | --- | --- | --- |",
  "| Keystroke | 38 | 4 | (89.5) | 3 |",
  "| Paste 2 KB | 210 | 9 | (95.7) | 3 |",
  "| Undo | 22 | 3 | (86.4) | n.m. |",
  "| Mean | 90.0 | 5.3 | (90.5) | 3 |",
  "| Median | 38 | 4 | (89.5) | 3 |",
  "",
  "*Measured in a dev build on a 300-turn thread. n.m. = not measured.*",
].join("\n");

const viz = (spec: unknown) => ["```viz", JSON.stringify(spec), "```", ""];
const VIZ_ANSWER = [
  "Here is where the release stands.",
  "",
  ...viz({
    type: "stat",
    data: [
      { label: "Plan items done", value: 3, delta: "+2 this week" },
      { label: "Open PRs", value: 8, delta: -3, vs: "vs last week" },
      { label: "Test time", value: 41.2, unit: "s", spark: [52, 50, 49, 47, 47, 44, 43, 41.2] },
    ],
  }),
  ...viz({
    type: "bars",
    title: "Keystroke cost by step",
    unit: "ms",
    data: [
      { label: "Measure height", value: 18 },
      { label: "Model picker", value: 11 },
      { label: "Project chip", value: 6 },
      { label: "Markdown", value: 3 },
    ],
  }),
  ...viz({ type: "bars", title: "Sessions per day", data: { Mon: 4, Tue: 7, Wed: 5, Thu: 9, Fri: 6, Sat: 2, Sun: 1 } }),
  ...viz({
    type: "line",
    title: "Frame time while typing",
    unit: "ms",
    area: true,
    data: {
      labels: Array.from({ length: 12 }, (_, i) => `${i}s`),
      series: [
        { name: "Before", values: [16, 18, 17, 22, 19, 24, 21, 26, 23, 20, 25, 22] },
        { name: "After", values: [5, 4, 6, 5, 4, 5, 6, 4, 5, 5, 4, 5] },
      ],
    },
  }),
  ...viz({ type: "spark", title: "Thread render time", unit: "ms", data: [9, 8.5, 8, 7, 7.2, 6, 5.5, 5, 4.6, 4.2, 4, 3.9] }),
  ...viz({
    type: "progress",
    title: "Release checklist",
    data: [
      { label: "Plan items", value: 3, max: 9 },
      { label: "Tests passing", value: 0.97 },
      { label: "Docs", value: 40, max: 100 },
    ],
  }),
  ...viz({
    type: "table",
    title: "Slowest renders",
    data: [
      { Component: "Thread", Renders: 1240, "Avg ms": 3.1 },
      { Component: "Omnibar", Renders: 860, "Avg ms": 1.4 },
      { Component: "SessionInfo", Renders: 210, "Avg ms": 0.9 },
    ],
  }),
  ...viz({
    type: "list",
    title: "Checks",
    data: [
      { label: "cargo test", detail: "workspace", value: "42s", tone: "ok" },
      { label: "npm test", value: "3s", tone: "ok" },
      { label: "lint:ui", detail: "2 findings", value: "18s", tone: "warn" },
      { label: "Release build", value: "failed", tone: "bad" },
    ],
  }),
  ...viz({
    type: "timeline",
    title: "This week",
    data: [
      { when: "2026-10-12T09:30", label: "Plan panel merged", tone: "ok" },
      { when: "2026-10-12T14:05", label: "Session names in review", detail: "PR 42, checks passing", tone: "accent" },
      { when: "2026-10-13", label: "Widgets started" },
    ],
  }),
  ...viz({ type: "pie", data: [1, 2] }),
].join("\n");

function transcript() {
  const out: unknown[] = [];
  for (let i = 0; i < turns; i++) {
    const last = i === turns - 1;
    const quote = `\n\n<plan-item project="parzi" id="quotes" title="Quote chips">\nClick an item to quote it into the composer.\nState: active. Needs: none. Branch: none.\n</plan-item>`;
    out.push({ kind: "user", text: last ? `Start this, and keep it small.${quote}` : `Turn ${i + 1}: look at why typing stalls, and check the thread too.` });
    out.push({ kind: "reasoning", text: "Checking the composer and the thread renderer." });
    out.push({ kind: "tool_call", id: `t${i}`, name: "fs.read", args: { path: "ui/src/lib/Omnibar.svelte" } });
    out.push({ kind: "tool_result", id: `t${i}`, name: "fs.read", ok: true, output: "ok", ms: 12 });
    if (last) {
      const failing = params.get("tests") === "fail";
      // A spawned Parzi helper plus native subagents render as inline delegate cards.
      out.push({ kind: "tool_call", id: "spawn1", name: "mcp__parzi__session_spawn", args: { title: "Time autosize on long drafts", prompt: "Measure autosize on a 2 KB draft and on 2,000 pasted lines, then report the timings.", model: "codex/gpt-5" }, at: now / 1000 - 80 });
      out.push({ kind: "tool_result", id: "spawn1", name: "mcp__parzi__session_spawn", ok: true, ms: 240, output: JSON.stringify({ session_id: "s1a", status: "running", title: "Time autosize on long drafts" }), at: now / 1000 - 79 });
      out.push({ kind: "tool_call", id: "sub1", name: "Agent", args: { description: "Trace the composer stall", prompt: "Find where typing stalls." } });
      out.push({ kind: "tool_result", id: "sub1", name: "Agent", ok: true, output: "The thread re-renders on every key.", ms: 41000 });
      out.push({ kind: "tool_call", id: "sub2", name: "Agent", args: { description: "Check the thread renderer", prompt: "Profile Thread.svelte." } });
      out.push({ kind: "tool_result", id: "sub2", name: "Agent", ok: true, output: "Fine.", ms: 23000 });
      // ?agents=1: more of them, one cut off. With &run=60000, sending a message starts two that keep working (startRun).
      if (params.get("agents")) {
        const agent = (id: string, description: string, prompt: string, output?: string, ms = 0, ok = true, subagent_type = "general-purpose") => {
          out.push({ kind: "tool_call", id, name: "Agent", args: { description, prompt, subagent_type }, at: Math.floor(Date.now() / 1000) - 75 });
          if (output !== undefined) out.push({ kind: "tool_result", id, name: "Agent", ok, output, ms });
        };
        agent("sub3", "Find every caller of autosize and note which ones pass a height", "List the callers.", "[Subagent hand-back] The text below is the final report of a subagent. The report follows:\n  ## Callers\n  \n  **Four places** call `autosize`: the composer, the side chat, the plan editor and the rename field. Only the plan editor passes a height, so the others measure twice on each key.\nagentId: a0a3 (use SendMessage with to: 'a0a3' to continue this agent)\n<usage>subagent_tokens: 20253\ntool_uses: 5\nduration_ms: 18463</usage>", 125_000, true, "Explore");
        agent("sub4", "Time a paste of 200 lines", "Measure it.", "", 9000, false);
        agent("sub5", "Check the old release", "See whether it stalls there too.");
      }
      out.push({ kind: "tool_call", id: "tests", name: "shell.exec", args: { cmd: "cargo test -p parzi-core" } });
      out.push({
        kind: "tool_result",
        id: "tests",
        name: "shell.exec",
        ok: true,
        ms: 8400,
        output: failing
          ? "exit 101\ntest plan::tests::caps ... FAILED\ntest plan::tests::summary ... FAILED\n\nfailures:\n\n---- plan::tests::caps stdout ----\n\nthread 'plan::tests::caps' (88) panicked at crates/parzi-core/src/plan.rs:1142:9:\nassertion `left == right` failed\n  left: 41\n right: 40\n\ntest result: FAILED. 97 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.31s\n"
          : "test result: ok. 99 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.29s\n",
      });
    }
    out.push({ kind: "assistant", text: ANSWER, done: true });
    if (last) {
      // Notices and a message from a subagent: the Running card lists them.
      out.push({ kind: "system", text: "Plan saved: 4 items", at: now / 1000 - 120 });
      out.push({ kind: "system", text: `parzi-inter:1${JSON.stringify({ from_run: "s1a", body: "Autosize takes 0.3 ms on a 2 KB draft now." })}`, at: now / 1000 - 60 });
      out.push({ kind: "tool_call", id: "ask1", name: "ask.user", args: { question: "Which fix should go out first?", options: ["Rounding", "Paste speed", "Both"] }, at: now / 1000 - 50 });
      out.push({ kind: "tool_result", id: "ask1", name: "ask.user", ok: true, ms: 9000, output: "Paste speed", at: now / 1000 - 41 });
      out.push({ kind: "tool_call", id: "sent1", name: "session.send", args: { session_id: "s1a", message: "Measure a paste of 2,000 lines too, then stop." }, at: now / 1000 - 40 });
      out.push({ kind: "tool_result", id: "sent1", name: "session.send", ok: true, ms: 90, output: "{}", at: now / 1000 - 40 });
      out.push({ kind: "assistant", text: VIZ_ANSWER, done: true });
      if (new URLSearchParams(location.search).has("waits"))
        out.push(
          { kind: "system", text: `parzi-inter:1 ${JSON.stringify({ from_run: "wait", body: "Waited for the checks on PR #12.\nPR #12 \"Faster paste\": 1 of 5 checks failed: engine." })}`, at: now / 1000 - 30 },
          { kind: "assistant", text: "The engine check failed on a formatting slip. I fixed it and pushed again.", done: true, at: now / 1000 - 20 },
        );
      out.push({
        kind: "artifact",
        id: "release-notes",
        title: "Release notes 0.1.36",
        artifact_kind: "markdown",
        version: 1,
        payload: { id: "release-notes", title: "Release notes 0.1.36", kind: "markdown", version: 1, content: "# Parzi 0.1.36\n\nA first draft." },
      });
      out.push({
        kind: "artifact",
        id: "release-notes",
        title: "Release notes 0.1.36",
        artifact_kind: "markdown",
        version: 2,
        payload: {
          id: "release-notes",
          title: "Release notes 0.1.36",
          kind: "markdown",
          version: 2,
          content: "# Parzi 0.1.36\n\nA faster, calmer release.\n\n## What changed\n\n- **Agents stay up** between messages: the second reply comes in under two seconds.\n- Text streams at a steady pace.\n- A *Background tasks* card shows what runs.\n\n## Fixed\n\n1. Links in research write-ups read on every theme.\n2. Pictures under a message line up.\n\n> Thanks to everyone who sent feedback.\n\n| Area | Before | After |\n| --- | --- | --- |\n| Second reply | 4.4 s | 1.7 s |\n\nRun `npm test` before you ship.",
        },
      });
      out.push({
        kind: "artifact",
        id: "autosize",
        title: "autosize.ts",
        artifact_kind: "code",
        version: 1,
        payload: { id: "autosize", title: "autosize.ts", kind: "code", language: "typescript", version: 1, content: "export function autosize(el: HTMLTextAreaElement) {\n  el.style.height = \"auto\";\n  el.style.height = `${Math.min(el.scrollHeight, 180)}px`;\n}" },
      });
      if (params.get("widget")) {
        out.push({
          kind: "widget",
          fence: "parzi-widget",
          payload: { type: "chart-line", title: "Second reply (s)", labels: ["Mon", "Tue", "Wed", "Thu", "Fri"], series: [{ name: "Before", points: [4.4, 4.1, 4.6, 4.3, 4.5] }, { name: "After", points: [1.2, 1.1, 0.9, 1.0, 0.8] }] },
        });
      }
      out.push({
        kind: "widget",
        fence: "parzi-todo",
        payload: { items: [{ title: "Find where typing stalls", state: "done" }, { title: "Cache the markdown head", state: "done" }, { title: "Check the thread at 300 turns", state: "active" }, { title: "Run the UI tests", state: "pending" }] },
      });
      out.push({
        kind: "widget",
        fence: "parzi-task",
        payload: { id: "mock-task-1", title: "Same slate accent on the website", brief: "Change the website's accent to the slate the app now uses (web/src/theme.css), check the hero and the buttons, and open a PR.", project: "website" },
      });
      out.push({
        kind: "widget",
        fence: "parzi-replies",
        payload: { question: "Release this as 0.1.36?", replies: [{ label: "Release 0.1.36", message: "Looks good, release 0.1.36." }, { label: "Not yet", message: "Not yet, I have more changes first." }] },
      });
      if (params.get("preview")) {
        out.push({
          kind: "artifact",
          id: "omnibar",
          title: "Omnibar",
          artifact_kind: "preview",
          version: 1,
          payload: {
            id: "omnibar",
            title: "Omnibar",
            kind: "preview",
            version: 1,
            content: JSON.stringify({
              component: "omnibar",
              variant: 1,
              input: "Redesign me",
              tokens: { radius: "20px", panel: "#1a2744", text: "#f4f4f5", bg: "#0e1420", accent: "#d6e4ff" },
            }),
          },
        });
      }
    }
  }
  // ?stream=1 saves what it streamed, as the engine would at turn end.
  for (const e of (globalThis as { __mockSaved?: unknown[] }).__mockSaved ?? []) out.push(e);
  // ?stopped=1 ends the thread on a turn the person stopped.
  if (params.get("stopped")) {
    out.push({ kind: "user", text: "Try the other renderer." });
    out.push({ kind: "tool_call", id: "ts1", name: "fs.read", args: { path: "ui/src/lib/md.ts" }, at: now - 14_000 });
    out.push({ kind: "tool_result", id: "ts1", name: "fs.read", ok: true, output: "ok", ms: 9, at: now - 13_000 });
    out.push({ kind: "tool_call", id: "ts2", name: "shell.exec", args: { cmd: "npm test" }, at: now - 12_000 });
    out.push({ kind: "system", text: "Stopped", at: now - 2_000 });
  }
  // ?error=rate_limit (or any error class) ends the thread on a failed turn.
  const err = params.get("error");
  if (err) {
    out.push({ kind: "user", text: "Go on with the parser." });
    out.push({ kind: "error", class: err, message: "You've hit your 5-hour limit · resets 2:30pm (Europe/Berlin) (HTTP 429)" });
  }
  return out;
}

const models = (ids: string[]) =>
  ids.map((id, i) => ({
    id,
    name: "",
    is_default: i === 0,
    efforts: ["low", "medium", "high", "xhigh", "max"],
    context_limit: i === 0 ? 200_000 : 1_000_000,
    images: true,
    pdf: i === 0,
    audio: i !== 0,
    video: false,
    reasoning: true,
    tools: true,
  }));
const board = [
  { provider: "claude", state: "ready", version: "2.4.0", account: "dev@example.com", hint: "", usage: [{ label: "Session", used_percent: 22, resets_at: Math.round(now / 1000) + 2.5 * 3600 }, { label: "Weekly", used_percent: 61, resets_at: Math.round(now / 1000) + 4 * 86400 }], models: models(["claude-opus-5-5", "claude-sonnet-5-5"]), gated: false, checked_at: now / 1000 },
  { provider: "codex", state: "ready", version: "0.9.1", hint: "", usage: [], models: models(["gpt-5", "gpt-5-mini"]), gated: false, checked_at: now / 1000 },
  { provider: "opencode", state: "signed_out", hint: "Run opencode auth login", usage: [], models: [], gated: false, checked_at: now / 1000 },
  { provider: "grok", state: "not_installed", hint: "", usage: [], models: [], gated: true, checked_at: now / 1000 },
  { provider: "antigravity", state: "unchecked", hint: "", usage: [], models: [], gated: true, checked_at: now / 1000 },
  { provider: "cursor", state: "disabled", hint: "", usage: [], models: [], gated: true, checked_at: now / 1000 },
];

const config = {
  version: 1,
  providers: { claude: { enabled: true, default_model: "claude/claude-opus-5-5" }, codex: { enabled: true } },
  lanes: { default_mode: "full", default_allowed_tools: [] },
  mcp: {
    servers: {
      diagonaldiagrams: { command: "uvx", args: ["diagonaldiagrams", "mcp"], enabled: true, timeout_ms: 60000 },
      github: { command: "", url: "https://api.githubcopilot.com/mcp/", auth: "gh", enabled: true, timeout_ms: 60000 },
    },
  },
  orchestrator: { max_concurrent: 4, mcp_idle_kill_secs: 600, queue_when_busy: true },
  routing: { order: ["claude", "codex"] },
  budget: { max_cost_usd: null, max_tokens: null },
  favorite_models: ["claude/claude-opus-5-5"],
};

/** As the built-in packs are (parzi-core paths.rs). */
const packOf = (stage: string, card: string, raised: string, outline: string, accent: string, text: string, text_dim: string) => ({ sidebar: stage, stage, card, raised, outline, accent, text, text_dim, bar: card, border: outline });
const PACKS: Record<string, ReturnType<typeof packOf>> = {
  journal: packOf("#1F1D1B", "#282624", "#322F2C", "#3F3C38", "#DF7F5F", "#E8E3D9", "#BCB8AF"),
  tokyo: packOf("#1A1B26", "#1F2335", "#24283B", "#3B4261", "#7AA2F7", "#C0CAF5", "#9AA5CE"),
  midnight: packOf("#000000", "#0E0E0E", "#161616", "#262626", "#E8E8E8", "#F2F2F2", "#A8A8A8"),
  newspaper: packOf("#E0DEDA", "#EAE9E6", "#F5F4F2", "#CDCBC6", "#3F5873", "#2F2E2B", "#55534E"),
};
const startPack = params.get("pack") ?? "journal";

const theme = {
  font: { family: "Inter", size: 14, mono: "JetBrains Mono", mono_size: 13 },
  // ?pack=newspaper and so on: a built-in pack. ?light=1: another light look.
  colors: params.get("light")
    ? { sidebar: "#f2f1ee", stage: "#f7f6f3", card: "", raised: "", outline: "", accent: "#1f1f1f", text: "#1c1c1c", text_dim: "#6b6b6b", bar: "#efeeea", border: "#dcdad5" }
    : PACKS[startPack],
  background: {
    image: params.get("bg") ? "backgrounds/mock.png" : "",
    height: 0.34,
    y: 0.5,
    fill: params.get("fill") === "full" ? "full" : "band",
    vignette: Number(params.get("vignette") ?? 0.25),
    dither: Number(params.get("dither") ?? 0.25),
    dither_size: Number(params.get("dsize") ?? 1),
  },
};

const themeCss = () =>
  `:root{--accent:${theme.colors.accent};--bg:${theme.colors.stage};--text:${theme.colors.text};${["card", "raised", "outline"].map((k) => (theme.colors[k as "card"] ? `--${k}:${theme.colors[k as "card"]};` : "")).join("")}--art-fill:${theme.background.fill};--vignette:${theme.background.vignette};--dither:${(theme.background.dither * 0.22).toFixed(3)};--dither-size:${theme.background.dither_size}px;}`;

const project = { slug: "parzi", title: "Parzi", folder: "D:\\Repos\\Parzi", note: "projects/parzi.md", notes: ["notes/style.md", "notes/release.conflict-laptop-macos.md", "notes/release.md"] };
const mockFiles: Record<string, string> = {};
const sampleMarkdown = (path: string) =>
  [
    `# ${String(path).split(/[\\/]/).pop()}`,
    "",
    "Notes for the mock backend. Select any sentence in a section to highlight it, add a note, or ask the agent about it.",
    "",
    ...[1, 2, 3, 4, 5].flatMap((n) => [
      `## Problem ${n}`,
      "",
      `Pure superheated steam at state ${n} carries energy $W = -p\\,\\Delta V$ across the boundary. **Check the units** before you simplify.`,
      "",
      "1. Pure superheated steam, in a sentence long enough to fill the column and wrap onto a second line of the page.",
      "2. A closed pot of boiling water.",
      "",
    ]),
  ].join("\n");

const widgetNotes: Record<string, string> = {
  "notes/highlight-demo.md": sampleMarkdown("highlight-demo.md"),
  "widgets/open-prs.md": [
    "---",
    "title: Open pull requests",
    "---",
    "Open pull requests by repository. Refreshed when asked.",
    "",
    "```viz",
    JSON.stringify({ type: "bars", data: [{ label: "parzi", value: 4 }, { label: "memory-ai", value: 2 }, { label: "thesis", value: 1 }, { label: "dotfiles", value: 1 }] }),
    "```",
  ].join("\n"),
  "widgets/release.md": [
    "Where the release stands.",
    "",
    "```viz",
    JSON.stringify({
      type: "stat",
      title: "Release 0.1.28",
      data: [
        { label: "Items done", value: 3, delta: "+2 this week" },
        { label: "Tests", value: 412, delta: 18, spark: [361, 370, 372, 380, 388, 394, 401, 412] },
      ],
    }),
    "```",
  ].join("\n"),
};

const browserPrefs = {
  devtools: false,
  agentSignIns: false,
  windows: true,
};

const mockHosts = [
  {
    id: "host-1",
    job_id: "sh-1",
    cmd: "npm run dev",
    workdir: "D:\\Repos\\Parzi\\ui",
    urls: ["http://localhost:1420"],
    running: true,
    exit: null as number | null,
    started: now - 8_220_000,
    ms: 8_220_000,
  },
  {
    id: "host-2",
    job_id: null as string | null,
    cmd: "python -m http.server 8000",
    workdir: "D:\\Repos\\Parzi",
    urls: ["http://localhost:8000"],
    running: false,
    exit: 0 as number | null,
    started: now - 900_000,
    ms: 0,
  },
];

/** A slide with the file's name on it. */
function mockPicture(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="800" viewBox="0 0 1280 800"><rect width="1280" height="800" fill="#fff"/><rect width="1280" height="90" fill="#3465a8"/><text x="40" y="60" font-size="42" fill="#fff" font-family="sans-serif">${name}</text><path d="M330 200h260q30 210 260 260v110q-400 -40 -520 -370" fill="none" stroke="#111" stroke-width="8"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

// ?answer=1 answers at length, ?answer=lesson with pictures in the text. ?run=4000 starts a run
// of that many ms.
const runMs = Number(params.get("run")) || 0;
const said: Record<string, unknown[]> = {};
const runs = new Map<string, { tick: ReturnType<typeof setInterval>; end: ReturnType<typeof setTimeout> }>();
const runEvent = async (e: Record<string, unknown>) => {
  const { emit } = await import("@tauri-apps/api/event");
  await emit("parzi://run-event", e);
};
const setStatus = (sid: string, status: string) => {
  const s = sessions.find((x) => x.id === sid);
  if (s) s.status = status;
};
function endRun(sid: string, how: "done" | "cancelled") {
  const run = runs.get(sid);
  if (!run) return;
  clearInterval(run.tick);
  clearTimeout(run.end);
  runs.delete(sid);
  if (how === "done") (said[sid] ??= []).push({ kind: "assistant", text: "Done: that's handled." });
  setStatus(sid, how === "done" ? "idle" : "killed");
  void runEvent(how === "done" ? { kind: "done", session: sid, turns: 1 } : { kind: "error", session: sid, error: "cancelled" });
}
const LESSON = `# Why a diesel needs no spark

Push down hard on a bicycle pump with your thumb over the end and it gets warm. **A diesel engine takes that one effect and builds a whole machine on it.** This page follows one gulp of air through it.

![The four strokes as one loop, drawn as $p$ over $v$](C:\\TUM\\WS 2026 (new)\\.pages\\page 128.png)

Read the loop clockwise. From 1 to 2 the piston squeezes the air and no heat gets in or out, so all the work goes into making it hot. That is the whole trick: by point 2 it is hotter than the fuel needs to catch fire.

## Where the heat comes in

Between 2 and 3 the fuel burns *while the piston already moves away*. The volume grows as fast as the gas heats up, so the pressure stays level:

$$q_{23} = c_p\\,(T_3 - T_2)$$

An Otto engine does this at constant volume instead, which is why its loop has a point at the top and this one has a roof.

![Otto](C:/TUM/pages/otto.png) ![Diesel](C:/TUM/pages/diesel.png)

1. Find $T_2$ from the compression ratio.
2. Read the roof's length off the drawing:

   ![The roof is the injection](C:/TUM/pages/roof.png)

3. Put both into the formula.

![Not there](C:/TUM/pages/gone.png)

So a longer roof means more work, but less of the heat turned into it. Next we look at how much less.`;

function answerRun(sid: string, prompt: string) {
  const all = (said[sid] ??= []);
  all.push({ kind: "user", text: prompt });
  setStatus(sid, "active");
  const t = Date.now().toString(36);
  const intro = "First I read what is there.";
  const lesson = params.get("answer") === "lesson";
  const body = lesson ? LESSON : Array.from({ length: 40 }, (_, i) => `Part ${i + 1}. ${"The reply goes on while an earlier part of it is being read. ".repeat(1 + (i % 4))}`).join("\n\n");
  const saved: unknown[] = [{ kind: "assistant", text: intro }];
  const queue: Record<string, unknown>[] = [{ kind: "text", text: intro }];
  for (let i = 0; i < 4; i++) {
    const call = { kind: "tool_call", id: `${t}-${i}`, name: "fs.read", args: { path: `ui/src/${i}.ts` } };
    const result = { kind: "tool_result", id: call.id, name: call.name, ok: true, ms: 12, output: lesson && i > 1 ? `Saved C:\\TUM\\pages\\${i === 2 ? "otto" : "spare"}.png` : "ok" };
    queue.push(call, result);
    saved.push(call, result);
  }
  saved.push({ kind: "assistant", text: body, done: true });
  for (let i = 0; i < body.length; i += 60) queue.push({ kind: "text", text: body.slice(i, i + 60) });
  const tick = setInterval(() => {
    const e = queue.shift();
    if (e) return void runEvent({ ...e, session: sid });
    clearInterval(tick);
    runs.delete(sid);
    all.push(...saved);
    setStatus(sid, "idle");
    void runEvent({ kind: "done", session: sid, turns: 1 });
  }, 40);
  runs.set(sid, { tick, end: setTimeout(() => {}, 0) });
}
function startRun(sid: string, prompt: string) {
  if (runs.has(sid)) throw new Error(`still working on ${sid}`);
  (said[sid] ??= []).push({ kind: "user", text: prompt });
  setStatus(sid, "active");
  // Two tool steps, for the Running card: one that ends, one still going.
  const t = Date.now().toString(36);
  void runEvent({ kind: "tool_call", session: sid, id: `${t}-a`, name: "fs.read", label: "Reading ui/src/App.svelte" });
  setTimeout(() => void runEvent({ kind: "tool_result", session: sid, id: `${t}-a`, name: "fs.read", ok: true, ms: 420 }), 500);
  setTimeout(() => void runEvent({ kind: "tool_call", session: sid, id: `${t}-b`, name: "shell.exec", label: "Running npm test" }), 700);
  if (params.get("agents")) {
    void runEvent({ kind: "tool_call", session: sid, id: `${t}-s1`, name: "Agent", label: "Agent", args: { description: "Compare the two renderers", subagent_type: "Explore", prompt: "Render the same long reply with the old and the new reader, and say which blocks come out different and why." } });
    void runEvent({ kind: "tool_call", session: sid, id: `${t}-s2`, name: "Agent", label: "Agent", args: { description: "Write the regression test", run_in_background: true, prompt: "Add a test that fails when a key press measures the field more than once." } });
    void runEvent({ kind: "tool_result", session: sid, id: `${t}-s2`, name: "Agent", ok: true, ms: 1200, output: "Async agent launched successfully.\nagentId: a0a4 (internal ID)" });
  }
  const tick = setInterval(() => void runEvent({ kind: "text", session: sid, text: "Working on it. " }), 700);
  runs.set(sid, { tick, end: setTimeout(() => endRun(sid, "done"), runMs) });
}

// ?terminal=ask: the agent of the open session asks in a terminal after a moment; ?terminal=late
// asks once window.mockAsk() is called. Shells opened from the pane say back what is typed.
interface MockTerm {
  info: Record<string, unknown> & { id: string; kind: string; running: boolean; waiting: string | null; exit: number | null; stopped: boolean };
  out: string;
  line: string;
  answer?: (line: string) => void;
}
const mockTerms = new Map<string, MockTerm>();
const say = async (event: string, payload: unknown) => (await import("@tauri-apps/api/event")).emit(event, payload);
const b64 = (s: string) => btoa(String.fromCharCode(...new TextEncoder().encode(s)));
function termSays(t: MockTerm, text: string) {
  const at = new TextEncoder().encode(t.out).length;
  t.out += text;
  void say("parzi://terminal-out", { id: t.info.id, at, data: b64(text) });
}
function termIs(t: MockTerm, over: Partial<MockTerm["info"]>) {
  t.info = { ...t.info, ...over } as MockTerm["info"];
  void say("parzi://terminal", t.info);
}
let termSeq = 0;
function mockTerm(kind: string, over: Record<string, unknown>, first: string): MockTerm {
  const t: MockTerm = {
    info: { id: `tm-${++termSeq}`, kind, session: null, title: "Terminal", reason: "", cmd: "", cwd: "D:\\Repos\\Parzi", running: true, exit: null, stopped: false, started: Date.now(), waiting: null, ...over },
    out: first,
    line: "",
  };
  mockTerms.set(t.info.id, t);
  void say("parzi://terminal", t.info);
  return t;
}
function mockAsk(session = "s1") {
  const q = "? Authenticate Git with your GitHub credentials? (Y/n) ";
  const t = mockTerm("ask", { session, title: "gh auth login", cmd: "gh auth login", reason: "Sign in to GitHub so I can open the pull request." }, "\x1b[1m? What account do you want to log into?\x1b[0m \x1b[36mGitHub.com\x1b[0m\r\n\x1b[32m✓\x1b[0m See https://docs.github.com for help\r\n");
  setTimeout(() => {
    termSays(t, `\x1b[33m${q}\x1b[0m`);
    termIs(t, { waiting: q.trim() });
  }, 500);
  t.answer = (line) => {
    termSays(t, `\r\n\x1b[32m✓ Logged in (${line || "Y"})\x1b[0m\r\n`);
    termIs(t, { running: false, exit: 0, waiting: null });
  };
  return t.info.id;
}
(window as unknown as { mockAsk: typeof mockAsk }).mockAsk = mockAsk;
if (params.get("terminal") === "ask") setTimeout(() => mockAsk(), 1500);

// Notifications are only noted down: window.mockNotices has what was sent, taken back and
// counted, `where` says whether Parzi is in front, and mockNotices.click() answers one.
const mockNotices = {
  where: "front" as "front" | "sent" | "off",
  sent: [] as Record<string, unknown>[],
  cleared: [] as string[],
  waiting: 0,
  badge: "",
  /** Messages that reached the engine, then answers. */
  sends: [] as unknown[],
  got: [] as unknown[],
  click: (c: Record<string, string>) => say("parzi://notice", { id: "", session: "", action: "open", text: "", ...c }),
  event: (e: Record<string, unknown>) => {
    // The engine keeps a failed run's error in the thread.
    if (e.kind === "error" && e.error !== "cancelled") (said[e.session as string] ??= []).push({ kind: "error", class: "rate_limit", message: e.error });
    return say("parzi://run-event", e);
  },
};
(window as unknown as { mockNotices: typeof mockNotices }).mockNotices = mockNotices;

const handlers: Record<string, (a: Record<string, unknown>) => unknown> = {
  notice_show: (a) => {
    const n = a.notice as Record<string, unknown>;
    if (mockNotices.where === "sent" || (n.anyway && mockNotices.where !== "off")) mockNotices.sent.push(n);
    return n.anyway && mockNotices.where === "front" ? "sent" : mockNotices.where;
  },
  notice_clear: (a) => void mockNotices.cleared.push(String(a.id)),
  notice_allowed: () => mockNotices.where !== "off",
  notice_settings: () => null,
  approve_tool: (a) => void mockNotices.got.push([a.key, a.session, a.allow]),
  answer_question: (a) => void mockNotices.got.push([a.key, a.session, a.answer]),
  notice_waiting: (a) => {
    mockNotices.waiting = Number(a.count);
    mockNotices.badge = String(a.badge);
  },
  terminal_list: () => [...mockTerms.values()].map((t) => t.info),
  terminal_open: (a) => {
    const t = mockTerm("shell", { cwd: a.cwd }, `PS ${a.cwd}> `);
    t.answer = (line) => {
      if (line === "exit") return termIs(t, { running: false, exit: 0 });
      termSays(t, `\r\n${line ? `\x1b[31mnot a real shell:\x1b[0m ${line}\r\n` : ""}PS ${a.cwd}> `);
    };
    return t.info;
  },
  terminal_read: (a) => {
    const t = mockTerms.get(String(a.id));
    return t ? { at: 0, data: b64(t.out) } : null;
  },
  terminal_write: (a) => {
    const t = mockTerms.get(String(a.id));
    if (!t?.info.running) return false;
    for (const c of String(a.text)) {
      if (c === "\r") {
        if (t.info.waiting) termIs(t, { waiting: null });
        const line = t.line;
        t.line = "";
        t.answer?.(line);
      } else if (c >= " ") {
        t.line += c;
        termSays(t, c);
      }
    }
    return true;
  },
  terminal_resize: () => null,
  terminal_stop: (a) => {
    const t = mockTerms.get(String(a.id));
    if (t?.info.running) termIs(t, { running: false, stopped: true, exit: 1, waiting: null });
    return !!t;
  },
  terminal_close: (a) => {
    mockTerms.delete(String(a.id));
    void say("parzi://terminal-closed", a.id);
    return null;
  },
  agent_install: (a) => {
    const t = mockTerm("setup", { title: `Install ${a.provider}`, reason: "Answer here if it asks you something.", cmd: "npm install -g" }, "npm install -g\r\n");
    setTimeout(() => {
      termSays(t, "Need to install the following packages. Ok to proceed? (y) ");
      termIs(t, { waiting: "Ok to proceed? (y)" });
    }, 600);
    t.answer = () => {
      termSays(t, "\r\nnpm ERR! network is down\r\n");
      termIs(t, { running: false, exit: 1, waiting: null });
    };
    return t.info;
  },
  app_version: () => "0.1.25-dev",
  app_memory: () => ({ app: 27_000_000, window: 420_000_000, agents: 0 }),
  list_threads: () => sessions,
  get_thread: (a) => {
    if (a.id === "s-new") return [{ ...sessions[0], id: "s-new", title: "New session", status: "active" }, []];
    const side = String(a.id);
    if (side.startsWith("side-")) return [{ ...sessions[0], id: side, title: "Side chat", status: runs.has(side) ? "active" : "idle" }, [...(said[side] ?? [])]];
    const s = sessions.find((x) => x.id === a.id) ?? sessions[0];
    return [s, s.status === "draft" ? [] : [...transcript(), ...(said[s.id] ?? [])]];
  },
  kill_run: (a) => endRun(a.id as string, "cancelled"),
  answer_plan_proposal: (a) => {
    const s = sessions.find((x) => x.id === a.id) as Record<string, unknown> | undefined;
    if (!s) throw new Error(`no session ${a.id}`);
    if (a.accept && s.proposal) s.plan = { ...(s.proposal as object), items: (s.proposal as { items: { title: string }[] }).items.map((i) => ({ title: i.title, state: "pending" })) };
    s.proposal = null;
    return { ...s };
  },
  set_session_environment: (a) => {
    const s = sessions.find((x) => x.id === a.id);
    if (!s) throw new Error(`no session ${a.id}`);
    if (runs.has(s.id)) throw new Error("stop the session's run before moving it");
    if (a.cwd) s.cwd = String(a.cwd);
    if (a.project) s.project = String(a.project);
    return { ...s };
  },
  set_session_pinned: (a) => {
    const s = sessions.find((x) => x.id === a.id);
    if (!s) throw new Error(`no session ${a.id}`);
    s.pinned = !!a.pinned;
    return { ...s };
  },
  provider_statuses: () => board,
  refresh_providers: () => board,
  refresh_usage: () => board,
  get_config: () => structuredClone(config),
  "plugin:updater|check": () =>
    params.get("update") ? { rid: 1, currentVersion: "1.2.9", version: "1.3.0", date: null, body: "", rawJson: {} } : null,
  "plugin:updater|download": () => null,
  "plugin:updater|install": () => null,
  restart_app: () => {
    (window as unknown as { mockRestarted: boolean }).mockRestarted = true;
    return null;
  },
  agent_keys: () => [...mockKeys],
  set_agent_key: (a) => {
    const { provider, key } = a as { provider: string; key: string | null };
    if (key) mockKeys.add(provider);
    else mockKeys.delete(provider);
    return null;
  },
  acp_registry: () => [
    { id: "gemini", name: "Gemini CLI", command: "gemini", args: ["--acp"] },
    { id: "github-copilot-cli", name: "GitHub Copilot", command: "copilot", args: ["--acp"] },
  ],
  save_config: (a) => {
    Object.assign(config, structuredClone((a as { cfg: typeof config }).cfg));
    return null;
  },
  waits: () =>
    new URLSearchParams(location.search).has("waits")
      ? sessions.filter((s) => s.title === "Fix the composer freeze").flatMap((s) => [
          { id: "w-1", session: s.id, label: "PR #12 to merge", note: "3 of 5 checks done", since: now - 252_000 },
          { id: "w-2", session: s.id, label: "the preview site to answer", note: "", since: now - 41_000 },
        ])
      : [],
  wait_stop: () => true,
  shell_jobs: () => [
    { id: "fg-1", cmd: "cargo test -p parzi-runtime", background: false, running: false, exit: 0, started: now - 600_000, ms: 48_000 },
    { id: "fg-2", cmd: "npm run lint:ui", background: false, running: false, exit: 1, started: now - 300_000, ms: 18_000 },
    { id: "sh-1", cmd: "npm run dev", background: true, running: true, exit: null, started: now - 8_220_000, ms: 8_220_000, urls: ["http://localhost:1420"], host_id: "host-1" },
  ],
  shell_hosts: () => mockHosts.map((h) => ({ ...h })),
  shell_kill: (a) => {
    const h = mockHosts.find((x) => x.job_id === a.id);
    if (h) {
      h.running = false;
      h.exit = -1;
    }
    return true;
  },
  git_branches: () => ({ current: "main", all: ["main", "plan/sidebar-polish", "release/0.1"] }),
  rewind_thread: () => sessions[0],
  context_parts: () => ({ instructions: 6400, notes: 1800, tools: 9200 }),
  connector_check: () =>
    new Promise((r, no) =>
      setTimeout(
        () =>
          params.get("connector") === "fail"
            ? no("tool `diagonaldiagrams`: initialize: server closed the pipe\nuvx: error: Failed to fetch: https://pypi.org/simple/diagonaldiagrams/\n  Caused by: dns error: failed to lookup address information")
            : r(14),
        900,
      ),
    ),
  connector_sign_in: () => new Promise((r) => setTimeout(() => r(12), 1200)),
  connectors_found: () => [
    { name: "isar", source: "Claude Code", server: { command: "node", args: ["mcp/src/index.js"], enabled: true } },
    { name: "conductor", source: "Grok", server: { command: "conductor.exe", args: ["mcp"], enabled: true } },
  ],
  connectors_from_text: () => [],
  connector_forget: () => null,
  connector_details: () => ({
    title: "GitHub",
    icon: null,
    tools: [
      { name: "get_me", description: "Get details of the authenticated GitHub user.", read_only: true, destructive: false, mode: "auto" },
      { name: "create_pull_request", description: "Create a new pull request in a GitHub repository.", read_only: false, destructive: false, mode: "" },
      { name: "delete_file", description: "Delete a file from a GitHub repository.", read_only: false, destructive: true, mode: "off" },
    ],
  }),
  get_theme: () => theme,
  get_theme_css: () => themeCss(),
  apply_pack: (a) => {
    const name = String(a.name);
    theme.colors = PACKS[name];
    return themeCss();
  },
  // Keeps the window's answers to desk calls, for checks to read.
  desk_answer: (a) => {
    const w = window as unknown as { __deskAnswers?: Record<string, unknown> };
    (w.__deskAnswers ??= {})[String(a.id)] = a.result;
    return null;
  },
  // Lets a check change the mock's theme the way an agent's desk_theme would.
  mock_set_theme: (a) => {
    Object.assign(theme.colors, (a.colors ?? {}) as object);
    Object.assign(theme.background, (a.background ?? {}) as object);
    return null;
  },
  tool_image: (a) => mockPicture(String(a.path)),
  reply_image: async (a) => {
    await new Promise((r) => setTimeout(r, 150));
    if (String(a.path).includes("gone")) throw "not on this computer";
    return mockPicture(String(a.path));
  },
  background_url: () => (params.get("bg") ? "C:/mock/wallpaper.png" : ""),
  list_background_urls: () => [],
  list_pack_infos: () =>
    Object.entries(PACKS).map(([name, colors]) => ({ name, builtin: true, colors, has_art: false })),
  remote_info: () =>
    params.get("remote")
      ? { label: "box", user: "lucas", host: "box.example.net", version: "0.1.27", linked_at: now, alive: true, synced_at: now - 180_000, device: "pc" }
      : null,
  remote_sync: () => "synced",
  remote_providers: () =>
    params.get("remote")
      ? [
          { provider: "claude", state: "ready", version: "2.4.0", hint: "", usage: [{ label: "Session", used_percent: 64 }], models: [], gated: false, checked_at: now / 1000 },
          { provider: "codex", state: "signed_out", version: "0.9.1", hint: "Sign in to Codex on box", usage: [], models: [], gated: false, checked_at: now / 1000 },
          { provider: "opencode", state: "not_installed", version: "", hint: "", usage: [], models: [], gated: false, checked_at: now / 1000 },
        ]
      : [],
  remote_projects: () => [],
  brain_context: () => ({ project, text: "", attached: [], listed: [], overflow: [], chars: 0, tokens: 1840 }),
  brain_project_folders: (a) => {
    const { slug, folders } = a as { slug: string; folders: string[] };
    mockFolders[slug] = folders;
    return { slug, title: slug, folder: folders[0], folders, note: `projects/${slug}.md`, notes: [] };
  },
  brain_project_look: (a) => {
    const { slug, color, icon } = a as { slug: string; color: string | null; icon: string | null };
    return { slug, title: slug, folder: "", folders: [], color: color ?? undefined, icon: icon ?? undefined, note: `projects/${slug}.md`, notes: [] };
  },
  brain_project_delete: (a) => `projects/${(a as { slug: string }).slug}.md`,
  brain_projects: () => [
    project,
    { slug: "memory-ai", title: "memory-ai", folder: "D:\\Repos\\memory-ai", note: "projects/memory-ai.md", notes: [] },
    { slug: "thesis", title: "Thesis", folder: "D:\\Uni\\thesis", note: "projects/thesis.md", notes: ["notes/style.md"] },
  ].map((p) => ({ ...p, folders: mockFolders[p.slug] ?? [p.folder] })),
  brain_read: (a) => widgetNotes[String(a.path)] ?? `# ${String(a.path)}\n\nA note for the mock backend.\n`,
  brain_write: (a) => {
    const path = String(a.path);
    const content = String(a.content ?? "");
    widgetNotes[path] = content;
    return { path, title: path.split("/").pop() ?? path, projects: [], tags: [], pinned: false, links: [], modified: Date.now() / 1000, bytes: content.length, summary: content.slice(0, 120) };
  },
  brain_dir: () => "C:\\Users\\dev\\.parzi\\brain",
  read_text_file: (a) => {
    const path = String(a.path);
    return mockFiles[path] ?? sampleMarkdown(path);
  },
  write_text_file: (a) => {
    mockFiles[String(a.path)] = String(a.content ?? "");
  },
  file_stamp: () => "1:100",
  take_pending_files: () => [],
  resolve_local_link: (a) => {
    const target = String(a.target ?? "").trim();
    const base = String(a.baseDir ?? a.workspaceDir ?? "").trim().replace(/[\\/]+$/, "");
    if (!target) return null;
    if (/^[a-z]:[\\/]/i.test(target)) return target;
    return base ? `${base}/${target.replace(/^\.?\//, "")}` : target;
  },
  git_branch: () => "main",
  list_dir: (a) => {
    const all = ["README.md", "CHANGELOG.md", ".github/workflows/release.yml", "ui/src/App.svelte", "ui/src/lib/FilePanel.svelte", "ui/src/lib/Omnibar.svelte", "ui/src/lib/Thread.svelte", "ui/package.json", "src-tauri/src/files.rs", "src-tauri/Cargo.toml", "crates/parzi-core/src/theme.rs", "docs/releasing.md"];
    const rel = String(a.rel ?? "");
    const at = rel ? `${rel}/` : "";
    const seen = new Map<string, boolean>();
    for (const f of all) if (f.startsWith(at)) { const rest = f.slice(at.length); const i = rest.indexOf("/"); seen.set(i < 0 ? rest : rest.slice(0, i), i >= 0); }
    return [...seen].map(([name, dir]) => ({ name, dir })).sort((x, y) => Number(y.dir) - Number(x.dir) || x.name.localeCompare(y.name));
  },
  list_files: (a) => ["README.md", "CHANGELOG.md", "ui/src/App.svelte", "ui/src/lib/FilePanel.svelte", "ui/src/lib/Omnibar.svelte", "ui/src/lib/Thread.svelte", "src-tauri/src/files.rs", "crates/parzi-core/src/theme.rs", "docs/releasing.md"].filter((f) => f.toLowerCase().includes(String(a.query ?? "").toLowerCase())),
  search_suggest: (a) => [`${a.query} docs`, `${a.query} tutorial`],
  browser_prefs: () => browserPrefs,
  browser_set_pref: (a) => {
    if (a.name === "devtools") browserPrefs.devtools = !!a.on;
    if (a.name === "agentSignIns") browserPrefs.agentSignIns = !!a.on;
    return browserPrefs;
  },
  onboard_scan: () => scan,
  onboard_import: (a) => ({
    notes: Math.max(0, (a.notes as string[]).length - 1),
    projects: (a.folders as string[]).length,
    skipped: (a.notes as string[]).length ? ["Claude Code CLAUDE.md: larger than 256 KB"] : [],
  }),
  remote_setup: async (a) => {
    const { emit } = await import("@tauri-apps/api/event");
    const refused = !a.password ? "refused the key (Permission denied (publickey,password).)" : a.password === "wrong" ? "refused that password (Permission denied)" : "";
    if (refused) {
      await emit("parzi://remote-setup", { step: "connect", state: "fail", detail: `${a.user}@${a.host} ${refused}` });
      throw refused;
    }
    await emit("parzi://remote-setup", { step: "connect", state: "ok", detail: "box.example.net:22" });
    await emit("parzi://remote-setup", { step: "key", state: "ok", detail: "Parzi's key added" });
    await emit("parzi://remote-setup", { step: "install", state: "run", detail: "Downloading Parzi 0.1.32" });
    await new Promise((r) => setTimeout(r, 20_000));
    await emit("parzi://remote-setup", { step: "install", state: "ok", detail: "Parzi 0.1.32" });
    return { label: "box", user: "dev", host: "box.example.net", version: "0.1.32", linked_at: Date.now(), alive: true, synced_at: Date.now(), device: "pc" };
  },
  // ?late=1: a new session's run has not recorded the message yet when the app reloads.
  read_image_data_url: () => `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><rect width="320" height="200" fill="teal"/><circle cx="160" cy="100" r="60" fill="gold"/></svg>')}`,
  stage_image: (a) => `C:/mock/attachments/${a.name}`,
  check_attachments: (a) => (a.paths as string[]).filter((p) => /huge/.test(p)).map((p) => [p, "pictures over 20 MB do not go"]),
  resend_last: (a) => {
    mockNotices.sends.push(a);
    if (runMs) startRun(a.sessionId as string, "");
  },
  send_message: (a) => {
    mockNotices.sends.push(a);
    const sid = (a.sessionId as string | null) ?? (a.parent ? `side-${Date.now()}` : params.get("late") ? "s-new" : "s1");
    const files = a.attachments as string[];
    const prompt = files?.length ? `${a.prompt}\n[attached: ${files.join(", ")}]` : (a.prompt as string);
    if (params.get("answer")) answerRun(sid, prompt);
    else if (runMs) startRun(sid, prompt);
    return sid;
  },
};

const win = (...parts: string[]) => parts.join("\\");
const note = (tool: string, title: string, file: string, kind = "skill") => ({ source: win("C:", "Users", "dev", `.${tool}`, file), title, kind, bytes: 2048 });
const scan = {
  tools: [
    {
      id: "claude",
      name: "Claude Code",
      found: true,
      notes: [
        note("claude", "Claude Code CLAUDE.md", "CLAUDE.md", "instructions"),
        note("claude", "parzi memory", win("projects", "D--Repos-Parzi", "memory", "MEMORY.md"), "memory"),
        note("claude", "thesis memory", win("projects", "D--Thesis", "memory", "MEMORY.md"), "memory"),
        ...["release-notes", "svelte-check", "screenshot", "changelog", "pr-review", "deploy", "bench", "triage"].map((n) => note("claude", n, win("skills", n, "SKILL.md"))),
      ],
    },
    { id: "codex", name: "Codex", found: true, notes: [note("codex", "Codex AGENTS.md", "AGENTS.md", "instructions")] },
    { id: "grok", name: "Grok", found: false, notes: [] },
    { id: "cursor", name: "Cursor", found: true, notes: [] },
  ],
  folders: ["Parzi", "memory-ai", "Thesis", "website", "dotfiles", "notes-app", "rust-play", "gpu-bench", "recipes", "invoice-tool", "talk-slides", "old-blog", "scratch"].map((name, i) => ({
    path: win("D:", "Repos", name),
    name,
    sources: ["claude"],
    last_used: now - i * 86_400_000,
    exists: true,
  })),
};

mockWindows("main");
mockConvertFileSrc("windows");
mockIPC((cmd, payload) => handlers[cmd]?.((payload ?? {}) as Record<string, unknown>) ?? null, { shouldMockEvents: true });

try {
  localStorage.setItem("parzi.onboarded.v1", view === "setup" ? "false" : "true");
  const composer = { input: "", mode: "build", model: "claude/claude-opus-5-5", effort: "medium", attachments: [] };
  const tab = (id: string, kind: string, title: string, sessionId: string | null = null, extra: Record<string, unknown> = {}) => ({
    id,
    kind,
    title,
    sessionId,
    cwd: "D:\\Repos\\Parzi",
    composer: { ...composer, ...extra },
  });
  const quotes = params.get("quote")
    ? [
        { project: "parzi", id: "prs", title: "PR badges" },
        { project: "parzi", id: "widgets", title: "Movable Home widgets" },
      ]
    : [];
  const title = (id: string) => sessions.find((x) => x.id === id)?.title ?? "Session";
  const tabs = [tab("t-home", "session", "New session"), tab("t-s1", "session", title("s1"), "s1", { quotes }), tab("t-s2", "session", title("s2"), "s2")];
  const saved: unknown[] = [...tabs];
  // Page tabs are an agent's own pages now (browser.open).
  if (view === "page") saved.push({ id: "t-page", kind: "page", title: "Example", url: "https://example.com/", owner: "s1" });
  const active = { home: "t-home", session: "t-s1", page: "t-page" }[view] ?? "t-s1";
  localStorage.setItem("parzi.tabs.v1", JSON.stringify({ tabs: saved, active }));
  const sites = [
    ["https://github.com/lucas19919/Parzi", "Parzi on GitHub"],
    ["https://docs.rs/tauri", "tauri - Rust docs"],
    ["https://svelte.dev/docs", "Svelte docs"],
    ["https://news.ycombinator.com", "Hacker News"],
  ];
  localStorage.setItem("parzi.pins.v1", JSON.stringify(sites.map(([url, title]) => ({ url, title }))));
} catch {}

export const mockView = view;
export const mockLive = !!params.get("live");
export const mockRequest = params.get("request") ?? "";
export const mockQuestion = params.get("question") ?? "";
export const mockApproval = params.get("approval") ?? "";
