<script context="module" lang="ts">
  import { DUR } from "./motion";
  import { inkFor, type Box, type Pixels, type Rgb } from "./ink";
  /** A tile of random grey pixels, made once. Scaled up without smoothing,
   *  each pixel turns into a square dot of the dither size. */
  let tile = "";
  function noiseTile(): string {
    if (tile || typeof document === "undefined") return tile;
    const n = 128;
    const c = document.createElement("canvas");
    c.width = c.height = n;
    const ctx = c.getContext("2d");
    if (!ctx) return "";
    const img = ctx.createImageData(n, n);
    for (let i = 0; i < img.data.length; i += 4) {
      const v = Math.random() * 255;
      img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
      img.data[i + 3] = 255;
    }
    ctx.putImageData(img, 0, 0);
    tile = c.toDataURL("image/png");
    return tile;
  }

  /** The picture, blurred once and scaled up: looks like a live blur without the cost per frame. */
  const soft = new Map<string, Promise<string>>();
  /** The same small picture's pixels, to pick the text colour over it. */
  const pixels = new Map<string, Pixels>();
  export function softened(url: string): Promise<string> {
    let hit = soft.get(url);
    if (!hit) {
      hit = new Promise<string>((done) => {
        const img = new Image();
        // Without CORS a picture from disk taints the canvas and toBlob throws.
        img.crossOrigin = "anonymous";
        img.onload = () => {
          const w = 96;
          const h = Math.max(1, Math.round((w * img.naturalHeight) / Math.max(1, img.naturalWidth)));
          const c = document.createElement("canvas");
          c.width = w;
          c.height = h;
          const ctx = c.getContext("2d");
          if (!ctx) return done("");
          // Drawn sharp first, so the blur's edges fade into the picture's
          // own colours rather than into nothing.
          ctx.drawImage(img, 0, 0, w, h);
          ctx.filter = "blur(1.6px) saturate(1.3)";
          ctx.drawImage(c, 0, 0);
          // Written into the address: the window's rules (tauri.conf.json, csp)
          // refuse a blob: picture, and this one is only a few KB.
          try {
            pixels.set(url, ctx.getImageData(0, 0, w, h));
            done(c.toDataURL("image/png"));
          } catch {
            done("");
          }
        };
        img.onerror = () => done("");
        img.src = url;
      });
      soft.set(url, hit);
      // Not kept when it failed, so the next look tries again.
      void hit.then((u) => u || soft.delete(url));
    }
    return hit;
  }
</script>

<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { fade } from "svelte/transition";

  export let bg = "";
  /** Away from Home (a session, Settings): the same picture, blurred and
   *  veiled so text reads over it, so the whole app keeps one look. */
  export let dim = false;
  const noise = noiseTile();

  /* Leaving Home, the picture fades out by a CSS transition rather than a Svelte one. */
  let shown = bg;
  let blurred = "";
  /* Asks again, a little later each time: at start the window can ask before Parzi may read the
     file. */
  const RETRY = [250, 1000, 4000, 15000];
  let tries = 0;
  let again: ReturnType<typeof setTimeout> | undefined;
  /* First of the three: it changes `shown`, which the next two read, and Svelte cannot see that
     from here. */
  $: follow(bg);
  $: restart(shown);
  function restart(_url: string) {
    clearTimeout(again);
    tries = 0;
    blurred = "";
  }
  $: src = tries && !shown.startsWith("data:") ? `${shown}?try=${tries}` : shown;
  function failed() {
    if (tries >= RETRY.length) return;
    clearTimeout(again);
    again = setTimeout(() => (tries += 1), RETRY[tries]);
  }
  /* Blurred once the picture itself is there, from the address that worked. */
  function loaded() {
    const url = src;
    void softened(url).then((u) => url === src && (blurred = u));
  }
  let leaving = false;
  let fallback: ReturnType<typeof setTimeout> | undefined;
  function follow(next: string) {
    clearTimeout(fallback);
    if (next) {
      shown = next;
      leaving = false;
    } else if (shown) {
      leaving = true;
      fallback = setTimeout(gone, 1500);
    }
  }
  function gone() {
    if (!leaving) return;
    shown = "";
    leaving = false;
  }

  /* The text on the picture: white or dark, by what is behind it (ink.ts).
     Looked at again when the picture, the window or the theme changes. */
  let backdrop: HTMLDivElement;
  let art: HTMLDivElement | undefined;
  let inkTimer: ReturnType<typeof setTimeout> | undefined;
  $: inkSoon(blurred, dim, leaving);
  function inkSoon(..._why: unknown[]) {
    clearTimeout(inkTimer);
    inkTimer = setTimeout(ink, 60);
  }
  function ink() {
    const set = document.documentElement.dataset;
    const pic = shown && !leaving ? pixels.get(src) : undefined;
    const frame = art?.getBoundingClientRect();
    const areas: Record<string, Box | null> = { inkLeft: null, inkRight: null, inkLine: null };
    if (pic && frame?.width && frame.height) {
      const css = getComputedStyle(document.documentElement);
      const down = parseFloat(css.getPropertyValue("--bg-y") || "50") / 100;
      const vignette = parseFloat(css.getPropertyValue("--vignette") || "0");
      const page = (getComputedStyle(backdrop).backgroundColor.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number) as Rgb;
      // What lies over the picture there: the wash, and behind a session the veil.
      const wash = set.tone === "light" ? 0 : vignette * 0.4 + (dim ? 0.16 + vignette * 0.56 : 0);
      areas.inkLeft = { x: 0, y: 0, w: frame.width * 0.7, h: 44 };
      areas.inkRight = { x: frame.width * 0.7, y: 0, w: frame.width * 0.3, h: 44 };
      const line = dim ? null : document.querySelector(".ob.hero .where")?.getBoundingClientRect();
      if (line && line.bottom <= frame.bottom) areas.inkLine = { x: line.x - frame.x, y: line.y - frame.y, w: Math.min(line.width, 240), h: line.height };
      for (const [k, at] of Object.entries(areas)) if (at) set[k] = inkFor(pic, { w: frame.width, h: frame.height }, at, down, page, Math.min(1, wash));
    }
    for (const [k, at] of Object.entries(areas)) if (!at) delete set[k];
  }
  onMount(() => {
    const sized = new ResizeObserver(() => inkSoon());
    sized.observe(backdrop);
    const themed = new MutationObserver(() => inkSoon());
    themed.observe(document.documentElement, { attributes: true, attributeFilter: ["style", "data-tone", "data-art-fill"] });
    return () => (sized.disconnect(), themed.disconnect());
  });

  onDestroy(() => {
    clearTimeout(inkTimer);
    clearTimeout(fallback);
    clearTimeout(again);
  });
