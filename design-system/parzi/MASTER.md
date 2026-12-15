# Parzi Design System — MASTER

> Single source of truth for every agent touching `ui/`.

## Product

Parzi is the agent harness and the browser. Local-first, keyboard-first.
Silent failures are bugs, so every action toasts success or error.

## Tokens (`ui/src/theme.css` `:root`)

A theme sets four colors: `--bg`, `--text`, `--accent`, and `--panel` (empty
panel means text at 6% over the background). Muted, line, faint, hover,
selected, and link are mixed from those in `theme.css`. `--ok` `--warn`
`--bad` are fixed status colors. No hex in a `<style>` block.
`user.css` loads last and may override any token. Charts are the `viz`
components, which style with the tokens directly; there is one chart style.

Spacing is `--space` (4px). Legal steps are 1, 2, 3, 4, 6, and 8 times that.
Icons come only from `Icon.svelte`, at two sizes: 16, and 12 for the small
marks in a dense row (14 is gone: no drawing can be crisp at it). Each size has
its own drawing, made by `scripts/icons.mjs` from Lucide or drawn there, with
a 1px line that always falls on a whole pixel and every icon centred on the
same pixel (11px across at 16, 9px at 12). The window buttons are icons from
the same set. `tests/icons-grid.test.ts` checks both rules; `snapIcons` keeps
the top bar's icons on whole pixels when tab widths shift them.
Logos and letter badges are 28 in a list row, so the glyph inside is 16.
Motion has four lengths, all tokens: `--dur-fast` (60ms, a press), `--dur`
(140ms, a change of state), `--dur-move` (280ms, a pane resizing, a block
sliding open), `--dur-slow` (480ms, the backdrop, a view arriving), mirrored in
`lib/motion.ts`. Only loops (spinners 0.8s, loading sweeps 1.4s) set their own.
Disabled and switched-off rows are `--disabled` (0.5) everywhere.
Text greys are `--text`, `--muted` and `--faint`; never an opacity on text.
Weights are 400 (reading), 500 (labels, controls) and 600 (titles, emphasis);
`b`, `strong`, `th` and headings are 600, and 700 is not loaded.
Shadows are `--shadow-float` (menus, popovers, the find bar, toasts, a dragged
tab) and `--shadow-knob` (switch and slider knobs).
Control heights are `--h-sm` (24), `--h` (28), `--h-row` (36), `--h-row-lg` (46).
Popovers sit at `--z-pop`, tooltips at `--z-tip`.

Corners go by what a thing is, not where it sits or how big it is:

| What | Radius |
|---|---|
| Boxes: cards, panes, popovers, menus, tooltips, toasts, code blocks, images, tables | `--radius` (12px) |
| Controls: buttons and icon buttons of any size, tabs, inputs, rows, chips | `--radius-ctl` (8px) |
| Marks drawn inside text or a control: inline code, kbd, citation and file links, progress and usage tracks, swatches, checkboxes, favicons and thumbnails in a row | `--radius-sm` (4px) |
| Dots, knobs, spinners | `50%` |
| Only the switch and the slider track | `999px` |

A box that wants softer or sharper corners is a bug, not a variant.
`lint-radii.mjs` checks the rendered page against this table.

Outlines are for surfaces that float or sit straight on the wallpaper: the
stage and page cards, the side pane card, popovers, menus, tooltips, toasts,
the find bar and dialogs. Everything inside them, controls and inline cards
alike, shows its shape by fill alone (`--fill`, `--hover`, `--selected`), and
a focused field fills rather than rings. The open tab in the title bar sits on
the wallpaper too: it is the card's glass (`--surface`) with the card's edge,
and on Home the composer's glass, which has none (2026-12-15). Every divider (the
side pane's edge, row rules, menu separators, the title bar's rule) is the
outline colour, `--edge`; `--line` is for tracks and fills, never a line.
`lint-radii.mjs` rejects an outlined control.

### Fills and lines, by role (2026-12-15)

One token per role, everywhere. Pick the row, not a colour.

