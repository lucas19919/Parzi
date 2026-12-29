<script lang="ts">
  import { onMount } from "svelte";
  import { notices } from "../api";
  import { noticePrefs, setNoticePref, type NoticePrefs } from "../notices";
  import Switch from "./Switch.svelte";
  import "./shared.css";

  /** What Parzi tells the person while they are in another app. */
  export let notify: (msg: string, err?: boolean) => void = () => {};

  const ROWS: { name: keyof NoticePrefs; label: string }[] = [
    { name: "needs", label: "When an agent needs you" },
    { name: "ends", label: "When an agent finishes or fails" },
    { name: "sound", label: "Sound" },
  ];

  /** Null: this system has none of Parzi's. */
  let allowed: boolean | null = null;
  const check = () => notices.allowed().then((a) => (allowed = a)).catch(() => {});

  async function test() {
    const told = await notices
      .show({
        id: "test",
        session: "",
        title: "Parzi",
        lines: ["This is how an agent reaches you.", "You can answer its questions right here."],
        buttons: [],
        reply: "Your answer",
        stays: false,
        sound: $noticePrefs.sound,
        anyway: true,
      })
      .catch(() => "off" as const);
    if (told !== "sent") notify("Windows did not show it.", true);
    void check();
  }

  onMount(() => {
    void check();
    const un = notices.onClick((c) => {
      if (c.id === "test" && c.action === "reply") notify(c.text.trim() ? `Your answer arrived: ${c.text.trim()}` : "Your answer arrived, but it was empty.");
    });
    return () => void un.then((f) => f()).catch(() => {});
  });
</script>

<!-- Back from Windows' settings, it may be allowed now. -->
<svelte:window on:focus={check} />

<div class="pref-section">
  <div class="rows">
    <div class="row row-title"><span>Notifications</span></div>
    {#if allowed === false}
      <div class="row">
        <span class="row-label">Windows is blocking Parzi's notifications</span>
        <span class="row-ctl auto"><button class="btn" on:click={() => notices.systemSettings().catch((e) => notify(String(e), true))}>Open Windows settings</button></span>
      </div>
    {/if}
    {#each ROWS as r (r.name)}
      <div class="row">
        <span class="row-label">{r.label}</span>
        <span class="row-ctl auto"><Switch on={$noticePrefs[r.name]} title={r.label} on:toggle={() => setNoticePref(r.name, !$noticePrefs[r.name])} /></span>
      </div>
    {/each}
    <div class="row">
      <span class="row-label">Go to the next agent waiting for you</span>
      <span class="row-ctl auto">Ctrl+Shift+N</span>
    </div>
    {#if allowed !== null}
      <div class="row">
        <span class="row-label">Try it</span>
        <span class="row-ctl auto"><button class="btn" on:click={test}>Send a test</button></span>
      </div>
    {/if}
  </div>
</div>
