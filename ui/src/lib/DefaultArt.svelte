<script context="module" lang="ts">
  import { DUR } from "./motion";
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

  /** The picture blurred once, small: shown scaled up behind a session, it
   *  looks like the live blur it replaces, but the window no longer re-blurs
   *  the picture under every frame the thread scrolls or streams. */
  const soft = new Map<string, Promise<string>>();
  export function softened(url: string): Promise<string> {
    let hit = soft.get(url);
    if (!hit) {
      hit = new Promise<string>((done) => {
        const img = new Image();
        // A picture from disk comes from Tauri's asset origin: without CORS
        // it taints the canvas, toBlob throws, and the window was left
        // blurring the full-size picture live on every frame.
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
  import { onDestroy } from "svelte";
  import { fade } from "svelte/transition";

  export let bg = "";
  /** Away from Home (a session, Settings): the same picture, blurred and
   *  veiled so text reads over it, so the whole app keeps one look. */
  export let dim = false;
  const noise = noiseTile();

  /* Leaving Home, the picture fades out by a CSS transition rather than a
     Svelte one. Opening a session can hold the page for a moment while the
     thread renders; a Svelte fade is timed from the click and would be all
     but over by the first frame, so the picture would vanish. A CSS
     transition starts from the first frame that shows the change. */
  let shown = bg;
  let blurred = "";
  /* A picture that does not load is asked for again, a little later each time:
     at the start the window can ask before Parzi may read the file, and the
     address stays the same, so nothing else would try once more. The number in
     the address only makes it a new request; the file is the same. */
  const RETRY = [250, 1000, 4000, 15000];
  let tries = 0;
  let again: ReturnType<typeof setTimeout> | undefined;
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
  $: follow(bg);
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
  onDestroy(() => {
    clearTimeout(fallback);
    clearTimeout(again);
  });
</script>

<div class="backdrop">
  {#if shown}
    <div
      class="art"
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

    /* The band fades in under the tabs on Home. Dimmed, it starts at full
       strength, so the title bar sits on the same glass as the card below. */
    -webkit-mask-image: linear-gradient(to bottom, rgb(0 0 0 / var(--art-top)) 0, black 28%, black 55%, transparent 100%);
    mask-image: linear-gradient(to bottom, rgb(0 0 0 / var(--art-top)) 0, black 28%, black 55%, transparent 100%);
    /* An even curve: the app's sharp ease-out would clear the picture in
       the first few frames, which reads as a cut. */
    transition:
      opacity var(--dur-slow) var(--ease-even),
      --art-top var(--dur-slow) var(--ease-even);
  }
  .art.dim {
    --art-top: 1;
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
    background: color-mix(in srgb, var(--bg) 60%, transparent);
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
  /* An even shade, and over it a darker top so the tabs read on Home. The
     top goes when the picture is dimmed: behind a session or file the
     title bar and the card then sit on the same glass, so the open tab is
     the card's colour. */
  .shade {
    position: absolute;
    inset: 0;
    background: color-mix(in srgb, var(--bg) 30%, transparent);
  }
  .shade::before {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(to bottom, color-mix(in srgb, var(--bg) 72%, transparent), transparent 55%);
    transition: opacity var(--dur-slow) var(--ease-even);
  }
  .dim .shade::before {
    opacity: 0;
  }
  /* Full window: the picture fills Home, with an even shade so the tabs,
     the composer and the cards stay readable over it. */
  /* Full window, on Home and behind sessions alike; as a band it stays a
     band everywhere, as Appearance says. */
  :global(html[data-art-fill="full"]) .art {
    height: 100%;
    -webkit-mask-image: none;
    mask-image: none;
  }
  /* A light theme gets no veil: a wash of white only fogs the picture.
     Text over it reads by its own colour instead (App.svelte), and the
     dither blends into the picture's tones rather than greying it. */
  :global(html[data-tone="light"]) .shade,
  :global(html[data-tone="light"]) .shade::before {
    background: none;
  }
  /* No white fade on a light theme: fading the picture into a near-white
     ground reads as a vignette. The band runs at full strength under the
     tabs and ends on a short fade; behind a session its veil is light, so
     the blurred picture still shows through the glass. */
  :global(html[data-tone="light"]) .art {
    --art-top: 1;
    -webkit-mask-image: linear-gradient(to bottom, black 0, black 84%, transparent 100%);
    mask-image: linear-gradient(to bottom, black 0, black 84%, transparent 100%);
  }
  :global(html[data-tone="light"][data-art-fill="full"]) .art {
    -webkit-mask-image: none;
    mask-image: none;
  }
  :global(html[data-tone="light"]) .veil {
    background: color-mix(in srgb, var(--bg) 30%, transparent);
  }
  :global(html[data-tone="light"]) .grain {
    mix-blend-mode: soft-light;
    opacity: min(1, calc(var(--dither, 0.055) * 3));
  }
  :global(html:not([data-tone="light"])[data-art-fill="full"]) .shade {
    background: color-mix(in srgb, var(--bg) 38%, transparent);
  }
  :global(html:not([data-tone="light"])[data-art-fill="full"]) .shade::before {
    background: linear-gradient(to bottom, color-mix(in srgb, var(--bg) 55%, transparent), transparent 22%);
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
