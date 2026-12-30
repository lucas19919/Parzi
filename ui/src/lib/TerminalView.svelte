<script lang="ts">
  import { onMount } from "svelte";
  import type { Terminal, ITheme } from "@xterm/xterm";
  import { api, terminal } from "./api";
  import { isAppKey, stateOf, type TerminalInfo } from "./terminalRules";
  import { focusOn, followOutput } from "./terminals";
  import { toastError } from "./toast";

  /** One terminal: what it shows, and the keys typed into it. A command an
   *  agent or Parzi opened has a line above it saying what it is for. */
  export let info: TerminalInfo;

  let host: HTMLDivElement;
  let term: Terminal | null = null;

  $: state = stateOf(info);
  $: own = info.kind === "shell" && info.running;
  $: if (term && $focusOn === info.id) takeFocus(term);
  $: if (term) term.options.disableStdin = !info.running;
  $: if (term) term.options.cursorBlink = info.running;

  function takeFocus(t: Terminal) {
    focusOn.set("");
    t.focus();
  }

  /** The theme as the plain hex colours a terminal takes: most of the names
   *  mix others, so they are read as painted. */
  function colours(): ITheme {
    const probe = document.createElement("i");
    host.append(probe);
    const css = getComputedStyle(probe);
    const pen = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    if (!pen) return {};
    const at = (name: string) => {
      probe.style.color = `var(${name})`;
      pen.fillStyle = css.color;
      pen.clearRect(0, 0, 1, 1);
      pen.fillRect(0, 0, 1, 1);
      const [r, g, b] = pen.getImageData(0, 0, 1, 1).data;
      return `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
    };
    const text = at("--text");
    const card = at("--card");
    const theme: ITheme = {
      foreground: text,
      // See-through, on whatever the pane is; its colour still decides
      // which text needs more contrast.
      background: `${card}00`,
      cursor: text,
      cursorAccent: card,
      selectionBackground: `${text}38`,
      red: at("--syn-var"),
      green: at("--syn-str"),
      yellow: at("--syn-type"),
      blue: at("--syn-fn"),
      magenta: at("--syn-kw"),
      cyan: at("--syn-meta"),
      brightBlack: at("--muted"),
    };
    probe.remove();
    return { ...theme, brightRed: theme.red, brightGreen: theme.green, brightYellow: theme.yellow, brightBlue: theme.blue, brightMagenta: theme.magenta, brightCyan: theme.cyan };
  }

  onMount(() => {
    let gone = false;
    let undo = () => {};
    void draw()
      .then((off) => (gone ? off() : (undo = off)))
      .catch(toastError);
    return () => {
      gone = true;
      undo();
    };
  });

  async function draw(): Promise<() => void> {
    const [{ Terminal }, { FitAddon }, { WebLinksAddon }] = await Promise.all([
      import("@xterm/xterm"),
      import("@xterm/addon-fit"),
      import("@xterm/addon-web-links"),
      import("@xterm/xterm/css/xterm.css"),
    ]);
    const css = getComputedStyle(host);
    const fontFamily = css.fontFamily;
    const fontSize = parseFloat(css.fontSize) || 12;
    await document.fonts?.load(`${fontSize}px ${fontFamily}`).catch(() => {});
    const open = (_: MouseEvent, url: string) => void api.openConfirmedUrl(url).catch(toastError);
    const t = new Terminal({
      allowTransparency: true,
      fontFamily,
      fontSize,
      fontWeightBold: 600,
      lineHeight: 1.25,
      scrollback: 5000,
      minimumContrastRatio: 4.5,
      theme: colours(),
      linkHandler: { activate: open },
      ...(navigator.userAgent.includes("Windows") ? { windowsPty: { backend: "conpty" as const } } : {}),
    });
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.loadAddon(new WebLinksAddon(open));
    t.open(host);

    // What it showed before is drawn again, and the terminal would answer
    // the questions in it a second time.
    let replaying = true;
    t.onData((text) => {
      if (!replaying) void terminal.write(info.id, text).catch(toastError);
    });
    t.attachCustomKeyEventHandler((e) => {
      if (isAppKey(e)) return false;
      if (e.type !== "keydown" || !e.ctrlKey || e.altKey || e.shiftKey) return true;
      const key = e.key.toLowerCase();
      // Left to the page, which pastes.
      if (key === "v") return false;
      if (key === "c" && t.hasSelection()) {
        void navigator.clipboard.writeText(t.getSelection()).catch(toastError);
        t.clearSelection();
        e.preventDefault();
        return false;
      }
      return true;
    });

    let size = "";
    const fitNow = () => {
      if (!host.offsetWidth || !host.offsetHeight) return;
      fit.fit();
      const now = `${t.rows}x${t.cols}`;
      if (now === size) return;
      size = now;
      void terminal.resize(info.id, t.rows, t.cols).catch(() => {});
    };
    fitNow();
    let timer = 0;
    const sizes = new ResizeObserver(() => {
      clearTimeout(timer);
      timer = window.setTimeout(fitNow, 60);
    });
    sizes.observe(host);
    const stopFollowing = followOutput(
      info.id,
      (data) => t.write(data),
      () => t.write("", () => (replaying = false)),
    );
    const recolour = () => requestAnimationFrame(() => (t.options.theme = colours()));
    document.addEventListener("parzi:theme", recolour);
    term = t;
    return () => {
      term = null;
      clearTimeout(timer);
      sizes.disconnect();
      stopFollowing();
      document.removeEventListener("parzi:theme", recolour);
      t.dispose();
    };
  }

  /** The program's keys end here; Parzi's go on to the window. */
  function onKey(e: KeyboardEvent) {
    if (!isAppKey(e)) e.stopPropagation();
  }

  function stop() {
    void terminal.stop(info.id).catch(toastError);
  }
</script>

<section class="terminal" aria-label={info.title}>
  {#if !own}
    <header>
      <div class="about">
        <p class="reason">{info.kind === "setup" ? `${info.title}. ${info.reason}` : info.reason || info.title}</p>
        <p class="state {state.tone}" role="status"><i aria-hidden="true" />{state.text}</p>
      </div>
      {#if info.running}<button class="btn sm" on:click={stop}>Stop</button>{/if}
    </header>
  {/if}
  <!-- Agents press what a person can in this window, but never type here:
       a command of theirs has to be approved first. -->
  <!-- svelte-ignore a11y-no-static-element-interactions -->
  <div class="screen" data-no-agent on:keydown={onKey}>
    <div class="host" bind:this={host} />
  </div>
  {#if info.kind === "ask"}
    <p class="note">The agent sees what this terminal shows. Passwords that stay hidden as you type are never shown to it.</p>
  {/if}
</section>

<style>
  .terminal {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    flex: none;
    display: flex;
    align-items: flex-start;
    gap: calc(var(--space) * 3);
    padding: calc(var(--space) * 3) calc(var(--space) * 4);
    border-bottom: 1px solid var(--edge);
  }
  .about {
    flex: 1;
    min-width: 0;
  }
  p {
    margin: 0;
  }
  .reason {
    font-size: var(--fs-md);
    font-weight: 500;
    line-height: var(--lh);
    overflow-wrap: anywhere;
  }
  .state {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    margin-top: var(--space);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .state i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--muted);
  }
  .state.wait {
    color: var(--accent);
  }
  .state.wait i {
    background: var(--accent);
  }
  .state.ok i {
    background: var(--ok);
  }
  .state.bad {
    color: var(--bad);
  }
  .state.bad i {
    background: var(--bad);
  }
  .screen {
    flex: 1;
    min-height: 0;
    padding: calc(var(--space) * 3) 0 calc(var(--space) * 2) calc(var(--space) * 4);
  }
  .host {
    height: 100%;
    font-family: var(--mono), monospace;
    font-size: var(--fs-sm);
  }
  /* xterm paints its own black there otherwise. */
  .host :global(.xterm-viewport),
  .host :global(.xterm-scrollable-element) {
    background-color: transparent !important;
  }
  .note {
    flex: none;
    padding: calc(var(--space) * 2) calc(var(--space) * 4) calc(var(--space) * 3);
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: var(--lh);
  }
</style>
