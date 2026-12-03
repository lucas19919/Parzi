<script lang="ts" context="module">
  import type { ArtifactDoc } from "./tabs";

  export const FILE_MIN = 220;
  export const FILE_MAX = 960;
  const MD = /\.(md|markdown)$/i;
  const IMAGE = /\.(png|jpe?g|gif|webp|bmp|svg|avif|ico)$/i;
  const ABSOLUTE = /^([a-zA-Z]:[\\/]|\/|\\\\)/;
  const LANG_BY_EXT: Record<string, string> = {
    rs: "rust", ts: "typescript", mts: "typescript", cts: "typescript", tsx: "tsx",
    js: "javascript", mjs: "javascript", cjs: "javascript", jsx: "jsx",
    svelte: "svelte", html: "html", htm: "html", xml: "xml", svg: "svg",
    css: "css", scss: "scss", py: "python", json: "json", jsonc: "jsonc",
    toml: "toml", ini: "ini", cfg: "ini", yaml: "yaml", yml: "yaml",
    sh: "bash", bash: "bash", zsh: "zsh", ps1: "powershell",
    sql: "sql", go: "go", c: "c", h: "c", cpp: "cpp", cc: "cpp", hpp: "cpp",
    diff: "diff", patch: "diff",
  };

  export function langFor(id: string): string {
    const leaf = id.split(/[\\/]/).pop() ?? "";
    const dot = leaf.lastIndexOf(".");
    if (dot <= 0) return "";
    return LANG_BY_EXT[leaf.slice(dot + 1).toLowerCase()] ?? "";
  }

  /** A file read from disk as a card document: markdown renders, images
   *  show, known code files syntax-highlight, the rest stays plain. */
  export function fileDoc(id: string, content: string): ArtifactDoc {
    const name = id.split(/[\\/]/).pop() || id;
    const md = MD.test(name);
    const language = md ? "" : langFor(name);
    const kind = md ? "markdown" : language === "diff" ? "diff" : language ? "code" : "text";
    return { id, title: md ? name.replace(MD, "") || name : name, kind, language: language || undefined, content, version: 1 };
  }

  export function isImagePath(id: string): boolean {
    return IMAGE.test(id.split(/[\\/]/).pop() || id);
  }

  export function imageDoc(id: string): ArtifactDoc {
    const name = id.split(/[\\/]/).pop() || id;
    return { id, title: name, kind: "image", content: id, version: 1 };
  }

  let brainRootPromise: Promise<string> | null = null;
  function getBrainRoot(): Promise<string> {
    if (!brainRootPromise) brainRootPromise = brain.dir().catch(() => "");
    return brainRootPromise;
  }

  const INLINE_IMG_MAX = 64;
  const inlineImgCache = new Map<string, string>();
  function cacheInlineImg(key: string, url: string) {
    inlineImgCache.delete(key);
    inlineImgCache.set(key, url);
    while (inlineImgCache.size > INLINE_IMG_MAX) {
      const oldest = inlineImgCache.keys().next().value;
      if (oldest) inlineImgCache.delete(oldest);
      else break;
    }
  }
</script>

