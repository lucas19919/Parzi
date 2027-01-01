<script context="module" lang="ts">
  let seq = 0;
</script>

<script lang="ts">
  import { PROVIDER_MARKS, markBody } from "./providerMarks";

  export let provider: string;
  export let size = 14;
  export let mono = false;

  const uid = ++seq;
  $: mark = PROVIDER_MARKS[provider];
  $: body = mark ? markBody(provider, mono, uid) : "";
</script>

{#if mark}
  <svg
    width={size} height={size} viewBox={mark.viewBox} aria-hidden="true"
    class="mark" fill={mono ? "currentColor" : mark.fill} fill-rule={mark.fillRule}
  >{@html body}</svg>
{/if}

<style>
  .mark { display: block; flex: none; }
</style>