| Role | Token |
| --- | --- |
| Card or pane on the wallpaper (session card, side pane, file) | `--surface`, edge `--edge`, no blur |
| Composer, and Home's open tab (always the same fill) | `--surface-float`, edge `--edge`, blur; its tint (`--float-mix`) is worked out per theme in theme.ts so it stands off the ground 1.3× on dark themes and 1.16× on light ones |
| Menu, popover, tooltip, toast, find bar | `--surface-raised`, edge `--edge`, blur, `--shadow-float` |
| Dialog on the scrim (setup, image viewer) | `--panel`, edge `--edge` |
| Open tab in the title bar | what it opens onto: `--surface` + `--edge` (on Home `--surface-float`, blur) |
| Tab under the pointer | `--surface-hover` |
| Quiet control or row under the pointer, keyboard cursor in a list | `--hover` |
| Filled control (button, chip, code tools) | `--fill`, under the pointer `--fill-hover` |
| Text field, search box, segmented track | `--fill`, focused `--selected`; never a ring |
| Something picked (segment, menu item, tile, filter) | `--selected`; an accent edge only on a picture or a mark |
| Every divider and outline | `--edge` |
| Progress and usage tracks | `--line` (the only use of `--line`) |


Text has four roles, global classes in `theme.css`. Use the class and set no
font size, weight or colour next to it:

| Role | Class | Size / weight / colour |
|---|---|---|
| Page title, section title | `.t-page`, `.t-section` | 14 / 600 / text |
| Label | `.t-label` | 13 / 500 / text |
| Hint | `.t-hint` | 12 / 400 / muted |
| Group label in a list | `.t-group` | 11 / 600 / muted |

Position gives the hierarchy, so a page title and a section title match. In
Settings the tabs are the page title and `.row-title` is the section title.
A card with one row has no `.row-title`: the row's label is the title, with a
`<small>` only for a state the label doesn't say (Not linked), so titles never
stack. Nothing divides a card's rows;
the glass shows the card (2026-12-14).

`npm run lint:tokens` runs in CI. It rejects raw px spacing, radii and font
sizes off the rules above, other font weights, hex outside `theme.css`,
`var()` of anything undefined, and tokens nothing uses.

Appearance UI (`settings/AppearanceSection.svelte`) edits the four input
colours, type and the one home backdrop picture (plus which slice of it
shows, `--bg-y`). Edits preview through inline vars (`lib/theme.ts`
`previewTheme`), persist after 400 ms, then the authoritative stylesheet
from Rust replaces the preview (`applyThemeCss` always clears inline
vars). Theme packs live in `~/.parzi/themes/<slug>/`; a pack without art
keeps the current backdrop. Surfaces are solid `--panel` on `--bg`, with one
exception the person chooses: on Home the wallpaper shows as a band across the
top or the full window, and the cards and composer over it are frosted glass
(the only `backdrop-filter` in the app). That lives in `App.svelte` under
`.over-art`, keyed by `html[data-art-fill]`, which `lib/theme.ts` sets from
the theme.

## Layout

- Top bar (44px): settings (the hamburger), sessions, tabs, window controls. The
  bar is the drag region.
- Tabs are sessions and pages. Settings and Sessions open inside the session,
  with a back arrow at the top right, and the session column stays. Both render
  through `Page.svelte`, which owns every position: the bar, a title or tab's text
  edge (28px), the 840px column and an optional rail on the same text edge. Pages
  fill its slots with `.rows` cards from `theme.css` and set no positions themselves.
  Drag reorders tabs (pointer events,
  not HTML5 drag, which WebView2 hands to the file-drop handler);
  Ctrl+Shift+←/→ moves the focused tab. A session tab shows the thread card
  and the docked composer; an empty draft shows the composer centred.
- Each page tab owns a native WebView2 child that stays alive while hidden,
  so switching tabs never reloads. It fills everything under the address bar
  (back, forward, reload, address, pin); F11 or a page's own
  fullscreen hides all chrome. Any HTML overlay above it (popovers) registers
  in `lib/overlay.ts` so the page hides while the overlay is open.
- No white flashes: a page webview starts in the theme background, and the
  slot under it takes the page's own background colour (read after each
  load), so switching tabs never shows a mismatched frame. Restored page
  tabs are created hidden in the background shortly after startup.
- Address suggestions (`SuggestList.svelte`): search row, DuckDuckGo
  phrases, then history/bookmark matches; inline completion selects the
  completed part. Over a page, the native view hides while the list is open
  and a JPEG snapshot of the page (taken on focus) stands in for it.
- An empty session tab is Home: the composer. New tab and the Home button land here.
- Ctrl+P and Ctrl+K open Sessions inside the session (the same list as the
  sessions button). Settings opens in the session (Ctrl+,). Markdown opens in
  a floating file card to the right of the session sidebar, under the top bar,
  with the same outline and a resize grip. The note is the card, not a frame
  inside it, and the lines wrap. Its top-right button toggles it. Open file
  starts in the project folder.

