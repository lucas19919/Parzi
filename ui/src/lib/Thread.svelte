<script lang="ts">
  import { SLIDE, easeOut } from "./motion";
  import { createEventDispatcher, tick } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { fade } from "svelte/transition";
  import type { Place } from "./follow";
  import { handleLinkClick } from "./links";
  import { codeBlockClick, fenced, htmlBlocks, liveHtml, mdHtml, replyHtml, richReady, splitSegments } from "./md";
  import Widget from "./widgets/Widget.svelte";
  import ArtifactCard from "./widgets/ArtifactCard.svelte";
  import Viz from "./viz/Viz.svelte";
  import RunBlock from "./RunBlock.svelte";
  import Said from "./Said.svelte";
  import ToolPictures, { picturesIn } from "./ToolPictures.svelte";
  import { picturesWritten, samePath } from "./pictureText";
  import { replyPictures } from "./replyPictures";
  import WorkedTurn from "./WorkedTurn.svelte";
  import Icon from "./Icon.svelte";
  import { api, type AgentRequest, type ChatEvent, type Proposal, type ProviderStatus, type Question, type SessionMeta, type TerminalInfo } from "./api";
  import { provideSessionLinks } from "./sessionLinks";
  import type { Approval } from "./live";
  import { splitQuotes } from "./oldQuotes";
  import QuoteCard from "./QuoteCard.svelte";
  import { splitQuoted, type Quote } from "./quotes";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";
  import { formatTime } from "./time";
  import { viewImage } from "./imageViewer";
  import ReplyButtons from "./ReplyButtons.svelte";
  import DraftCard from "./DraftCard.svelte";
  import QuestionCard from "./QuestionCard.svelte";
  import { board, nextStep, setupWaits } from "./providerStore";
  import { buildTurns, foldTurn, lastTurnStart, replyOf, workedLine, type Block, type Turn } from "./timeline";

  function when(at: number | undefined): string {
    if (!at) return "";
    return formatTime(at * 1000);
  }

  export let events: ChatEvent[] = [];
  /** What the running turn has sent that the store may not have yet, in
   *  the shape of saved events: one timeline draws both. */
  export let liveEvents: ChatEvent[] = [];
  export let streaming = false;
  export let session = "";
  /** Set when this session is a draft: it has not run yet. */
  export let draft: { title: string; brief: string } | null = null;
  export let draftStarting = false;
  export let approval: Approval | null = null;
  export let question: Question | null = null;
  /** A plan the agent proposed, waiting on the session for an Accept. */
  export let proposal: Proposal | null = null;
  export let request: AgentRequest | null = null;
  /** A terminal of this session that waits for the person. */
  export let terminal: TerminalInfo | null = null;
  export let askerTitle = "";
  export let agentName = "";
  let rawOpen = false;
  $: if (!approval) rawOpen = false;
  export let folder = "";
  export let provider = "";

  const dispatch = createEventDispatcher<{
    voted: { key: string };
    answered: { key: string; session?: string; text?: string };
    proposal: { session: string };
    reviseProposal: void;
    edited: { text: string; quotes: Quote[] };
    forked: void;
    startDraft: void;
    removeDraft: void;
    retry: void;
    compact: void;
    reply: { text: string };
    openSession: { id: string };
    rewind: { nth: number; text: string; quotes: Quote[] };
    pickModel: void;
    showTerminal: { id: string };
  }>();

  /** Every session, so a step that names one by id can show its title. */
  export let sessions: SessionMeta[] = [];
  provideSessionLinks({
    open: (id) => dispatch("openSession", { id }),
    title: (id) => sessions.find((s) => s.id === id)?.title ?? "",
  });

  // The board is a parameter so the template re-runs this when limits arrive.
  function resetLine(p: string, all: ProviderStatus[]): string {
    const windows = all.find((b) => b.provider === p)?.usage ?? [];
    const now = Date.now() / 1000;
    const spent = windows.filter((w) => w.used_percent >= 100 && (w.resets_at ?? 0) > now);
    const pick = (spent.length ? spent : [...windows].sort((a, b) => b.used_percent - a.used_percent).slice(0, 1)).filter((w) => w.resets_at && w.resets_at > now);
    const at = Math.min(...pick.map((w) => w.resets_at ?? Infinity));
    if (!Number.isFinite(at)) return "";
    const mins = Math.round((at - now) / 60);
    const when = new Date(at * 1000);
    const clock = when.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    const day = when.toDateString() === new Date().toDateString() ? "" : ` ${when.toLocaleDateString([], { weekday: "short" })}`;
    return mins < 60 ? `Resets in ${Math.max(1, mins)} min.` : `Resets at ${clock}${day}.`;
  }

  const ERROR_WORDS: Record<string, string> = {
    auth: "Not signed in",
    rate_limit: "Usage limit reached",
    overloaded: "The service is overloaded",
    context_overflow: "The conversation is too long",
    bad_request: "The request didn't go through",
    process: "The agent's program stopped",
    session_lost: "The agent lost this conversation",
    unknown: "The turn failed",
  };
  const RETRYABLE = new Set(["rate_limit", "overloaded", "process", "session_lost", "unknown"]);
  function shortErr(message: string): string {
    const cut = message.search(/\s*\{[\s"]*"errorName"|\s*\{"errorName"|\s*\{"code"/);
    if (cut > 0) return `${message.slice(0, cut).trimEnd()}…`;
    return message.length > 400 ? `${message.slice(0, 400).trimEnd()}…` : message;
  }

  const IMAGE = /\.(png|jpe?g|gif|webp|bmp|svg|avif)$/i;
  const spring = { duration: SLIDE, easing: easeOut };

  let copied = "";
  let saved = "";
  const imageCache = new Map<string, Promise<string | null>>();

  // The thread before the last turn is built once per read of the store;
  // the last turn, with what is arriving live, is built again as it grows.
  // Keys are event indexes, so a live block keeps its key once saved.
  let headFor: ChatEvent[] | null = null;
  let headTurns: Turn[] = [];
  let headCut = -1;
  $: cut = lastTurnStart(events);
  $: if (events !== headFor) {
    // A new read with the same earlier turns (the same event objects, see
    // sameEvents) keeps them as they were built.
    if (!headFor || headFor.length < cut || headCut !== cut || events.slice(0, cut).some((e, i) => e !== headFor?.[i])) {
      headTurns = buildTurns(events.slice(0, cut), 0);
    }
    headFor = events;
    headCut = cut;
  }
  $: tailTurns = buildTurns(liveEvents.length ? [...events.slice(cut), ...liveEvents] : events.slice(cut), cut);
  $: turns = [...headTurns, ...tailTurns];

  // Large sessions render the recent turns first so switching stays instant.
  const WINDOW = 40;
  let visibleTurns = WINDOW;
  let prevSession = "";
  $: if (session !== prevSession) {
    prevSession = session;
    visibleTurns = WINDOW;
  }
  $: firstShown = Math.max(0, turns.length - visibleTurns);

  /** One mark per message you sent, for the dot column beside the thread:
   *  its first line, amber while the agent waits on you after it, red when
   *  that turn failed. Read with bind:marks. */
  export let marks: { key: string; label: string; tone: "" | "wait" | "bad" }[] = [];
  const mine = (x: { session?: string } | null) => !!x && (!x.session || x.session === session);
  $: waitsOnYou = !!proposal || mine(question) || mine(approval) || mine(request) || !!terminal;
  // Turns are built again with each streamed frame; the marks hardly ever
  // change, and a new list would make the dot column re-measure the thread.
  $: marks = sameMarks(
    marks,
    turns.flatMap((t, i) => {
      if (!t.user) return [];
      const line = stripMarker(t.user.text).trim().split("\n")[0].trim();
      const label = line.length > 80 ? `${line.slice(0, 79)}…` : line || "Your message";
      const tone = t.blocks.some((b) => b.kind === "error") ? "bad" : waitsOnYou && i === turns.length - 1 ? "wait" : "";
      return [{ key: t.key, label, tone } as (typeof marks)[number]];
    }),
  );
  // A thread just added is handed back "none yet" once, before its first marks arrive.
  function sameMarks(prev: typeof marks | undefined, next: typeof marks): typeof marks {
    const same = !!prev && prev.length === next.length && next.every((m, i) => m.key === prev[i].key && m.label === prev[i].label && m.tone === prev[i].tone);
    return same ? prev : next;
  }

  let col: HTMLElement | null = null;

  // A place counts as settled once it held for this many frames.
  const SETTLED = 12;
  const SETTLE_MS = 800;
  /** The paragraphs, lists and formulas of one turn. */
  const blocksOf = (turn: Element) => turn.querySelectorAll<HTMLElement>(".msg > *");
  const opening = (el: Element) => (el.textContent ?? "").slice(0, 60);

  /** Where the reader is: the first turn still in view at the top of
   *  `scroller`, and how far down into it the view starts. Inside a turn,
   *  the paragraph there too: those above it only have a guessed height
   *  until they are drawn, so a rebuilt turn is not as tall as it was. */
  export function placeOf(scroller: HTMLElement): Place | null {
    const top = scroller.getBoundingClientRect().top;
    for (const el of col?.querySelectorAll<HTMLElement>("[data-turn]") ?? []) {
      const r = el.getBoundingClientRect();
      if (r.bottom <= top || !el.dataset.turn) continue;
      const place: Place = { key: el.dataset.turn, offset: top - r.top };
      const blocks = blocksOf(el);
      for (let i = 0; i < blocks.length; i++) {
        const b = blocks[i].getBoundingClientRect();
        if (b.bottom <= top) continue;
        place.block = { at: i, opening: opening(blocks[i]), offset: top - b.top };
        break;
      }
      return place;
    }
    return null;
  }

  /** Back to a place from placeOf, first showing earlier turns if it is
   *  among them. Held there until what is around it has its real height,
   *  or the reader scrolls; `yields`, also until anything else scrolls. */
  export async function restore(scroller: HTMLElement, place: Place, yields = false) {
    const at = turns.findIndex((t) => t.key === place.key);
    if (at < 0) return;
    if (at < firstShown) visibleTurns = turns.length - at;
    await tick();
    /** Puts it back; false when it was there already. */
    const put = () => {
      const el = col?.querySelector<HTMLElement>(`[data-turn="${CSS.escape(place.key)}"]`);
      if (!el) return false;
      // The same paragraph, unless the turn was rebuilt in another shape.
      const block = place.block && blocksOf(el)[place.block.at];
      const [to, offset] = block && place.block && opening(block) === place.block.opening ? [block, place.block.offset] : [el, place.offset];
      const off = to.getBoundingClientRect().top - scroller.getBoundingClientRect().top + offset;
      if (Math.abs(off) < 1) return false;
      const was = scroller.scrollTop;
      scroller.scrollTop += off;
      return scroller.scrollTop !== was;
    };
    let taken = false;
    const take = () => (taken = true);
    const REACHES = ["wheel", "pointerdown", "keydown"] as const;
    for (const e of REACHES) addEventListener(e, take, { capture: true, passive: true });
    put();
    let was = scroller.scrollTop;
    const moved = () => yields && Math.abs(scroller.scrollTop - was) > 1;
    // Heights found while a frame is laid out are made up for before it is painted.
    const ro = new ResizeObserver(() => {
      if (taken || moved()) return;
      put();
      was = scroller.scrollTop;
    });
    if (col) ro.observe(col);
    const until = performance.now() + SETTLE_MS;
    for (let still = 0; still < SETTLED && performance.now() < until; ) {
      await new Promise((r) => requestAnimationFrame(() => r(null)));
      if (taken || !scroller.isConnected) break;
      if (moved()) break;
      still = put() ? 0 : still + 1;
      was = scroller.scrollTop;
    }
    ro.disconnect();
    for (const e of REACHES) removeEventListener(e, take, { capture: true });
  }
  /** Scrolls the turn with this key to the top, first showing earlier turns if it is among them. */
  export async function jumpTo(key: string) {
    const at = turns.findIndex((t) => t.key === key);
    if (at < 0) return;
    const revealed = at < firstShown;
    if (revealed) {
      visibleTurns = turns.length - at;
      await tick();
    }
    const find = () => col?.querySelector<HTMLElement>(`[data-mark="${CSS.escape(key)}"]`);
    const el = find();
    if (!el) return;
    // A near message glides there; a far one, or one just shown, is put there at once.
    const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    const far = Math.abs(el.getBoundingClientRect().top) > window.innerHeight * 1.5;
    el.scrollIntoView({ behavior: reduced || far || revealed ? "auto" : "smooth", block: "start" });
    if (revealed) {
      // The turns just shown lay out over the next frames: settle on the message again.
      for (let i = 0; i < 3; i++) await new Promise((r) => requestAnimationFrame(() => r(null)));
      find()?.scrollIntoView({ behavior: "auto", block: "start" });
    }
  }
  $: shownTurns = firstShown > 0 ? turns.slice(firstShown) : turns;

  $: liveTurn = streaming && turns.length ? turns[turns.length - 1] : null;
  /** The running turn shows nothing at work: say it is thinking. */
  $: waiting = !!liveTurn && !atWork(liveTurn.blocks[liveTurn.blocks.length - 1]);
  function atWork(b: Block | undefined): boolean {
    if (!b) return false;
    if (b.kind === "run") return atWork(b.blocks[b.blocks.length - 1]);
    return b.kind === "text" || b.kind === "thinking" || (b.kind === "group" && b.items.some((i) => i.running));
  }
  /** The turn last sent or run in view. It has room under it, so the reply
   *  fills empty space instead of pushing the view along, and its work stays
   *  as it was drawn until the next message: folding it when the turn ends
   *  would move the answer someone is reading. */
  let freshKey = "";
  $: last = turns[turns.length - 1];
  $: if (last && (last === liveTurn || (last.user && !last.blocks.length))) freshKey = last.key;

  // Live words are drawn again as saved ones when the agent goes on to
  // something else or ends. What is out of view then has a guessed height
  // until it is drawn, so the place is taken before and put back after.
  let liveText = "";
  $: {
    const b = liveTurn?.blocks[liveTurn.blocks.length - 1];
    const now = b?.kind === "text" ? b.key : "";
    if (liveText && now !== liveText) keepStill();
    liveText = now;
  }
  function keepStill() {
    const scroller = col?.parentElement;
    const place = scroller && placeOf(scroller);
    if (scroller && place) void restore(scroller, place, true);
  }
  // Takes the live turn as an argument so the template re-runs it when the turn ends.
  const isLive = (t: Turn, i: number, now: Turn | null) => t === now && i === t.blocks.length - 1;

  /** Pictures a turn's steps made that its words don't show: they stand
   *  under the turn, so nothing above moves when one is put in the text. */
  function unplaced(t: Turn): string[] {
    const made = picturesIn(t.blocks.flatMap((b) => (b.kind === "run" ? b.blocks.flatMap((p) => (p.kind === "group" ? p.items.map((i) => i.output ?? "") : [])) : [])));
    if (!made.length) return made;
    const placed = new Set(t.blocks.flatMap((b) => (b.kind === "text" ? picturesWritten(b.text) : [])));
    return made.filter((p) => !placed.has(samePath(p)));
  }

  $: newest = (() => {
    const m = new Map<string, number>();
    for (const t of turns) for (const b of t.blocks) if (b.kind === "artifact") m.set(b.id, Math.max(m.get(b.id) ?? 0, b.version ?? 1));
    return m;
  })();
  $: userNth = (() => {
    const m = new Map<string, number>();
    let n = 0;
    events.forEach((e, i) => {
      if (e.kind === "user") m.set(`e${i}`, n++);
    });
    return m;
  })();
  $: lastBlocks = turns.length ? turns[turns.length - 1].blocks : [];
  $: offer = (() => {
    for (let i = lastBlocks.length - 1; i >= 0; i--) {
      const b = lastBlocks[i];
      if (b.kind === "widget" && b.fence === "parzi-replies") return b;
    }
    return null;
  })();
  $: lastError = lastBlocks.length && lastBlocks[lastBlocks.length - 1].kind === "error" ? lastBlocks[lastBlocks.length - 1].key : undefined;
  $: fix = provider ? nextStep($board.find((b) => b.provider === provider)) : null;
  $: fixWait = provider ? $setupWaits.get(provider) : undefined;

  // The reply being written: only the block being written is rendered again
  // each frame; the page patches just the blocks that changed (htmlBlocks).
  $: liveTail = liveTurn?.blocks[liveTurn.blocks.length - 1];
  $: liveSegs = liveTail?.kind === "text" ? splitSegments(liveTail.text, false) : [];
  $: tailIdx = liveSegs.map((s) => s.kind).lastIndexOf("md");
  $: liveBlockHtml = tailIdx >= 0 ? liveHtml(String(liveSegs[tailIdx].body), $richReady) : [];

  function attachedImages(text: string): string[] {
    const m = /\[attached: ([^\]]+)\]/.exec(text);
    return m ? m[1].split(",").map((s) => s.trim()).filter((s) => IMAGE.test(s)) : [];
  }

  function stripMarker(text: string): string {
    return text
      .replace(/\n?\[attached: [^\]]+\]/, "")
      .replace(/\n*<side-task[^>]*>[\s\S]*?<\/side-task>\n*/, "")
      .trimEnd();
  }

  function imageUrl(name: string): Promise<string | null> {
    const key = `${folder}\n${name}`;
    let p = imageCache.get(key);
    if (!p) {
      p = api.readImageDataUrl(name, folder).catch(() => null);
      imageCache.set(key, p);
    }
    return p;
  }

  function copy(text: string, key: string) {
    navigator.clipboard.writeText(text).then(() => {
      copied = key;
      setTimeout(() => (copied = copied === key ? "" : copied), 1200);
    }, (e) => toast(`Couldn't copy: ${e}`, true));
  }

  async function save(text: string, key: string) {
    if (saved) return;
    try {
      const note = await api.saveAnswer(text);
      saved = key;
      setTimeout(() => (saved = saved === key ? "" : saved), 1600);
      toast(`Saved to projects as ${note.title || note.path}`);
    } catch (e) {
      toastError(e);
    }
  }

  async function vote(allow: boolean) {
    if (!approval) return;
    const { key, session } = approval;
    try {
      await api.approveTool(key, session, allow);
    } catch (e) {
      toastError(e);
    } finally {
      dispatch("voted", { key });
    }
  }

  async function respond(answer: string) {
    if (!question || !answer.trim()) return;
    const { key, session } = question;
    try {
      await api.answerQuestion(key, session, answer.trim());
    } catch (e) {
      toastError(e);
    } finally {
      dispatch("answered", { key, session, text: answer.trim() });
    }
  }

  let replyText = "";

  async function reply(text: string) {
    if (!request) return;
    const { key, session } = request;
    replyText = "";
    try {
      await api.answerQuestion(key, session, text.trim());
    } catch (e) {
      toastError(e);
    } finally {
      dispatch("answered", { key });
    }
  }

  async function chooseFile() {
    const picture = request?.kind === "image";
    try {
      const path = await open({
        multiple: false,
        directory: false,
        defaultPath: folder || undefined,
        filters: picture ? [{ name: "Pictures", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"] }] : undefined,
      });
      if (typeof path === "string" && path) await reply(path);
    } catch (e) {
      toastError(e);
    }
  }

  async function onClick(e: MouseEvent) {
    const el = e.target as HTMLElement;
    if (el instanceof HTMLImageElement && el.closest(".sent, .msg") && !el.closest("a")) {
      viewImage(el.currentSrc || el.src, el.alt);
      return;
    }
    if (await handleLinkClick(e, folder)) return;
    codeBlockClick(el);
  }
</script>

<!-- svelte-ignore a11y-click-events-have-key-events a11y-no-static-element-interactions -->
<div class="thread-col" bind:this={col} on:click={onClick}>
  {#if draft}
    <DraftCard title={draft.title} brief={draft.brief} starting={draftStarting} on:start={() => dispatch("startDraft")} on:remove={() => dispatch("removeDraft")} />
  {/if}
  {#if firstShown > 0}
    <button class="earlier" on:click={() => (visibleTurns += WINDOW)}>
      Show earlier messages
    </button>
  {/if}
  {#each shownTurns as turn (turn.key)}
    {@const reply = turn === liveTurn ? null : replyOf(turn)}
    {@const folded = turn.key === freshKey ? null : foldTurn(turn)}
    <div class="turn" class:room={turn.key === freshKey && turn === last} data-turn={turn.key} data-mark={turn.user ? turn.key : undefined}>
      {#if turn.user}
        {@const u = turn.user}
        {@const images = attachedImages(u.text)}
        {@const asked = splitQuoted(stripMarker(u.text))}
        {@const said = splitQuotes(asked.text)}
        <div class="row user">
          {#if asked.quotes.length}
            <div class="quoted">
              {#each asked.quotes as q, i (i)}<QuoteCard quote={q} />{/each}
            </div>
          {/if}
          <div class="user-line">
            {#if when(u.at)}<span class="when">{when(u.at)}</span>{/if}
            {#if said.text}
              <button class="copy" use:tooltip={"Copy"} on:click={() => copy(said.text, u.key)}>
                <Icon name={copied === u.key ? "check" : "copy"} />
              </button>
            {/if}
            <button class="copy" use:tooltip={"Edit in composer"} on:click={() => dispatch("edited", { text: said.text, quotes: asked.quotes })}>
              <Icon name="pencil" />
            </button>
            {#if userNth.has(u.key)}
              <button
                class="copy"
                use:tooltip={"Rewind: go on from before this message"}
                on:click={() => dispatch("rewind", { nth: userNth.get(u.key) ?? 0, text: said.text, quotes: asked.quotes })}
              >
                <Icon name="rewind" />
              </button>
            {/if}
            {#if said.text}
              <div class="bubble msg">{@html mdHtml(said.text, $richReady)}</div>
            {:else}
              <div class="quotes">{#each said.titles as t, i (i)}<span class="quote"><Icon name="plan" size={12} /><span class="q-name">{t}</span></span>{/each}</div>
            {/if}
          </div>
          {#if said.text && said.titles.length}
            <div class="quotes">{#each said.titles as t, i (i)}<span class="quote"><Icon name="plan" size={12} /><span class="q-name">{t}</span></span>{/each}</div>
          {/if}
          {#if images.length}
            <div class="sent">
              {#each images as name}
                {#await imageUrl(name) then url}
                  {#if url}<img src={url} alt={name} title={name} />{/if}
                {/await}
              {/each}
            </div>
          {/if}
        </div>
      {/if}
      {#if folded}
        <div class="work">
          <WorkedTurn blocks={folded.work} line={workedLine(turn)} {session} {folder} />
        </div>
      {/if}
      {#each folded ? folded.rest : turn.blocks as b, i (b.key)}
        {#if b.kind === "text"}
          <div class="row">
            <div class="body">
              {#if isLive(turn, i, liveTurn)}
                <!-- Laid out exactly as the saved reply that follows it, so the end of the turn moves nothing. -->
                {#each liveSegs as seg, n}
                  {#if seg.kind === "md" && n === tailIdx}
                    <div class="msg" use:htmlBlocks={liveBlockHtml} use:replyPictures={{ session, folder, block: b.key, html: liveBlockHtml }}></div>
                  {:else if seg.kind === "md"}
                    {@const html = replyHtml(seg.body, $richReady)}
                    <div class="msg" use:replyPictures={{ session, folder, block: b.key, html }}>{@html html}</div>
                  {:else if seg.kind === "widget"}
                    <Widget data={seg.body} />
                  {:else if seg.kind === "artifact"}
                    <ArtifactCard data={seg.body} inline />
                  {:else if seg.kind === "viz"}
                    <Viz spec={seg.body} />
                  {/if}
                {/each}
              {:else}
                <Said text={b.text} {session} {folder} block={b.key} at={b.at} />
              {/if}
            </div>
            {#if reply === b}
              <div class="actions">
                {#if when(b.at)}<span class="when">{when(b.at)}</span>{/if}
                <button class="copy" use:tooltip={"Copy"} on:click={() => copy(b.text, b.key)}>
                  <Icon name={copied === b.key ? "check" : "copy"} />
                </button>
                <button class="copy" use:tooltip={"Save to projects"} on:click={() => save(b.text, b.key)}>
                  <Icon name={saved === b.key ? "check" : "project"} />
                </button>
                <button class="copy" use:tooltip={"Fork: go on in a copy of this thread"} on:click={() => dispatch("forked")}>
                  <Icon name="fork" />
                </button>
                {#if !folded && workedLine(turn)}<span class="when">{workedLine(turn)}</span>{/if}
              </div>
            {/if}
          </div>
        {:else if b.kind === "run"}
          <div class="work">
            <RunBlock blocks={b.blocks} live={isLive(turn, i, liveTurn)} waiting={waiting && isLive(turn, i, liveTurn)} {session} />
          </div>
        {:else if b.kind === "stop"}
          <div class="work stopped">{workedLine(turn) || "Stopped"}</div>
        {:else if b.kind === "error"}
          {@const reset = b.class === "rate_limit" ? resetLine(provider, $board) : ""}
          <div class="turn-error" role="alert" use:tooltip={shortErr(b.message)}>
            <span class="err-dot" aria-hidden="true" />
            <span class="err-class">{ERROR_WORDS[b.class] ?? ERROR_WORDS.unknown}</span>
            <span class="err-msg">{reset ? reset.replace(/\.$/, "") : shortErr(b.message)}</span>
            {#if b.key === lastError && !streaming}
              {#if fixWait}
                <span class="err-msg">{fixWait.note}</span>
              {:else if fix}
                <button class="btn sm" on:click={() => fix?.run(provider)}>{fix.label}</button>
              {:else if b.class === "context_overflow"}
                <button class="btn sm" on:click={() => dispatch("compact")}>Compact</button>
              {:else if b.class === "rate_limit"}
                <button class="btn sm primary" on:click={() => dispatch("pickModel")}>Switch model</button>
                <button class="btn sm" on:click={() => dispatch("retry")}>Try again</button>
              {:else if RETRYABLE.has(b.class)}
                <button class="btn sm" on:click={() => dispatch("retry")}>Try again</button>
              {/if}
            {/if}
          </div>
        {:else if b.kind === "widget"}
          {#if b.fence === "parzi-widget"}
            <Widget data={b.payload} />
          {:else if b.fence === "viz"}
            <Viz spec={b.payload} />
          {:else if b.fence !== "parzi-replies"}
            <div class="msg">{@html mdHtml(fenced(JSON.stringify(b.payload, null, 2), b.fence), $richReady)}</div>
          {/if}
        {:else if b.kind === "artifact"}
          {#if (b.version ?? 1) >= (newest.get(b.id) ?? 0)}
            {#key b.version}
              <ArtifactCard data={b.payload} fallbackId={b.id} fallbackTitle={b.title} fallbackKind={b.artifact_kind} inline />
            {/key}
          {/if}
        {/if}
      {/each}
      {#if turn === liveTurn && waiting && turn.blocks[turn.blocks.length - 1]?.kind !== "run"}
        <div class="work waiting"><span class="shine">Thinking</span></div>
      {/if}
      {#if !folded}
        <ToolPictures {session} paths={unplaced(turn)} />
      {/if}
    </div>
  {/each}

  {#if !streaming && offer}
    <ReplyButtons payload={offer.payload} on:reply={(e) => dispatch("reply", e.detail)} />
  {/if}
  <slot />

  {#if approval}
    {@const call = approval.call}
    {@const who = approval.session === session ? agentName || "The agent" : askerTitle || "Another session"}
    <div class="approval" role="group" aria-label="Approval" transition:fade={spring}>
      <div class="ask-line">
        <span class="who">{who}</span> wants to {call.action || (call.label ? call.label.charAt(0).toLowerCase() + call.label.slice(1) : `use ${call.name}`)}
      </div>
      {#if call.detail}
        <div class="ask-detail" class:mono={call.detail_kind === "command" || call.detail_kind === "paths"}>{call.detail}</div>
      {/if}
      {#if call.note}<div class="ask-note">{call.note}</div>{/if}
      {#if rawOpen}
        <pre class="ask-raw">{call.name} {JSON.stringify(call.args, null, 2)?.slice(0, 2000)}</pre>
      {/if}
      <div class="approval-actions">
        <button class="btn primary" on:click={() => vote(true)}>Allow</button>
        <button class="btn" on:click={() => vote(false)}>Deny</button>
        <button class="raw-toggle" aria-expanded={rawOpen} on:click={() => (rawOpen = !rawOpen)}>{rawOpen ? "Hide details" : "Details"}</button>
      </div>
    </div>
  {/if}

  {#if terminal}
    {@const at = terminal}
    <div class="approval" role="group" aria-label="Terminal waiting for you" transition:fade={spring}>
      <div class="ask-line"><span class="who">{agentName || "The agent"}</span> needs you in the terminal</div>
      {#if at.reason}<div>{at.reason}</div>{/if}
      {#if at.waiting}<div class="ask-detail mono">{at.waiting}</div>{/if}
      <div class="approval-actions">
        <button class="btn primary" on:click={() => dispatch("showTerminal", { id: at.id })}>Go to terminal</button>
      </div>
    </div>
  {/if}

  {#if question}
    <div transition:fade={spring}>
      <QuestionCard {question} on:answer={(e) => respond(e.detail.text)} />
    </div>
  {:else if proposal}
    <!-- A proposed plan waits on the session, not on a tool call: the
         window answers it and sends the answer as the next message. -->
    <div transition:fade={spring}>
      <QuestionCard {proposal} on:accept={() => dispatch("proposal", { session })} on:revise={() => dispatch("reviseProposal")} />
    </div>
  {/if}

  {#if request}
    {@const wantsFile = request.kind === "file" || request.kind === "image"}
    <div class="approval ask" transition:fade={spring}>
      {#if askerTitle}<div class="ask-from">{askerTitle} {request.kind === "file" ? "needs a file" : request.kind === "image" ? "needs a picture" : "needs something from you"}</div>{/if}
      <div class="ask-q">{request.request}</div>
      <div class="ask-free">
        <input
          aria-label="Reply"
          placeholder={wantsFile ? "Paste a path… (Enter sends)" : "Type your reply… (Enter sends)"}
          bind:value={replyText}
          on:keydown={(e) => {
            if (e.key === "Enter" && replyText.trim()) reply(replyText);
          }}
        />
        {#if wantsFile}<button class="btn" on:click={chooseFile}>Choose file</button>{/if}
        <button class="btn primary" disabled={!replyText.trim()} on:click={() => reply(replyText)}>Send</button>
        <button class="btn quiet" on:click={() => reply("")}>Decline</button>
      </div>
    </div>
  {/if}
</div>

<style>
  /* Room to read: blocks in a turn sit 16px apart, and each of the
     person's messages opens a new turn with a clear break above it. */
  .thread-col {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 4);
    width: 100%;
    max-width: calc(var(--read) + 48px);
    margin: 0 auto;
    padding: var(--head, calc(var(--space) * 8)) calc(var(--space) * 6) calc(var(--space) * 2);
  }
  .row {
    display: flex;
    flex-direction: column;
  }
  .row.user {
    align-items: flex-end;
  }
  /* A turn: the person's message, then what the agent said and did, in
     order. Work in a row (thinking, groups of steps) sits close together. */
  .turn {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    min-width: 0;
    scroll-margin-top: calc(var(--space) * 6);
    /* Turns out of view are not laid out or painted, so a long thread
       costs a streaming reply nothing. The clip margin leaves room for a
       wide table that reaches past the column. */
    content-visibility: auto;
    contain-intrinsic-size: auto 400px;
    overflow-clip-margin: 240px;
  }
  /* The latest message sits at the top of the view with room for the reply
     under it. Both are laid over the page, not in it, so cards that follow
     the turn stay right below it. A message taller than the view still gets
     half a view under its last line. 100cqh leaves out the scroll box's own
     foot, which is put back here. */
  .turn.room {
    position: relative;
    content-visibility: visible;
  }
  .turn.room::before,
  .turn.room > .row.user::after {
    content: "";
    position: absolute;
    left: 0;
    width: 1px;
    pointer-events: none;
  }
  .turn.room::before {
    top: 0;
    height: calc(100cqh + var(--foot) - var(--head, var(--space) * 6));
  }
  .turn.room > .row.user {
    position: relative;
  }
  .turn.room > .row.user::after {
    top: 100%;
    height: calc(50cqh + var(--foot));
  }
  .turn + .turn {
    margin-top: calc(var(--space) * 4);
  }
  .turn > .work + .work {
    margin-top: calc(var(--space) * -2);
  }
  .work {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    min-width: 0;
  }
  .stopped,
  .waiting {
    min-height: var(--h);
    justify-content: center;
    font-size: var(--fs-md);
    color: var(--muted);
  }
  .user-line {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: calc(var(--space) * 2);
    max-width: 85%;
  }
  .bubble {
    min-width: 0;
    max-width: 100%;
    padding: calc(var(--space) * 4);
    background: var(--fill);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
    color: var(--text);
    font-size: var(--fs-base);
    line-height: 1.5;
    overflow-wrap: break-word;
  }
  .bubble:has(p + p, pre, ul, ol, blockquote) {
    border-radius: var(--radius);
  }
  .bubble :global(h1),
  .bubble :global(h2),
  .bubble :global(h3) {
    margin: 0.5em 0 0.3em;
    font-size: var(--fs-base);
  }
  .bubble :global(ul),
  .bubble :global(ol) {
    margin: 0.4em 0;
    padding-left: calc(var(--space) * 6);
  }

  /* Passages a side chat message asked about, over it. */
  .quoted {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    width: min(85%, 520px);
    margin-bottom: calc(var(--space) * 2);
  }
  .quotes {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: calc(var(--space) * 2);
    min-width: 0;
    max-width: 85%;
  }
  .user-line .quotes {
    max-width: none;
  }
  .row.user > .quotes {
    margin-top: calc(var(--space) * 2);
  }
  .quote {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-width: 0;
    max-width: 280px;
    height: 26px;
    padding: 0 calc(var(--space) * 3);
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: var(--hover);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .q-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }
  .sent {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: calc(var(--space) * 2);
    margin-top: calc(var(--space) * 2);
  }

  .sent img {
    cursor: zoom-in;
    height: 88px;
    width: auto;
    min-width: 88px;
    max-width: 200px;
    object-fit: cover;
    border: 1px solid transparent;
    border-radius: var(--radius);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    color: var(--text);
  }
  .actions {
    height: var(--h-sm);
    margin-left: calc(var(--space) * -1);
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
  }
  .copy {
    width: 24px;
    height: var(--h-sm);
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
    transition: opacity var(--dur) ease;
  }
  .row:hover .copy,
  .row:focus-within .copy {
    opacity: 1;
  }
  .when {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--faint);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    opacity: 0;
    transition: opacity var(--dur) ease;
    cursor: default;
  }
  .row:hover .when,
  .row:focus-within .when {
    opacity: 1;
  }
  .copy:hover {
    background: var(--hover);
    color: var(--text);
  }
  /* A failed turn is one line: what went wrong, why in short, and the
     button that goes on. The whole message is in its tooltip. */
  .turn-error {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-width: 0;
    min-height: var(--h-sm);
    font-size: var(--fs-sm);
  }
  .err-dot {
    width: 6px;
    height: 6px;
    flex: none;
    border-radius: 50%;
    background: var(--bad);
  }
  .err-class {
    flex: none;
    font-weight: 500;
  }
  .err-msg {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .turn-error .btn.sm {
    flex: none;
    align-self: auto;
  }

  .approval {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 3);
    padding: calc(var(--space) * 3) calc(var(--space) * 4);
    background: var(--fill);
    border: 1px solid transparent;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
    font-size: var(--fs-md);
    color: var(--text);
  }
  .ask-line {
    color: var(--muted);
  }
  .ask-line .who {
    color: var(--text);
    font-weight: 500;
  }
  .ask-detail {
    max-height: 7.5em;
    padding: calc(var(--space) * 2) calc(var(--space) * 3);
    overflow: auto;
    background: var(--fill);
    border-radius: var(--radius);
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    line-height: 1.5;
  }
  .ask-detail.mono {
    font-family: var(--mono);
    font-size: var(--fs-sm);
  }
  .ask-note {
    font-size: var(--fs-sm);
    color: var(--warn-text);
  }
  .ask-raw {
    max-height: 160px;
    margin: 0;
    padding: calc(var(--space) * 2) calc(var(--space) * 3);
    overflow: auto;
    background: var(--fill);
    border-radius: var(--radius);
    font-family: var(--mono);
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .approval-actions {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
  }
  .raw-toggle {
    margin-left: auto;
    padding: var(--space) calc(var(--space) * 2);
    background: none;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .raw-toggle:hover {
    color: var(--text);
  }
  .ask-q {
    font-weight: 600;
  }
  .ask-from {
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .ask-free {
    display: flex;
    gap: calc(var(--space) * 2);
  }
  .ask-free input {
    flex: 1;
    min-width: 0;
    padding: calc(var(--space) * 2) calc(var(--space) * 3);
    background: var(--fill);
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-md);
    outline: none;
  }
  .ask-free input:focus {
    background: var(--selected);
  }
  .ask-free .btn {
    flex: none;
  }
  .btn.quiet {
    background: none;
    border-color: transparent;
    color: var(--muted);
  }
  .btn.quiet:hover:not(:disabled) {
    background: var(--hover);
    border-color: transparent;
    color: var(--text);
  }
  .earlier {
    align-self: center;
    margin: calc(var(--space) * 2) 0;
    padding: var(--space) calc(var(--space) * 3);
    background: var(--fill);
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .earlier:hover {
    color: var(--text);
    background: var(--fill-hover);
  }
</style>
