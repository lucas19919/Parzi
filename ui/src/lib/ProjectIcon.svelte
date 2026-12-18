<script lang="ts">
  import { projectGlyph, projectTint } from "./projectLook";

  /** A project's icon: a rounded square with its initial or chosen
   *  characters, tinted with its colour (projectLook.ts). `sm` sits where a
   *  16px icon would, in menus and lines; `md` heads a project in Settings. */
  export let title = "";
  export let color: string | null | undefined = undefined;
  export let icon: string | null | undefined = undefined;
  export let size: "sm" | "md" = "md";

  $: tint = projectTint(color);
  $: glyph = projectGlyph(title, icon);
</script>

<!-- An <i>, not a <span>: rows style their spans as text (a title row's are
     its heading), and the icon keeps its own size and colour anywhere. -->
<i class="project-icon {size}" class:tinted={!!tint} style:--tint={tint || null} aria-hidden="true">{glyph}</i>

<style>
  .project-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--selected);
    border-radius: var(--radius-sm);
    color: var(--text);
    font-style: normal;
    font-weight: 600;
    line-height: 1;
    user-select: none;
  }
  .project-icon.sm {
    width: calc(var(--space) * 4);
    height: calc(var(--space) * 4);
    font-size: var(--fs-xs);
  }
  .project-icon.md {
    width: var(--h-sm);
    height: var(--h-sm);
    border-radius: var(--radius-ctl);
    font-size: var(--fs-sm);
  }
  .tinted {
    background: color-mix(in srgb, var(--tint) 28%, transparent);
    color: color-mix(in srgb, var(--tint) 70%, var(--text));
  }
</style>
