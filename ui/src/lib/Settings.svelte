<script lang="ts">
  import Page from "./Page.svelte";
  import GeneralSection from "./settings/GeneralSection.svelte";
  import ProvidersSection from "./settings/ProvidersSection.svelte";
  import ConnectionsSection from "./settings/ConnectionsSection.svelte";
  import AppearanceSection from "./settings/AppearanceSection.svelte";
  import ProjectsSection from "./settings/ProjectsSection.svelte";
  import Setup from "./Setup.svelte";
  import { toast } from "./toast";

  export let section = "general";
  export let onReport: () => void = () => {};

  const SECTIONS = [
    { id: "general", label: "General" },
    { id: "setup", label: "Setup" },
    { id: "projects", label: "Projects" },
    { id: "providers", label: "Providers" },
    { id: "connections", label: "Connectors" },
    { id: "appearance", label: "Appearance" },
  ];

  /** The setup opens at its server form when Remote sent the person there. */
  let server = false;
  $: if (section !== "setup") server = false;
  function setupRemote() {
    section = "setup";
    server = true;
  }

  const notify = (msg: string, err = false) => toast(msg, err);
</script>

<Page>
  <div slot="bar" class="sections page-tabs" role="tablist" aria-label="Settings sections">
    {#each SECTIONS as s (s.id)}
      <button role="tab" aria-selected={section === s.id} class:active={section === s.id} on:click={() => (section = s.id)}>
        {s.label}
      </button>
    {/each}
  </div>
  {#if section === "projects"}
    <ProjectsSection {notify} />
  {:else if section === "providers"}
    <ProvidersSection {notify} />
  {:else if section === "connections"}
    <ConnectionsSection which="apps" {notify} />
  {:else if section === "appearance"}
    <AppearanceSection {notify} />
  {:else if section === "setup"}
    <Setup {server} on:close />
  {:else}
    <GeneralSection {notify} {onReport} on:setupRemote={setupRemote} />
  {/if}
</Page>
