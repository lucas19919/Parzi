<!-- The frame of every full page in the session area, so a title and a card sit in the same
     place on all of them. -->
<div class="page">
  <nav class="page-bar"><slot name="bar" /></nav>
  <div class="scroll">
    <div class="column"><slot /></div>
  </div>
</div>

<style>
  .page {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* The tabs sit as far from the top as from the side, level with the side
     pane's first heading. BackCorner does the same opposite. */
  .page > .page-bar {
    padding: calc(var(--space) * 2);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* Behind a page the picture is blurred already: cards that scroll stay
       plain glass rather than re-blurring on every frame. */
    --blur: none;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: calc(var(--space) * 6);
    width: 100%;
    min-width: 0;
    max-width: calc(var(--read) + var(--space) * 16);
    margin: 0 auto;
    padding: calc(var(--space) * 6) calc(var(--space) * 8) calc(var(--space) * 8);
  }
</style>