<script lang="ts">
  import { createEventDispatcher, onDestroy, onMount, tick } from "svelte";
  import { cubicOut } from "svelte/easing";
  import Icon from "./Icon.svelte";
  import ResizeGrip from "./ResizeGrip.svelte";
  import { api, brain } from "./api";
  import { activeHeadingIndex, collectHeadings, scrollToHeading, type HeadingItem } from "./headings";
  import { joinPath, splitHref } from "./linkRules";
  import { saveFile } from "./saveFile";
  import { codeBlockClick, fenced, mdHtml, richReady } from "./md";
  import { handleLinkClick } from "./links";
  import { flushReaderScroll, loadReaderScroll, saveReaderScroll } from "./readerScroll";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";
  import { viewImage } from "./imageViewer";

  /** The side bar's second column: a file or note opened from the Files
   *  card, the thread or an agent, read at a width of its own beside the
   *  cards. Closing it folds the side bar back to one column. */
  export let doc: ArtifactDoc;
  export let folder = "";
  export let width = 420;
  /** Full screen over the thread (a pin or a link opened it): no grip, and
   *  the back arrow above closes it instead of its own button. */
  export let full = false;
  /** Optional `#heading` target when opened from a cross-file anchor link. */
  export let anchor: { hash: string; seq: number } | null = null;

  const dispatch = createEventDispatcher<{ close: void; resize: { width: number }; update: { id: string; content: string } }>();

  let copied = false;
  let docEl: HTMLElement | null = null;
  let mounted = false;
  let restoring = false;
  let appliedDocId = "";
  let appliedAnchorSeq = 0;
  let lastRich = $richReady;
  let lastContent = "";
  let restoreSeq = 0;
  let inlineImgSeq = 0;
  let imgRev = 0;
  let lastStamp: string | null = null;
  let stampForId = "";
  let checking = false;
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let userScrolled = false;
  let headings: HeadingItem[] = [];
  let activeHeading = 0;
  let navOpen = false;

  $: minLevel = headings.length ? Math.min(...headings.map((h) => h.level)) : 1;

  export function scrollContainer(): HTMLElement | null {
    return docEl;
  }

  function dirOf(path: string): string {
    const cut = path.replace(/[\\/][^\\/]*$/, "");
    if (!cut) return path.startsWith("/") ? "/" : "";
    return /^[a-z]:$/i.test(cut) ? `${cut}/` : cut;
  }

  /** Opens and closes by its width, as the side bar does, so the thread
   *  narrows smoothly instead of jumping. */
  function grow(node: HTMLElement) {
    if (full) return { duration: 0 };
    const w = node.offsetWidth;
    const gap = parseFloat(getComputedStyle(node).marginRight) || 0;
    return {
      duration: 260,
      easing: cubicOut,
      css: (t: number) => `width: ${t * w}px; margin-right: ${t * gap}px; opacity: ${t}; overflow: hidden;`,
    };
  }

  $: markdown = !!doc && (doc.kind === "markdown" || doc.kind === "md");
  $: image = !!doc && doc.kind === "image";
  $: diff = !!doc && doc.kind === "diff";
  // A file's id is its absolute path, a note's id its vault path.
  $: revealable = !!doc && /[\\/]/.test(doc.id);
  $: onDisk = !!doc && ABSOLUTE.test(doc.id);
  $: isNote = !!doc && !onDisk && MD.test(doc.id);
  // Relative links resolve beside the open file or note, not at the project root.
  $: linkFolder = onDisk ? dirOf(doc!.id) : folder;
  $: noteDir = isNote ? doc!.id.replace(/\\/g, "/").replace(/\/?[^/]*$/, "") : null;
  $: imgKey = image ? `${doc!.id}:${doc!.version}:${imgRev}` : "";
  $: if (imgKey && imgKey !== imgLoaded) {
    imgLoaded = imgKey;
    imgUrl = null;
    imgErr = "";
    void api
      .readImageDataUrl(doc!.content || doc!.id, linkFolder)
      .then((u) => {
        if (imgKey === imgLoaded) imgUrl = u;
      })
      .catch((e) => {
        if (imgKey === imgLoaded) imgErr = String(e);
      });
  }
  let imgUrl: string | null = null;
  let imgErr = "";
  let imgLoaded = "";

  async function hydrateLocalImages() {
    if (!mounted || !markdown || !doc) return;
    const my = ++inlineImgSeq;
    await tick();
    if (my !== inlineImgSeq) return;
    const el = docEl;
    if (!el) return;
    const imgs = Array.from(el.querySelectorAll<HTMLImageElement>("img[data-local-src]"));
    if (!imgs.length) return;
    let base = linkFolder;
    let ws = folder;
    if (isNote) {
      const root = await getBrainRoot();
      if (my !== inlineImgSeq) return;
      if (root) {
        ws = root;
        base = noteDir ? joinPath(root, noteDir) : root;
      }
    }
    await Promise.all(
      imgs.map(async (img) => {
        const raw = img.getAttribute("data-local-src");
        if (!raw) return;
        const { path: target } = splitHref(raw);
        if (!target) return;
        const resolved = (await api.resolveLocalLink(target, base, ws).catch(() => null)) ?? (ABSOLUTE.test(target) ? target : base ? joinPath(base, target) : target);
        if (my !== inlineImgSeq) return;
        const cached = inlineImgCache.get(resolved);
        if (cached) {
          img.src = cached;
          img.removeAttribute("data-local-src");
          return;
        }
        try {
          const url = await api.readImageDataUrl(resolved, base);
          if (my !== inlineImgSeq) return;
          cacheInlineImg(resolved, url);
          img.src = url;
          img.removeAttribute("data-local-src");
        } catch {
          if (my === inlineImgSeq) img.title = `Couldn't load image: ${target}`;
        }
      }),
    );
  }

  async function checkForUpdates(force = false) {
    if (!mounted || !doc || checking || (!force && document.hidden)) return;
    if (!onDisk && !isNote) return;
    const id = doc.id;
    checking = true;
    try {
      if (onDisk) {
        const stamp = await api.fileStamp(id).catch(() => null);
        if (!mounted || !doc || doc.id !== id) return;
        if (stampForId !== id) {
          stampForId = id;
          lastStamp = stamp;
          return;
        }
        if (stamp && lastStamp && stamp !== lastStamp) {
          lastStamp = stamp;
          if (image) {
            imgRev += 1;
          } else {
            const fresh = await api.readTextFile(id).catch(() => null);
            if (mounted && doc && doc.id === id && fresh !== null && fresh !== doc.content) {
              inlineImgCache.clear();
              dispatch("update", { id, content: fresh });
            }
          }
        } else if (stamp && !lastStamp) {
          lastStamp = stamp;
        }
      } else if (isNote) {
        const fresh = await brain.read(id).catch(() => null);
        if (mounted && doc && doc.id === id && fresh !== null && fresh !== doc.content) {
          inlineImgCache.clear();
          dispatch("update", { id, content: fresh });
        }
      }
    } finally {
      checking = false;
    }
  }

  function updateActiveHeading() {
    const el = docEl;
    if (!el || !headings.length) {
      activeHeading = 0;
      return;
    }
    const box = el.getBoundingClientRect();
    const tops = headings.map((h) => h.el.getBoundingClientRect().top - box.top + el.scrollTop);
    activeHeading = Math.max(0, activeHeadingIndex(tops, el.scrollTop, el.clientHeight, el.scrollHeight));
  }

  function refreshHeadings() {
    const el = docEl;
    if (!mounted || !full || !markdown || !el) {
      headings = [];
      activeHeading = 0;
      return;
    }
    headings = collectHeadings(el);
    updateActiveHeading();
  }

  function onNavFocusOut(e: FocusEvent) {
    if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) navOpen = false;
  }

  function jumpHeading(i: number) {
    const el = docEl;
    const item = headings[i];
    if (!el || !item) return;
    activeHeading = i;
    userScrolled = true;
    if (item.id && scrollToHeading(el, item.id, true)) return;
    const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    item.el.scrollIntoView({ behavior: reduced ? "auto" : "smooth", block: "start" });
  }

  async function applyPosition(targetAnchor: { hash: string; seq: number } | null, smooth: boolean) {
    if (!mounted || !doc) return;
    const id = doc.id;
    const my = ++restoreSeq;
    restoring = true;
    await tick();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    if (my !== restoreSeq || !doc || doc.id !== id) return;
    const el = docEl;
    if (!el) {
      restoring = false;
      return;
    }
    refreshHeadings();
    if (targetAnchor?.hash) {
      const jumped = scrollToHeading(el, targetAnchor.hash, smooth);
      if (jumped) saveReaderScroll(id, el.scrollTop);
      else el.scrollTop = loadReaderScroll(id);
    } else {
      el.scrollTop = loadReaderScroll(id);
    }
    updateActiveHeading();
    requestAnimationFrame(() => {
      if (my === restoreSeq) {
        restoring = false;
        updateActiveHeading();
      }
    });
  }

  onMount(() => {
    mounted = true;
    userScrolled = false;
    appliedDocId = doc?.id ?? "";
    lastContent = doc?.content ?? "";
    const pendingAnchor = anchor && anchor.seq !== appliedAnchorSeq ? anchor : null;
    if (pendingAnchor) appliedAnchorSeq = pendingAnchor.seq;
    void applyPosition(pendingAnchor, false);
    void hydrateLocalImages().then(() => {
      if (!mounted || !doc || userScrolled || pendingAnchor) return;
      const el = docEl;
      const saved = loadReaderScroll(doc.id);
      if (el && saved > 0 && Math.abs(el.scrollTop - saved) > 2) {
        el.scrollTop = saved;
      }
      refreshHeadings();
    });
    void checkForUpdates(true);
    const onFocus = () => void checkForUpdates(true);
    const onVis = () => {
      if (!document.hidden) void checkForUpdates(true);
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVis);
    pollTimer = setInterval(() => void checkForUpdates(false), onDisk ? 1500 : 3000);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
      if (pollTimer) clearInterval(pollTimer);
    };
  });

  onDestroy(() => {
    // Never read docEl.scrollTop here: Svelte detaches the element first, which
    // resets a detached node's scrollTop to 0 and would wipe the saved position.
    flushReaderScroll();
  });

  $: if (mounted && doc && doc.id !== appliedDocId) {
    const prev = docEl;
    if (prev && prev.isConnected && appliedDocId && !restoring) saveReaderScroll(appliedDocId, prev.scrollTop);
    appliedDocId = doc.id;
    lastContent = doc.content;
    userScrolled = false;
    navOpen = false;
    stampForId = "";
    lastStamp = null;
    const pendingAnchor = anchor && anchor.seq !== appliedAnchorSeq ? anchor : null;
    if (pendingAnchor) appliedAnchorSeq = pendingAnchor.seq;
    void applyPosition(pendingAnchor, false);
    void hydrateLocalImages();
    void checkForUpdates(true);
  }

  $: if (mounted && doc && doc.id === appliedDocId && doc.content !== lastContent) {
    lastContent = doc.content;
    void applyPosition(null, false);
    void hydrateLocalImages();
  }

  $: if (mounted && anchor && anchor.seq !== appliedAnchorSeq) {
    appliedAnchorSeq = anchor.seq;
    void applyPosition(anchor, true);
  }

  $: if (mounted && $richReady !== lastRich) {
    lastRich = $richReady;
    void applyPosition(null, false);
    void hydrateLocalImages();
  }

  function onScroll() {
    if (!doc) return;
    const el = docEl;
    if (!el || !el.isConnected) return;
    updateActiveHeading();
    if (restoring) return;
    userScrolled = true;
    saveReaderScroll(doc.id, el.scrollTop);
  }

  function copy() {
    if (!doc) return;
    navigator.clipboard.writeText(doc.content).then(
      () => {
        copied = true;
        setTimeout(() => (copied = false), 1200);
      },
      (e) => toast(`Couldn't copy: ${e}`, true),
    );
  }

  function save() {
    if (!doc) return;
    // Markdown titles drop ".md"; other files keep their own name.
    const name = markdown ? `${doc.title || "note"}.md` : diff ? `${doc.title || "changes"}.diff` : doc.title || "file.txt";
    void saveFile(name, doc.content);
  }

  function reveal() {
    if (!doc) return;
    if (onDisk) void api.openFilePath(linkFolder || doc.id).catch(toastError);
    else void brain.open(doc.id, "folder").catch(toastError);
  }

  function onDocClick(e: MouseEvent) {
    void (async () => {
      if (await handleLinkClick(e, linkFolder, noteDir, folder)) return;
      const target = e.target as HTMLElement;
      const img = target.closest?.("img") as HTMLImageElement | null;
      if (img && img.src && !img.closest("a") && !img.classList.contains("photo")) {
        viewImage(img.src, img.alt || doc.title);
        return;
      }
      codeBlockClick(target);
    })();
  }
