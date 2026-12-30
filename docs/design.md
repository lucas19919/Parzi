# How Parzi looks

The look in one line: **a quiet sheet over a picture you chose, with the words
doing the work.** Parzi is where you read what agents did and tell them what is
next, so the interface steps back and the text steps forward.

`ui/src/theme.css` holds the values. `npm run lint:tokens` checks the rules
marked with *.

## The rules

1. **Two things have an outline: the sheet and the open top tab.** Always
   `--rim`, on every solid theme. Over a wallpaper the glass has none. *
2. **On the sheet, one soft step, never an outline.** A line (`--edge`) only
   parts equals: table rows, the side pane and its sections. *
3. **Four layers at most:** window, sheet, a box on the sheet, a control in the box. A
   box never holds a box.
4. **A shadow means it floats** and will go away: menus, popups, a dragged tab.
   Anything that stays has none. *
5. **Blur only what floats over something that moves.** The picture behind a
   session is already blurred once. *
6. **Colour is information.** The accent marks what you press, what is chosen and what
   waits for you; green and red mean done and failed. There is no amber. Agent logos keep
   their colours in the setup only. Done is a plain grey check.
7. **One size to read, two around it.** Replies are 14 at a wide line height;
   the interface is 13 and 12. Weight 600 is for titles and the one main button.
8. **One main button on a screen,** filled with the accent. The rest are a wash.
9. **Text never moves under the reader.** Things open around it or over it.
10. **Say it short.** A label, not a sentence. A logo instead of a label where
    the logo is known.

## The pieces

| For | Use |
| --- | --- |
| The sheet: session, page, side pane | `.sheet` |
| A tab in the top bar | `.top-tab` |
| Raised glass, and the same floating with a shadow | `.glass`, `.float` |
| A row in a menu or list | `.opt`, `.opt.sm` in long lists; `.at` where the pointer or keyboard is, `.on` what is chosen |
| A button | `.btn`, `.btn.sm`, `.btn.primary`, `.btn.danger`, `.icon-btn` |
| A tick box | `input[type=checkbox]`, or `.tick-box` inside a button |
| The way to the end of a thread | `.nub` |
| The side pane's handle | a bar in `--faint`, like the dots across the thread; `--muted` under the pointer, as they are |
| Code | `.codeblock`: a first row with the language and Copy; `.one` for a single line, `.bare` for plain output |
| A popup menu | `.pop`, `.menu-pop` |
| A settings card | `.rows` with `.row` inside a `Page` |
| Tabs of a page or popup | `.page-tabs`, 8px in from the page's top and side, 8px apart |
| A section of the side pane | `InfoCard`: a line across the pane, joined to the split; no card |
| A card in the text | `--well` with `--radius` |
| Corners | `--radius` for a box on the sheet, `--radius-ctl` for controls and anything inside a box, `--radius-sm` for marks and what sits inside a control |
| Line height | `--lh` for the interface, `--lh-read` for text |
| Motion | `--dur-fast` a press, `--dur` a change of state, `--dur-move` something moving, `--dur-slow` a change of scene |

## The palette

A theme sets six colours. With what is made from them, this is all there is; the lint
turns down any other. *

| | |
| --- | --- |
| Surfaces | `--bg` window, `--card` sheet, `--raised` box, `--top` control. Each is a step lighter than the one under it, on every theme, about 4 in lightness (L*) |
| Under the pointer | `--hover` a row, `--press` a control |
| Inks | `--text` words, `--muted` quiet words and meters, `--faint` marks: dots, scrollbars, an empty tick box |
| Line | `--edge` |
| Accent | `--accent`, with `--on-accent` for words on it and `--mark` for a highlight |
| Links | `--link`, a blue of its own in every theme, because the accent can be grey |
| States | `--ok` done, `--bad` failed |

Over a wallpaper the surfaces turn to glass: `--surface`, `--surface-raised` and `--well`
are the same colours, seen through.

Code uses these too: ink, the values in the accent, comments in `--muted`.

## Themes

- **Four, and no light or dark switch:** Journal (the default), Tokyo and Midnight are
  dark, Newspaper is light. They live in `paths.rs`.
- A light theme starts low enough to leave room for its top layer, which is white.
- **Ink is soft.** No light theme uses black for text or for a filled button.
- **Over a wallpaper** the sheet turns to smooth glass and the picture keeps its
  own brightness.

- **Meters are ink** (`--muted` on `--edge`).
- **One font for everything,** what the agent writes included. The code font is for
  code, commands and paths only.
- **One line for text.** A box goes to the edge of its column. A control sits
  `--pad` (8px) in from the box and has `--pad` inside, so its text and the box's
  own text both start at `--inset` (16px). `--hang` reaches a control out to there.
  In a chat, plain text sits at `--inset` from the composer's edges.
- **A box holds rows, not more boxes.** Only a field or a button in it has a fill.

## The code

- A look is defined once, in `theme.css`. A component adds only its layout.
- A comment is two lines at most and says why. `node scripts/lint-comments.mjs`
  checks it.
