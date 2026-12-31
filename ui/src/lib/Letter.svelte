<script lang="ts">
  import EventCard from "./EventCard.svelte";
  import { letterHead } from "./letters";
  import { mdHtml, richReady } from "./md";
  import { sessionLinks } from "./sessionLinks";

  /** A message between two sessions, or word of something this one waited for. */
  export let who = "";
  export let sent = false;
  export let text = "";
  export let time = "";

  const links = sessionLinks();
  $: title = links?.title(who) ?? "";
  $: head = letterHead(who, sent, text, title);
</script>

<EventCard icon={head.icon} {time} open={head.open}>
  <svelte:fragment slot="line">
    {head.before}
    {#if head.name}
      {#if links && title}
        <button class="name" on:click={() => links.open(who)}>{head.name}</button>
      {:else}<b>{head.name}</b>{/if}
    {/if}
    {head.after}
  </svelte:fragment>
  <div class="msg">{@html mdHtml(head.body, $richReady)}</div>
</EventCard>

<style>
  .name {
    padding: 0;
    background: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }
  .name:hover {
    text-decoration: underline;
  }
  b {
    font-weight: 600;
  }
  .msg {
    max-height: 320px;
    overflow-y: auto;
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }
</style>