</script>

<aside class="reader" class:full aria-label="File" style={full ? "" : `width: ${width}px`} transition:grow>
  {#if !full}<ResizeGrip label="Resize file" min={FILE_MIN} max={FILE_MAX} on:resize />{/if}
  <section class="card">
    <div class="bar">
      <span class="title t-section" use:tooltip={doc.id}>{doc.title}</span>
      <span class="actions">
        {#if !image}
          <button class="icon-btn" aria-label={copied ? "Copied" : "Copy"} use:tooltip={copied ? "Copied" : "Copy"} on:click={copy}><Icon name={copied ? "check" : "copy"} /></button>
          <button class="icon-btn" aria-label="Save as file" use:tooltip={"Save as file"} on:click={save}><Icon name="download" /></button>
        {/if}
        {#if revealable}
          <button class="icon-btn" aria-label="Open in file explorer" use:tooltip={"Open in file explorer"} on:click={reveal}><Icon name="folder" /></button>
        {/if}
        {#if !full}
          <button class="icon-btn" aria-label="Close file" use:tooltip={"Close"} on:click={() => dispatch("close")}><Icon name="close" /></button>
        {/if}
      </span>
    </div>
    <div class="body-wrap">
      {#if full && markdown && headings.length >= 2}
        <nav
          class="dot-nav"
          class:open={navOpen}
          aria-label="Document sections"
          on:mouseenter={() => (navOpen = true)}
          on:mouseleave={() => (navOpen = false)}
          on:focusin={() => (navOpen = true)}
          on:focusout={onNavFocusOut}
        >
          <div class="dots" class:dense={headings.length > 14}>
            {#each headings as h, i (i)}
              <button
                class="dot-btn"
                class:active={i === activeHeading}
                class:sub={h.level > minLevel}
                aria-label={h.text}
                aria-current={i === activeHeading ? "location" : undefined}
                on:click={() => jumpHeading(i)}
              >
                <span class="dot" />
              </button>
            {/each}
          </div>
          {#if navOpen}
            <div class="outline">
              {#each headings as h, i (i)}
                <button
                  class="outline-row"
                  class:active={i === activeHeading}
                  style:--indent={Math.min(3, Math.max(0, h.level - minLevel))}
                  title={h.text}
                  on:click={() => jumpHeading(i)}
                >
                  <span class="row-dot" />
                  <span class="row-label">{h.text}</span>
                </button>
              {/each}
            </div>
          {/if}
        </nav>
      {/if}
      <!-- svelte-ignore a11y-no-static-element-interactions a11y-click-events-have-key-events -->
      <div class="doc msg" bind:this={docEl} on:scroll={onScroll} on:click={onDocClick}>
        <div class="doc-inner">
          {#key `${doc.id}:${doc.version}:${$richReady}`}
            {#if image}
              {#if imgUrl}
                <!-- svelte-ignore a11y-click-events-have-key-events a11y-no-noninteractive-element-interactions -->
                <img class="photo" src={imgUrl} alt={doc.title} title={"View full size"} on:click={() => viewImage(imgUrl ?? "", doc.title)} />
              {:else if imgErr}
                <p class="empty">Couldn't show that image: {imgErr}</p>
              {:else}
                <p class="empty">Loading image…</p>
              {/if}
            {:else if markdown}
              {@html mdHtml(doc.content, $richReady)}
            {:else if diff}
              {@html mdHtml(fenced(doc.content, "diff"), $richReady)}
            {:else if doc.language || langFor(doc.id)}
              {@html mdHtml(fenced(doc.content, doc.language || langFor(doc.id)), $richReady)}
            {:else}
              <pre class="plain">{doc.content}</pre>
            {/if}
          {/key}
        </div>
      </div>
    </div>
  </section>
</aside>

<style>
  /* Sits between the thread and the cards, the side bar's own frame: the
     grip just left of it, a full-height card. */
  .reader {
    position: relative;
    flex: none;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    margin: 0 var(--gap) calc(var(--space) * 3) 0;
  }
  /* Full screen the session's own card is the frame: the file reads in
     the thread's column. */
  .reader.full {
    flex: 1;
    margin: 0;
  }
  .reader.full .card {
    background: none;
    border: none;
    -webkit-backdrop-filter: none;
    backdrop-filter: none;
  }
  .reader.full .doc {
    padding-bottom: calc(var(--dock) + var(--space) * 8);
  }
  .reader.full .doc-inner {
    width: min(var(--read), 100%);
    margin: 0 auto;
  }
  .body-wrap {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .dot-nav {
    position: absolute;
    left: calc(var(--space) * 3);
    top: 50%;
    transform: translateY(-50%);
    z-index: 10;
    display: flex;
    align-items: center;
    padding: calc(var(--space) * 2) var(--space);
  }
  .dots {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: calc(var(--space) * 1.5);
    max-height: 60vh;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .dots::-webkit-scrollbar {
    display: none;
  }
  .dots.dense {
    gap: var(--space);
  }
  .dot-btn {
    width: 14px;
    height: 14px;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    cursor: pointer;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text) 24%, transparent);
    transition: background var(--dur) ease, transform var(--dur) ease;
  }
  .dot-btn.sub .dot {
    width: 5px;
    height: 5px;
  }
  .dot-btn:hover .dot {
    background: color-mix(in srgb, var(--text) 56%, transparent);
    transform: scale(1.2);
  }
  .dot-btn.active .dot {
    background: var(--text);
    transform: scale(1.15);
  }
  .outline {
    position: absolute;
    left: 100%;
    top: 50%;
    transform: translateY(-50%);
    width: 240px;
    max-height: 60vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 0.5);
    padding: calc(var(--space) * 1.5);
    background: var(--surface-raised);
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.32);
  }
  .outline-row {
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    width: 100%;
    padding: calc(var(--space) * 1.25) calc(var(--space) * 2);
    padding-left: calc(var(--space) * 2 + var(--indent, 0) * var(--space) * 3);
    background: transparent;
    border: none;
    border-radius: var(--radius-in);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
    transition: background var(--dur) ease, color var(--dur) ease;
  }
  .outline-row:hover {
    background: var(--hover);
    color: var(--text);
  }
  .outline-row.active {
    background: var(--selected);
    color: var(--text);
    font-weight: 500;
  }
  .row-dot {
    width: 5px;
    height: 5px;
    flex: none;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text) 24%, transparent);
  }
  .outline-row.active .row-dot {
    background: var(--text);
  }
  .row-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @media (max-width: 900px) {
    .dot-nav {
      display: none;
    }
  }
  .card {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--edge);
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
    border-radius: var(--radius);
  }
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    height: var(--h-row);
    padding: 0 var(--space) 0 calc(var(--space) * 3);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
  }
  .actions {
    flex: none;
    display: inline-flex;
    gap: var(--space);
  }
  .doc {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    padding: 0 calc(var(--space) * 4) calc(var(--space) * 4);
    overflow-wrap: break-word;
    word-break: break-word;
  }
  .doc :global(.codeblock),
  .doc :global(.md-table),
  .doc :global(pre) {
    max-width: 100%;
  }
  .plain {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font: inherit;
    font-size: var(--fs-md);
  }
  .photo {
    display: block;
    max-width: 100%;
    height: auto;
    border-radius: var(--radius-in);
    cursor: zoom-in;
  }
  .empty {
    margin: calc(var(--space) * 2) 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
</style>
