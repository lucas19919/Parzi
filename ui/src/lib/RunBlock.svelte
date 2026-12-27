<script lang="ts">
  import WorkRun from "./WorkRun.svelte";
  import TestCard from "./TestCard.svelte";
  import ToolPictures, { picturesIn } from "./ToolPictures.svelte";
  import { testRunOf, type TestRun } from "./testRuns";
  import type { RunPart, ToolItem } from "./timeline";

  /** A stretch of work, with the test result it ended in kept in view
   *  when it folds, and the pictures it made if the turn doesn't show them. */
  export let blocks: RunPart[] = [];
  export let live = false;
  export let waiting = false;
  export let session = "";
  export let pictures = false;

  /** The last finished test run among the steps. */
  function lastTestRun(tools: ToolItem[]): { run: TestRun; command: string } | null {
    for (let i = tools.length - 1; i >= 0; i--) {
      const t = tools[i];
      if (t.running || !t.output) continue;
      const run = testRunOf(t.output);
      if (run) return { run, command: t.cmd ?? "" };
    }
    return null;
  }

  $: items = blocks.flatMap((p) => (p.kind === "group" ? p.items : []));
  $: tests = lastTestRun(items.filter((t) => t.kind === "run"));
</script>

<WorkRun {blocks} {live} {waiting} />
{#if tests}<TestCard run={tests.run} command={tests.command} />{/if}
{#if pictures}<ToolPictures {session} paths={picturesIn(items.map((t) => t.output ?? ""))} />{/if}