</script>

<div class="backdrop" bind:this={backdrop}>
  {#if shown}
    <div
      class="art"
      bind:this={art}
      class:leaving
      class:dim
      in:fade={{ duration: DUR }}
      on:transitionend={(e) => e.target === e.currentTarget && e.propertyName === "opacity" && gone()}
    >
      <img {src} alt="" class:live-blur={!blurred} on:load={loaded} on:error={failed} />
      {#if blurred}<img class="soft" src={blurred} alt="" />{/if}
      <div class="shade" />
      <div class="veil" />
      <div class="grain" aria-hidden="true" style:background-image={noise ? `url(${noise})` : undefined} />
    </div>
  {/if}
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    pointer-events: none;
    background: var(--bg);
  }
  .art {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: var(--bg-height, 34%);
    overflow: hidden;

    /* The band ends in a fade into the page: short, and longer the stronger
       the vignette. */
    -webkit-mask-image: linear-gradient(to bottom, black calc(92% - var(--vignette) * 50%), transparent 100%);
    mask-image: linear-gradient(to bottom, black calc(92% - var(--vignette) * 50%), transparent 100%);
    /* An even curve: the app's sharp ease-out would clear the picture in
       the first few frames, which reads as a cut. */
    transition: opacity var(--dur-slow) var(--ease-even);
  }
  .art.leaving {
    opacity: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    .art {
      transition-duration: 1ms;
    }
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center var(--bg-y, 50%);
    transition: filter var(--dur-slow) var(--ease-even), transform var(--dur-slow) var(--ease-even);
  }
  /* Dimmed: blurred past recognition into colour, under a veil of the
     page colour. The veil eases in, so Home to a session is one motion. */
  .veil {
    position: absolute;
    inset: 0;
    background: color-mix(in srgb, var(--bg) calc(16% + var(--vignette) * 56%), transparent);
    opacity: 0;
    transition: opacity var(--dur-slow) var(--ease-even);
  }
  /* Until the blurred copy is ready, the picture is blurred live. */
  .dim img.live-blur {
    filter: blur(24px) saturate(1.3);
    transform: scale(1.08);
  }
  /* The blurred copy fades in over the picture: Home to a session is one
     motion, and behind the session nothing is blurred per frame. */
  img.soft {
    opacity: 0;
    transition: opacity var(--dur-slow) var(--ease-even);
  }
  .dim img.soft {
    opacity: 1;
  }
  .dim .veil {
    opacity: 1;
  }
  @media (prefers-reduced-motion: reduce) {
    img,
    .veil {
      transition-duration: 1ms;
    }
  }
  /* The vignette (Appearance, --vignette from 0 to 1): a little of the page colour all over,
     more of it toward the edges. */
  .shade {
    position: absolute;
    inset: 0;
    background: color-mix(in srgb, var(--bg) calc(var(--vignette) * 40%), transparent);
  }
  .shade::before {
    content: "";
    position: absolute;
    inset: 0;
    background: radial-gradient(ellipse at center, transparent 40%, color-mix(in srgb, var(--bg) calc(var(--vignette) * 100%), transparent) 120%);
    transition: opacity var(--dur-slow) var(--ease-even);
  }
  .dim .shade::before {
    opacity: 0;
  }
  /* Full window, on Home and behind sessions alike; as a band it stays a
     band everywhere, as Appearance says. */
  :global(html[data-art-fill="full"]) .art {
    height: 100%;
    -webkit-mask-image: none;
    mask-image: none;
  }
  :global(html[data-tone="light"]) .grain {
    mix-blend-mode: soft-light;
    opacity: min(1, calc(var(--dither, 0.055) * 3));
  }
  /* A light theme leaves the picture its own light: no veil and no wash, as
     its page colour would only bleach it. Its vignette darkens the edges. */
  :global(html[data-tone="light"]) .veil,
  :global(html[data-tone="light"]) .shade {
    background: none;
  }
  :global(html[data-tone="light"]) .shade::before {
    background: radial-gradient(ellipse at center, transparent 35%, rgb(14 20 30 / calc(var(--vignette) * 0.9)) 100%);
  }
  /* Behind a session it would show through the glass as a texture. */
  :global(html[data-tone="light"]) .dim .grain {
    opacity: 0;
  }
  /* Dither, sized and strengthened in Appearance (--dither-size, --dither). */
  .grain {
    position: absolute;
    inset: 0;
    background-size: calc(var(--dither-size, 1px) * 128) calc(var(--dither-size, 1px) * 128);
    image-rendering: pixelated;
    opacity: var(--dither, 0.055);
  }
</style>