## Components (states: default / hover / active / focus-visible / disabled)

- Projects live in the composer's project menu, nowhere else. The menu lists
  each project (click to work there), Make-this-folder-a-project, New
  project, and No project. Deleting is a trash button on the project row
  itself: first click arms ("Sure?"), second removes the project record
  (its notes stay in the vault). There is no notes UI: notes are vault
  files for agents (`projects/<slug>/<name>.md` plus plan notes). A note
  link opens that file in the file column.
- Composer: one evenly padded box. The textarea sits above a quiet row:
  model, effort, and permission as plain text on the left; a browser icon,
  attach, and send on the right. Send is the arrow, with no circle, and it
  takes the text color once there is text. The browser icon turns the box
  into the web search in place, at the same size (Tab does the same on a new tab). Above
  the box, "Let's build in {project} on {branch}" is plain text and opens the
  same pickers. `/` opens commands, `@` lists files. Esc stops a run.
- Buttons: `.btn` is the one button, a fill (`--fill`, text color, no
  border, `--fill-hover` on hover). `.primary` is the accent fill with the background
  as its label, `.danger` the bad outline. `.icon-btn` is the one square icon
  button and `.tin` the one text input. Every button presses (scale 0.97).
- Model picker: one list sized to its content. Search, Starred
  (set in Settings › Providers), then each ready agent's models under its
  name, and agents that are not set up last. Opens from its button.
- Popovers go through `lib/popover.ts` (portal, placement, outside click, Esc).
- Thread: user bubbles right (`--radius`), tool stacks (running / ok / failed with
  output), reasoning rail, code blocks (ext badge, lines, copy, gutter, diff
  tint, 30-line clamp), per-message copy under the message.
- Icons come from `lib/icons.ts` through `Icon.svelte`; no inline SVG paths
  in components, the window controls included.
- Edges (gridlines pass, 2026-12-14, Lucas with Claude): the window frame's
  line is 17px of ink from either window edge (the menu's glyph on the left,
  the close glyph on the right), so the top bar has `--gap` padding at both
  ends. In the side pane, section titles, values and the Context and Details
  text share one text line (16px into the card), icons centre on one column
  whose box starts on that line, and everything trailing ends on one line
  (16px), chevrons included: their 12px box is pulled out by the 3px around
  the glyph. In the reading column, boxes (code blocks, tables, cards, the
  composer) share the text's edge, as in a chat; their contents sit inside.
  The Sessions page puts its group titles on the icon column's edge, the
  search icon in the row icons' column, and its last column on the line where
  "New" ends.
- Toasts (`lib/toast.ts`): every save, apply and failure. No silent failures.

## Accessibility (non-negotiable)

- SVG icons only — no emoji-as-icon (⚡-style glyphs render as emoji on mobile).
- Semantic elements: real `<button>` for leaf actions; `role=tab`/`role=button`
  on a div only when nesting forbids buttons (a tab contains its close button).
- `transition:fade|local` inside `{#each}` blocks — never global list transitions.
- `cursor: pointer` on all clickables; visible `:focus-visible` rings.
- `prefers-reduced-motion: reduce` kills animation (state stays correct).
- Live counts need context ("3 live", not "3"); badges never color-only
  (tier text, status text accompany dots).
- Text reflows: ellipsis + title/full-value path; chips wrap.

## Anti-patterns (instant reject in review)

- `backdrop-filter` anywhere but the Glass cards over the Home wallpaper.
- Dead controls: every visible button and command has a handler.
- Hardcoded hex where a token exists; spacing or radii off the `--space` / `--radius` scale.
- Silent catch blocks in UI code; missing toast on failure paths.
- `unwrap()` in Rust outside tests; secrets in logs; unbounded lists
  without caps (200 files, 50 rows, 8 attachments, 12k chars).
- Copy-pasted provider code instead of extending the `Provider` trait.

## Pre-delivery checklist (run before calling UI done)

- [ ] Keyboard: tab order sane, arrows+enter in every menu/popup, Esc closes
- [ ] Every button has hover + active + focus-visible + disabled states
- [ ] Toasts on all save/apply/fail paths; startup failure toasts, never blank
- [ ] Narrow window (960px min): no overflow, ellipsis holds, menus flip
- [ ] Reduced-motion pass: `prefers-reduced-motion` respected
- [ ] No new fullscreen blur; `npm run build` clean; bundle size not regressed
