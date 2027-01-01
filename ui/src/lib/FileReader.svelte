<script lang="ts" context="module">
  import type { ArtifactDoc } from "./tabs";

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
  import Icon from "./Icon.svelte";
  import { api, brain } from "./api";
  import DotNav from "./DotNav.svelte";
  import { activeHeadingIndex, collectHeadings, scrollToHeading, type HeadingItem } from "./headings";
  import { joinPath, splitHref } from "./linkRules";
  import { saveFile } from "./saveFile";
  import { codeBlockClick, fenced, mdHtml, richReady } from "./md";
  import { handleLinkClick } from "./links";
  import { flushReaderScroll, loadReaderScroll, saveReaderScroll } from "./readerScroll";
  import { toast, toastError } from "./toast";
  import { tooltip } from "./tooltip";
  import { viewImage } from "./imageViewer";
  import { addHighlight, applyHighlights, clearHighlights, highlights, removeHighlight, setHighlightNote } from "./highlights";
  import { paneQuote } from "./paneStore";
  import { pushMainQuotes } from "./composerQuotes";
  import type { Quote } from "./quotes";
  import { selectionText } from "./selectionText";

  /** A file or note filling the session's card or the side pane. */
  export let doc: ArtifactDoc;
  export let folder = "";
  /** Optional `#heading` target when opened from a cross-file anchor link. */
  export let anchor: { hash: string; seq: number } | null = null;
  /** Open in the Side Pane: highlights go to the Main composer (otherwise the side chat). */
  export let inPane = false;
  export let showBack = false;
  export let backLabel = "Back";

  const dispatch = createEventDispatcher<{ update: { id: string; content: string }; back: void }>();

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
  let editing = false;
  let draft = "";
  let saving = false;
  let editEl: HTMLTextAreaElement | null = null;
  let selBar: { x: number; y: number; text: string; section?: string } | null = null;
  let popState: { id: string; x: number; y: number } | null = null;
  let noteDraft = "";
  let markSeq = 0;

  $: hlItems = $highlights[doc?.id ?? ""] ?? [];
  $: editable = markdown && (onDisk || isNote);
  $: activeHl = hlItems.find((h) => h.id === popState?.id);
  $: dirty = editing && !!doc && draft !== doc.content;
  $: if (mounted) queueMarks(doc?.id, doc?.content, doc?.version, $richReady, editing, markdown, hlItems);

  $: minLevel = headings.length ? Math.min(...headings.map((h) => h.level)) : 1;

  export function scrollContainer(): HTMLElement | null {
    return docEl;
  }

  function dirOf(path: string): string {
    const cut = path.replace(/[\\/][^\\/]*$/, "");
    if (!cut) return path.startsWith("/") ? "/" : "";
    return /^[a-z]:$/i.test(cut) ? `${cut}/` : cut;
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
    if (!mounted || !markdown || !el) {
      headings = [];
      activeHeading = 0;
      return;
    }
    headings = collectHeadings(el);
    updateActiveHeading();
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
    const onSelChange = () => {
      if (selBar && (window.getSelection()?.isCollapsed || !docEl?.contains(window.getSelection()?.anchorNode ?? null))) selBar = null;
    };
    const onWinDown = (e: PointerEvent) => {
      const el = e.target as HTMLElement | null;
      if (popState && !el?.closest?.(".hl-pop, mark.md-hl")) popState = null;
    };
    document.addEventListener("selectionchange", onSelChange);
    window.addEventListener("pointerdown", onWinDown);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
      document.removeEventListener("selectionchange", onSelChange);
      window.removeEventListener("pointerdown", onWinDown);
      if (pollTimer) clearInterval(pollTimer);
    };
  });

  onDestroy(() => {
    // Never read docEl.scrollTop here: Svelte detaches the element first, which
    // resets a detached node's scrollTop to 0 and would wipe the saved position.
    flushReaderScroll();
  });

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function queueMarks(..._deps: unknown[]) {
    const my = ++markSeq;
    void tick().then(() => {
      if (!mounted || editing || !docEl || my !== markSeq) return;
      applyHighlights(docEl, hlItems);
    });
  }

  function sectionOf(range: Range, root: HTMLElement): string | undefined {
    const top = range.getBoundingClientRect().top;
    let section: string | undefined;
    for (const h of root.querySelectorAll<HTMLElement>("h1, h2, h3, h4, h5, h6")) {
      if (h.getBoundingClientRect().top <= top + 4) section = (h.textContent ?? "").trim() || section;
    }
    return section;
  }

  function placeSelectionBar() {
    if (editing || !markdown || !docEl || !doc) {
      selBar = null;
      return;
    }
    const sel = window.getSelection();
    if (!sel?.rangeCount || sel.isCollapsed || !docEl.contains(sel.anchorNode) || !docEl.contains(sel.focusNode)) {
      selBar = null;
      return;
    }
    const text = selectionText(sel);
    if (!text) {
      selBar = null;
      return;
    }
    const range = sel.getRangeAt(0);
    const rects = range.getClientRects();
    const r = rects.length ? rects[rects.length - 1] : range.getBoundingClientRect();
    const below = r.bottom + 44 < window.innerHeight;
    const section = sectionOf(range, docEl);
    selBar = {
      x: Math.max(8, Math.min(r.right - 40, window.innerWidth - 228)),
      y: below ? r.bottom + 6 : Math.max(8, (rects[0] ?? r).top - 42),
      text,
      ...(section ? { section } : {}),
    };
  }

  function resetPick() {
    window.getSelection()?.removeAllRanges();
    selBar = null;
  }

  function quoteFor(text: string, section?: string, note?: string): Quote {
    const cleanNote = note?.replace(/\s+/g, " ").trim();
    return {
      text,
      from: "file",
      file: doc.id,
      ...(section ? { section } : {}),
      ...(cleanNote ? { note: cleanNote } : {}),
    };
  }

  function deliver(qs: Quote[]) {
    if (!qs.length) return;
    if (inPane) {
      pushMainQuotes(qs);
      toast(`Added ${qs.length === 1 ? "passage" : `${qs.length} highlights`} to the composer`);
    } else {
      for (const q of qs) paneQuote(q);
      toast(`Added ${qs.length === 1 ? "passage" : `${qs.length} highlights`} to the side chat`);
    }
  }

  function highlightPick() {
    if (!selBar || !doc) return;
    addHighlight(doc.id, {
      id: typeof crypto.randomUUID === "function" ? crypto.randomUUID() : `hl-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`,
      text: selBar.text,
      ...(selBar.section ? { section: selBar.section } : {}),
    });
    resetPick();
  }

  function askPick() {
    if (!selBar || !doc) return;
    deliver([quoteFor(selBar.text, selBar.section)]);
    resetPick();
  }

  function openHighlightMark(mark: HTMLElement) {
    if (!doc) return;
    const id = mark.getAttribute("data-hl-id") ?? "";
    const item = hlItems.find((h) => h.id === id);
    if (!item) return;
    noteDraft = item.note ?? "";
    selBar = null;
    const r = mark.getBoundingClientRect();
    const x = Math.max(8, Math.min(r.left, window.innerWidth - 288));
    const y = r.top > 140 ? Math.max(8, r.top - 124) : Math.min(window.innerHeight - 124, r.bottom + 6);
    popState = { id, x, y };
  }

  function saveNote(close = true) {
    if (activeHl && doc) setHighlightNote(doc.id, activeHl.id, noteDraft);
    if (close) popState = null;
  }

  function sendActiveHighlight() {
    if (!activeHl || !doc) return;
    const note = noteDraft.replace(/\s+/g, " ").trim();
    setHighlightNote(doc.id, activeHl.id, note);
    deliver([quoteFor(activeHl.text, activeHl.section, note)]);
    popState = null;
  }

  function removeActiveHighlight() {
    if (!activeHl || !doc) return;
    removeHighlight(doc.id, activeHl.id);
    popState = null;
  }

  function sendAllHighlights() {
    if (!doc || !hlItems.length) return;
    deliver(hlItems.map((h) => quoteFor(h.text, h.section, h.note)));
    clearHighlights(doc.id);
    popState = null;
  }

  function clearDocHighlights() {
    if (!doc) return;
    clearHighlights(doc.id);
    popState = null;
  }

  function startEdit() {
    if (!editable || !doc) return;
    draft = doc.content;
    selBar = null;
    popState = null;
    editing = true;
    void tick().then(() => editEl?.focus());
  }

  function togglePreview() {
    editing = false;
    void tick().then(() => queueMarks());
  }

  async function saveEdit() {
    if (!editable || !doc || saving) return;
    const id = doc.id;
    const content = draft;
    saving = true;
    try {
      if (onDisk) await api.writeTextFile(id, content);
      else await brain.write(id, content);
      dispatch("update", { id, content });
      editing = false;
      toast("Saved");
    } catch (e) {
      toastError(e);
    } finally {
      saving = false;
    }
  }

  function focusInput(node: HTMLInputElement) {
    node.focus();
    return {};
  }

  function onNoteKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      saveNote(true);
    } else if (e.key === "Escape") {
      e.stopPropagation();
      popState = null;
    }
  }

  function onEditKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      void saveEdit();
    }
  }

  $: if (mounted && doc && doc.id !== appliedDocId) {
    const prev = docEl;
    if (prev && prev.isConnected && appliedDocId && !restoring) saveReaderScroll(appliedDocId, prev.scrollTop);
    appliedDocId = doc.id;
    lastContent = doc.content;
    userScrolled = false;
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
    if (popState) popState = null;
    if (selBar) selBar = null;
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
    const hit = e.target as HTMLElement;
    const mark = hit.closest?.("mark.md-hl") as HTMLElement | null;
    if (mark) {
      openHighlightMark(mark);
      return;
    }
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

<aside class="reader" aria-label="File">
  <section class="card">
    <div class="bar">
      <span class="title t-section" use:tooltip={doc.id}>{doc.title}</span>
      <span class="actions">
        {#if markdown && !editing && hlItems.length}
          <span class="hl-tray">
            <button class="btn sm primary hl-send" on:click={sendAllHighlights} use:tooltip={"Send all highlights and notes to the agent"}>
              <span class="truncate">{hlItems.length} highlight{hlItems.length === 1 ? "" : "s"} · Send to agent</span>
            </button>
            <button class="mini-btn" aria-label="Clear highlights" use:tooltip={"Clear highlights"} on:click={clearDocHighlights}><Icon name="close" size={12} /></button>
          </span>
        {/if}
        {#if editable}
          {#if dirty}
            <button class="btn sm" disabled={saving} on:click={() => void saveEdit()}>{saving ? "Saving…" : "Save"}</button>
          {/if}
          <button class="icon-btn" aria-label={editing ? "Preview" : "Edit"} use:tooltip={editing ? "Preview" : "Edit"} on:click={() => (editing ? togglePreview() : startEdit())}>
            <Icon name={editing ? "check" : "pencil"} />
          </button>
        {/if}
        {#if !image && !editing}
          <button class="icon-btn" aria-label={copied ? "Copied" : "Copy"} use:tooltip={copied ? "Copied" : "Copy"} on:click={copy}><Icon name={copied ? "check" : "copy"} /></button>
          <button class="icon-btn" aria-label="Save as file" use:tooltip={"Save as file"} on:click={save}><Icon name="download" /></button>
        {/if}
        {#if revealable}
          <button class="icon-btn" aria-label="Open in file explorer" use:tooltip={"Open in file explorer"} on:click={reveal}><Icon name="folder" /></button>
        {/if}
        {#if showBack}
          <button class="icon-btn" aria-label={backLabel} use:tooltip={backLabel} on:click={() => dispatch("back")}><Icon name="arrowLeft" /></button>
        {/if}
      </span>
    </div>
    <div class="body-wrap">
      {#if editing}
        <textarea bind:this={editEl} class="editor" bind:value={draft} on:keydown={onEditKey} aria-label="Edit markdown" spellcheck="false"></textarea>
      {:else}
      {#if markdown && headings.length >= 2}
        <DotNav
          label="Document sections"
          items={headings.map((h) => ({ label: h.text, sub: h.level > minLevel }))}
          active={activeHeading}
          on:jump={(e) => jumpHeading(e.detail.index)}
        />
      {/if}
      <!-- svelte-ignore a11y-no-static-element-interactions a11y-click-events-have-key-events -->
      <div
        class="doc msg"
        bind:this={docEl}
        on:scroll={onScroll}
        on:click={onDocClick}
        on:mouseup={() => setTimeout(placeSelectionBar, 0)}
        on:keyup={(e) => e.shiftKey && setTimeout(placeSelectionBar, 0)}
      >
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
      {/if}
    </div>
  </section>
</aside>

{#if selBar}
  <!-- svelte-ignore a11y-no-static-element-interactions -->
  <div
    class="sel-bar float"
    role="toolbar"
    tabindex="-1"
    aria-label="Markdown selection"
    style:left="{selBar.x}px"
    style:top="{selBar.y}px"
    use:portal
    on:mousedown|preventDefault
    on:mouseup|stopPropagation
  >
    <button class="sel-btn" on:click={highlightPick}><Icon name="spark" size={12} />Highlight</button>
    <button class="sel-btn" on:click={askPick}><Icon name="send" size={12} />Ask agent</button>
  </div>
{/if}

{#if popState && activeHl}
  <div class="hl-pop" role="dialog" aria-label="Highlight note" style:left="{popState.x}px" style:top="{popState.y}px" use:portal>
    <input
      class="hl-input"
      bind:value={noteDraft}
      on:keydown={onNoteKey}
      placeholder="Add a note for the agent…"
      aria-label="Note for the agent"
      maxlength="300"
      use:focusInput
    />
    <div class="hl-actions">
      <button class="btn sm" on:click={removeActiveHighlight}>Remove</button>
      <button class="btn sm primary" on:click={sendActiveHighlight}>Send</button>
    </div>
  </div>
{/if}

<style>
  /* The session's own card is the frame: the file reads in the thread's column. */
  .reader {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .reader .doc {
    margin-bottom: var(--tuck);
    padding-bottom: calc(var(--dock) + var(--space) * 8 - var(--tuck));
  }
  .reader .doc-inner {
    width: min(var(--read), 100%);
    margin: 0 auto;
  }
  .body-wrap {
    position: relative;
    container-type: inline-size;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .card {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    -webkit-backdrop-filter: var(--blur);
    backdrop-filter: var(--blur);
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
  /* A document's own words for its pictures were never written as captions. */
  .doc :global(figcaption) {
    display: none;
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
    border-radius: var(--radius-ctl);
    cursor: zoom-in;
  }
  .empty {
    margin: calc(var(--space) * 2) 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .hl-tray {
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }
  .hl-tray {
    gap: calc(var(--space) * 2);
  }
  .hl-send {
    align-self: center;
    max-width: 180px;
    min-width: 0;
  }
  .sel-bar {
    position: fixed;
    z-index: var(--z-pop);
    display: inline-flex;
    align-items: center;
    gap: var(--space);
    padding: var(--space);
    background: var(--surface-raised);
    border-radius: var(--radius-ctl);
    box-shadow: var(--shadow-float);
  }
  .sel-btn {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--space) * 2);
    min-height: var(--h-sm);
    padding: 0 calc(var(--space) * 2);
    background: transparent;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }
  .sel-btn:hover {
    background: var(--hover);
  }
  .hl-pop {
    position: fixed;
    z-index: var(--z-pop);
    width: 280px;
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 2);
    padding: calc(var(--space) * 3);
    background: var(--surface-raised);
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    box-shadow: var(--shadow-float);
  }
  .hl-input {
    width: 100%;
    height: var(--h-field);
    padding: 0 calc(var(--space) * 2);
    background: var(--top);
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font-size: var(--fs-sm);
    outline: none;
    box-shadow: none;
  }
  .hl-input:focus {
    background: var(--hover);
  }
  .hl-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(var(--space) * 2);
  }
  .hl-actions .btn.sm {
    align-self: center;
  }
  .editor {
    flex: 1;
    width: min(var(--read), 100%);
    min-height: 0;
    margin: 0 auto;
    padding: calc(var(--space) * 3) calc(var(--space) * 4);
    background: transparent;
    border: none;
    border-radius: var(--radius-ctl);
    color: var(--text);
    font-family: var(--mono);
    font-size: var(--fs-md);
    line-height: var(--lh);
    box-shadow: none;
    outline: none;
    resize: none;
    overflow-y: auto;
  }
  .editor:focus {
    background: var(--top);
  }
  .doc :global(.doc-inner mark.md-hl) {
    background: var(--mark);
    color: inherit;
    border-radius: var(--radius-sm);
    padding: 0 var(--space);
    cursor: pointer;
  }
  .doc :global(.doc-inner mark.md-hl[data-has-note]) {
    box-shadow: inset 0 -2px 0 var(--accent);
  }
</style>
