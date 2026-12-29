<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Omnibar from "../lib/Omnibar.svelte";
  import { api, brain, type SessionMeta } from "../lib/api";
  import { permissionFor } from "../lib/permission";
  import { board, ensureBoard } from "../lib/providerStore";
  import { ensureComposer, rememberModel } from "../lib/tabs";
  import { applyThemeCss } from "../lib/theme";

  /** Ask Parzi from anywhere (Win+Alt+Space by default): the composer alone,
   *  floating over whatever is on screen. Sending starts a session in the
   *  background; Parzi stays where it is and rings when the run is done. Escape, the shortcut again or a click
   *  elsewhere puts it away. */

  const comp = ensureComposer();
  let input = "";
  let permission = permissionFor("");
  let policy = "";
  let folder = "";
  let project: { slug: string; title: string; tokens: number } | null = null;
  let branch = "";
  let omnibar: Omnibar;
  let error = "";
  let sending = false;
  // A file or folder picker the composer opened takes focus away from this
  // window; that is not the person leaving.
  let picking = false;

  const close = () => void invoke("quick_close").catch(() => {});

  /** The folder of the session last worked on, leaving out throwaway scratch folders (as Home does). */
  function recentFolder(list: SessionMeta[]): string {
    const recent = list
      .filter((t) => t.cwd && !/scratch/i.test(t.cwd) && !t.parent_id)
      .reduce<SessionMeta | null>((a, t) => (!a || t.updated > a.updated ? t : a), null);
    return recent?.cwd ?? "";
  }

  /** Where the session will run, with its branch and project as Home shows them. */
  async function where(dir: string) {
    folder = dir;
    const [b, ctx] = await Promise.all([
      dir ? api.gitBranch(dir).catch(() => "") : "",
      dir ? brain.context(dir).catch(() => null) : null,
    ]);
    if (dir !== folder) return;
    branch = b;
    project = ctx?.project ? { slug: ctx.project.slug, title: ctx.project.title, tokens: ctx.tokens } : null;
  }

  async function send() {
    const prompt = input.trim();
    if ((!prompt && !comp.attachments.length) || sending) return;
    if (!comp.model) {
      error = "Pick a model first";
      omnibar?.openModels();
      return;
    }
    sending = true;
    error = "";
    try {
      const id = await api.sendMessage({
        sessionId: null,
        model: comp.model,
        prompt,
        cwd: folder,
        effort: comp.effort,
        attachments: comp.attachments,
        mode: permission,
        remote: false,
        worktree: comp.worktree,
      });
      rememberModel(comp.model, comp.effort);
      await invoke("quick_started", { id });
    } catch (e) {
      error = String(e);
      sending = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented) close();
  }

  function onPointerDown(e: PointerEvent) {
    const el = e.target as HTMLElement | null;
    if (el?.closest('[aria-label="Attach files"], .menu-pop, .pop')) picking = true;
    // The clear space around the card is part of this window: a click there is a click elsewhere.
    else if (el?.classList.contains("quick")) close();
  }

  onMount(() => {
    void api.getThemeCss().then(applyThemeCss).catch(() => {});
    void ensureBoard().catch((e) => (error = `Couldn't load the agents: ${e}`));
    void api
      .getConfig()
      .then((cfg) => {
        policy = cfg.lanes?.default_mode ?? "";
        permission = permissionFor(policy);
      })
      .catch(() => {});
    void api
      .listThreads()
      .then((list) => where(recentFolder(list)))
      .catch(() => {});
    void tick().then(() => omnibar?.focus());
    const win = getCurrentWindow();
    const unFocus = win.onFocusChanged(({ payload: focused }) => {
      if (focused) {
        picking = false;
        omnibar?.focus();
      } else if (!picking && !sending) close();
    });
    return () => void unFocus.then((f) => f()).catch(() => {});
  });
</script>

<svelte:window on:keydown={onKey} on:pointerdown|capture={onPointerDown} />

<main class="quick">
  <div class="card">
    <Omnibar
      bind:this={omnibar}
      bind:input
      bind:model={comp.model}
      bind:effort={comp.effort}
      bind:permission
      bind:attachments={comp.attachments}
      bind:worktree={comp.worktree}
      {policy}
      {folder}
      {project}
      {branch}
      board={$board}
      hint={error}
      on:send={() => void send()}
      on:folder={(e) => void where(e.detail.path)}
      on:project={(e) => e.detail.path && void where(e.detail.path)}
    />
  </div>
</main>

<style>
  /* The window is clear: only the card shows over the desktop, low in the
     window so the composer's menus have room to open above it. */
  .quick {
    height: 100%;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    padding: calc(var(--space) * 6);
    box-sizing: border-box;
  }
  /* Solid, not glass: the window never marks a wallpaper, so the theme's
     matte surfaces apply (theme.css), menus included. */
  .card {
    padding: calc(var(--space) * 3);
    background: var(--bg);
    border-radius: var(--radius);
    box-shadow: var(--shadow-float);
  }
</style>
