# Changelog

What changed, in plain words, newest first. Add a line under **Unreleased**
with each change people would notice. A dev build shows the Unreleased list;
a full release moves it under its version. See `docs/releasing.md`.

## Unreleased

## 2.2.4 (2027-01-02)

- The file reader only reads again: editing and saving files in it is gone, because it could lose or overwrite changes. Highlights and notes stay.
- Moving or swapping tabs no longer hides a session behind a web page. Web pages have no side pane, so a page there moves to main instead of swapping.
- A wait goes on after a restart even when GitHub can't be reached at first, and tells the agent about checks that failed while Parzi was closed.
- An agent still at work is told when you stop its wait.
- Dev servers an agent leaves running show in the session's running list again, with a button to stop them.
- OpenCode, Grok and Cursor start while you type in an open session, so the answer begins sooner. Before, only Antigravity did.
- An agent that quits while it starts is started once more instead of failing your message.
- Deleting a session also removes its scratch folder when that is empty.
- Less memory: no agent or web page is started when Parzi opens, an idle agent is closed after 10 minutes (Antigravity stayed for an hour), and fewer web pages and chats are kept ready.
- Removed: the gateway for phones and device pairing (`parzi gateway`, `parzi devices`). Linking a server over SSH is unchanged.
- Removed: moving project plans and themes over from versions before 2.0. The files stay where they are.
- Removed code nothing used any more, and a 1.6 MB test picture that shipped with the app.

## 2.2.3 (2027-01-01)

- Added a Back button in the file viewer header (both Main file tabs and side-pane files) beside "Open in file explorer".
- Refreshed the Parzi app icon, favicons, and site mark to the new Split Frame Minimal Block logo (warm ivory main bar and terracotta side-pane bowl on matte obsidian).
- Fixed inline subagent rows for Antigravity and native subagents: read PascalCase `Role`/`Prompt`/`TypeName`/`Model` fields (falling back to a short prompt summary) and inherit the parent session's provider logo and model when the subagent uses the default/inherited model.
- Kept the docked composer and side-chat composer as true frosted glass in sessions so they match the session card's wallpaper tint instead of rendering as an opaque solid box.

## 2.2.2 (2027-01-01)

- Removed the outer outline from the model capability hover card (matching Parzi's borderless glass popups) and added spacing between rows in the model picker and popup menus.
- Fixed session threads occasionally getting stuck and refusing to scroll down: moved `container-type: size` off the scroll container onto its wrapper, removed Chromium display-locking (`content-visibility: hidden` / nested `content-visibility: auto`) from threads, used `overflow: clip` on outer stage shells, and cancelled overlapping scroll restores.
- Move a working agent to the side pane (`Ctrl+Shift+M`, tab drag, or right-click `Move to side pane`) even when it is your only tab, immediately opening a fresh Main chat beside it, and removed the Browser/Files/Terminal pills below the Home composer.
- Moved Session info out of the pinned sidebar tab into a regular closeable `Session` app in the side pane launcher (still opens with `Ctrl+J`), so sessions start clean and full-width with no forced sidebar.
- Made chat text calmer and easier to scan: tighter editorial column width (`704px`), airier `1.7` line height, softer body ink with crisp headings and bold lead-ins, subtle chapter dividers before `##` sections, gentle fade-in on newly streamed blocks, quieter list markers and `Worked` fold lines, and wider spacing between turns.
- Required `state` on `plan_write` step items in the tool schema so models using strict schema generation keep step states intact.
- Smoothed scrolling and motion: throttled scroll follower measurement with `requestAnimationFrame` and cached footer padding, and tightened sheet/pane slide transitions.
- Simplified inline subagent rows to a single thin full-width bar (provider logo and title on the left, model name and arrow on the right, click anywhere to open in the side pane), unified in-thread widget fills and margins (`--well`, full column width), and removed the scroll-to-bottom button above the composer.

## 2.2.1 (2027-01-01)

- Stripped the floating swap button and tooltip from the side pane notch so only the quiet handle stays (swap remains on `Ctrl+Shift+X` and tab right-click).
- Added Back buttons on Main Terminal, Files, and Browser tabs so you can return cleanly to New session, and stopped stale terminal tabs from persisting across restarts.
- Fixed Antigravity provider icons breaking across the window when tabs collapsed in the top bar (switched monochrome Antigravity mark to a clean single vector path and scoped SVG IDs per instance).
- Eliminated top bar and side pane tab jumping on hover, resize, and drag: compact tabs now share equal widths with hysteresis, keep non-busy icons collapsed cleanly, fade titles under an overlaid close button with zero layout shift, hide titlebar scrollbars, and remove drag transition lag and drop-pill reflow.

## 2.2.0 (2027-01-01)

- Dynamic Main and Side workspace: drag tabs between Main and Side, swap panes with `Ctrl+Shift+X` or the side handle, right-click any tab to move, swap, or close others, and double-click the side handle to maximize or restore.
- Launch Browser, Files, or Terminal directly from the Home screen as full Main tabs, and collapse narrow tab icons cleanly until hovered.
- Model capability hover cards in the model picker showing provider, context size, and Image, PDF, Audio, Video, Reasoning, and Tools support.
- Inline subagent progress widgets inside the thread with one-click side-pane peek, and collapsible helper subsessions in the Sessions manager (`Ctrl+P`) that surface automatically when searching.
- Markdown passage highlighting with inline notes and quick Edit/Preview in the file reader, plus cleaner Plan view, minimal Queued prompt cards, and shorter, quieter desktop notifications (10-word cap, silent on quick runs and child helpers).
- Fixed Antigravity Omnibar plan limit rings, rewind resetting session status cleanly so the next message sends immediately, side-by-side image alignment, and OpenCode parallel sessions using ephemeral ports (`--port 0`).

## 2.1.6 (2026-12-31)

- Agents can wait for a pull request to merge, for CI, or for any command to succeed. Parzi does the watching and wakes the agent, so a long wait no longer breaks off, and waits for GitHub go on after a restart.
- A card over the message box shows what an agent waits for, how far it is and for how long, with a button to stop it.
- When sessions or side chats message each other, the chat shows who wrote what, on both sides.
- A question you answered stays in the chat as one line with your choice and the time.
- "Save to projects" under a reply is gone.

## 2.1.5 (2026-12-31)

- A command an agent runs is no longer stopped after two minutes: it moves to the background and the agent hears its id. A limit the agent sets itself still holds.
- Agents can ask for only the last lines of a command's output, and long output reaches Antigravity in one go.
- After Parzi was closed, an agent that asks for a command it left running is told so and sees its last output.

## 2.1.4 (2026-12-30)

- Going from one tab to another is quick again, also between long chats, and the pointer no longer flickers.
- Antigravity can open the files Parzi keeps for a session, instead of being refused. Parzi now runs the Antigravity app itself when it is installed (1.6.5 or newer), which also starts faster.
- A plan keeps its distance from the message box when the side pane or a file opens beside the chat.
- The dots beside a chat sit as far from the edge as the side pane's notch, and the one you are at has the notch's colour.

## 2.1.3 (2026-12-30)

- Opening the session manager no longer makes the whole window bounce.
- Sending the first message from Home no longer makes the card rise, drop and rise again. Switching tabs while the card moves turns it around where it is.

## 2.1.2 (2026-12-30)

- Journal's buttons and marks are a warm orange instead of blue. Links stay blue, and the other themes keep their colours.
- Setup is second in Settings now, and all of it works like the agent tiles: click Claude Code, Codex or Projects once to bring them over, and link a server by typing `you@your-server`. It asks for a password only if the server wants one.
- The card slides back down when it closes instead of fading away, with what was on it. On Home the side pane opens and closes as part of that same slide, rather than sideways across it.
- Drag the side pane's notch to resize it. A click still collapses it.

## 2.1.1 (2026-12-30)

- Opening a session, a file or Settings slides the card up smoothly from below. The white flicker at its edges is gone, and the message box no longer blinks on the way.
- Links in text are blue again, in every theme.
- A new version reaches Windows without waiting for the Mac build, and the other way round.

## 2.1.0 (2026-12-30)

- A new look, calm like a journal. Four themes: Journal (warm and dark, the new default), Tokyo and Midnight (pitch black) are dark, Newspaper is light. Whoever is on Graphite or the old Light moves to Midnight or Newspaper.
- One small set of colours and one grid everywhere: cards, code and text line up with the message box, only the page and the open tab have an outline, and what waits for you shows in the theme's accent.
- Code blocks are calmer: the language and Copy sit above the code, a single command has Copy beside it, and code is set in ink with one colour for its values.
- Wallpapers keep their own brightness, with far less vignette and a slider for it in Settings, Appearance. A light theme over one is smooth, frosted glass. The picture shows in the first frame when Parzi opens.
- The setup is a tab in Settings instead of a popup: a grid of agent logos, click one to install it or sign in.
- A terminal in the side pane. When a command needs you (a sign-in, a password, a yes or no), the agent opens it there and you answer it in Parzi. The thread, the tab and the pane say so while it waits, and the agent carries on by itself once it is done. You can open terminals of your own, too.
- Notifications while you are in another app (Windows), when an agent needs you, finishes or fails. Click one to go to its session, or answer right there. The taskbar icon counts the agents that wait for you. Settings has a switch for each.
- Ctrl+Shift+N goes to the next agent waiting for you, then to the ones that finished unseen.
- Every agent can now see pictures and the pages of a PDF: scans, handwriting, formulas and figures, too. Screenshots an agent takes reach it as pictures.
- Agents put pictures right into their reply, where they talk about them, with a caption, and are asked to write explanations like a page to read rather than a report.
- A side chat works like the main chat. It keeps what you typed and attached, takes pictures and files, queues what you send while it works, shows requests and plans, knows its session better, and has Edit, Rewind and Clear context.
- Select text in a chat and pick "Quote in side chat": the passage goes along as a quote card. Formulas come along as TeX.
- A reply no longer moves what you are reading. A message you send goes to the top with room for the answer below it, and the view stays where you leave it. A button over the composer goes to the end.
- The session's side pane is easier to scan: thin lines between the groups, and the subagents working now first, with what they were asked and a running time.
- Star models in the model picker to keep them at the top (Ctrl+D). The composer keeps the model you pick.
- The composer can fold to one line while you read, and fits a narrow side pane.
- Drag files and pictures onto the window: they land in the chat you drop them on. They can be sent without any words, a file that cannot go is named with the reason, and editing a message brings its files back.
- Switching tabs, opening the side pane and long replies are much smoother. The last three sessions you read stay ready, only the newest part of a reply is drawn again as it arrives, and everything that moves does so at one pace.
- Lighter: fewer processes, less blur for the graphics card, much lighter formulas, and sessions you have not looked at for a while leave memory. Minimized, Parzi stops drawing (Windows). Settings, General shows the memory in use.
- An agent's web pages no longer remember sign-ins after they are closed; Settings can let agents use yours.
- Antigravity answers much sooner after a break. Parzi keeps an unpacked copy of it, which takes 330 MB.
- An agent that gets stuck while starting is started over once by itself, and one that never comes up is reported sooner.
- A remote machine that is out of reach is tried less and less often. Sync now still tries at once.
- Fixed: the window could freeze for good when a key was pressed just as it gained or lost focus, when a page in it took focus, or when a message had a formula inside square brackets or a link's text.
- Fixed: the wallpaper could stay away, or stay the old one, after a start, after picking another or coming back from a web page tab.
- Fixed: pictures you attached were sent again with each follow-up from another session in the same run.
- Gone: Fork, and Ask Parzi, the composer that opened over the desktop with Win+Alt+Space.

## 2.0.10 (2026-12-20)

- Subagents in the side pane: the Session tab lists the ones a session started, with a spinner while each runs and a check once done. Open one, from there or from Subagents in a new tab, and it reads as a side chat: what it was asked, its answer, and a composer to ask about it.

## 2.0.9 (2026-12-19)

- Side chat drops its heading and blurb, and its composer sits where the session's does, the same size and colour.
- In a narrow window the side pane is glass over a wallpaper, like every other card, instead of solid.

## 2.0.8 (2026-12-19)

- The send arrow sits in the middle of its button, and the stop button during a run is a clear square on the same tile.

## 2.0.7 (2026-12-18)

- The Mac app is back: 2.0.6 shipped without it.

## 2.0.6 (2026-12-18)

- Ask Parzi from anywhere: Win+Alt+Space opens a composer over your desktop. Send, and the session runs in the background; Parzi rings when it's done. Change the shortcut in Settings, Ask Parzi.
- Side chat: a second conversation in the side pane, with its own composer, about the session beside it.
- Settings, Projects: rename projects, give them an icon and colour, and attach several folders to one. Projects start folded; open one to see its folders.
- A theme is now six colours: background, card, raised, outline, text and accent. Over a wallpaper the same colours turn to glass; without one everything stays solid.
- The built-in themes are redone. Light works over a wallpaper now, without the white haze, and the composer no longer glows on dark themes.
- On Home the side pane opens on Environment.
- Settings tabs are pills, the back arrow sits in line with them, and every row has even spacing.
- The split side pane columns are gone, and the pane's New tab has no plus icon.

## 2.0.5 (2026-12-18)

- The side pane can split into two columns, so Session info or the plan stays in view beside a page or your files. Drag a tab onto the conversation, or use the split button in the pane's tabs; drag it back, or use the split's own button, to make it one column again.
- Each tab remembers its own side pane: open, beside the conversation, or filling the window. Closing the last tab on Home or a file folds the pane away instead of leaving it empty.
- Ctrl+B, Ctrl+J and Ctrl+L move you into the pane they open, and you're back in the composer when it folds away.
- A web page tab shows Session info in the same side pane as a session, instead of a column of its own.
- In a narrow window the side pane slides over the conversation instead of disappearing. Click beside it or press Esc to put it away.
- The page view's phone frames (iPhone, Android and Duo) are gone, and so is the switcher in its toolbar.
- Menus, tooltips, notices and the find bar no longer have an outline: their glass and shadow set them apart.

## 2.0.4 (2026-12-15)

- A file you open on its own opens as a session tab with the side pane filling the window: Esc or the pane's button folds it back beside a composer, so you can start a session on it. Files an agent shows go into its session's side pane.
- The file open in the side pane goes with your message: it shows as a chip in the composer, and its x leaves it out.

## 2.0.3 (2026-12-15)

Everything since 1.4.1, in one release.

- The side pane's handle is the composer's glass, at rest and under the pointer.
- The composer and Home's open tab share one fill that stands off the ground by the same amount on every theme: stronger on the pure black Dark theme, and a warm paper tone on Light instead of near-white.
- Opening the browser on Home brings in the session card with the pane beside the composer, over the dimmed picture, like a session.
- Reloading keeps your theme and wallpaper from the first frame instead of flashing the default colours.
- One look for every small thing: hovers, filled buttons, fields, picked items and focus each use one fill everywhere, and a focused field deepens its fill instead of drawing a ring.
- Every divider, such as the line between a session and its side pane, is the same colour as the card outlines.
- Pages an agent opens go into its session's side pane instead of a tab stacked onto the session's tab, and pages you open land in the side pane of the tab you're on. The title bar no longer groups tabs or shows a page count.
- Home and open files have the side pane too, folded until you open it with the handle on the right edge: an open Markdown file reads like a session without the composer, with Browser and Files beside it.
- The composer only talks to agents: the browser button, its web search mode and opening a typed address are gone. Pages open from the side pane's Browser.
- The open tab is the glass of what's under it: the session card's colour and outline in a session or file, the composer's glass on Home, and a lighter version of it under the pointer.
- The dots on the thread's left edge are smaller.
- Settings cards are calmer: no lines between rows, and a card with one setting says what it is in one line instead of a title over another title.
- The window buttons light up as squares centred on their icons.
- Updating on Windows happens in a small glass window with the version it's going to and a quiet progress line, instead of the old installer box; Parzi reopens on its own when it's done. Parzi Setup has the same look and the current logo.
- The Files tab is a real folder tree: click a folder to open it, click a file to read it, and the folders you opened stay open when you come back. Typing in the box still searches the whole project.
- A column of dots on the thread's left edge, one per message you sent: hover for its first line, click to jump there. Amber marks a message the agent is waiting on you about, red one whose turn failed.
- Cleaner replies: hyphens no longer render spaced out, source numbers are small raised figures that stay with their sentence, two messages in a row no longer run together, and table rows are tighter.
- No outlines on buttons or fields inside the window, and one corner size per kind of thing, so controls, cards and panels each look alike everywhere.
- The pane's Session tab is a plain tab, and + opens a New tab you fill in place.
- Every icon is redrawn on one pixel grid, at 16px and a proper 12px: lines are crisp instead of soft grey, all icons share one centre so none sits higher than its neighbours, and the window buttons and fullscreen come from the same set.
- One look throughout: text greys, font weights (no more extra-bold), animation lengths and shadows each come from a short shared list, menus and pickers all float with the same shadow, and the top bar's two ends sit the same distance from the window edge.
- Pin sessions to the top of the session manager: hover a row and click the pin. Pinned sessions stay in their own group across restarts, and pinning doesn't reorder the rest of the list.
- Unified the session and side pane into one single card split by a quiet hairline, with the pane's tabs (Session info, Browser, Files, and Plan) in the top bar right above the pane, a small handle on the pane's edge to fold it away and bring it back (and no sidebar on Home), a compact Context breakdown, top bar icons in one grey and one line weight, and a flatter single-line Sessions list.
- Markdown and file tabs now sit over the same dimmed glass wallpaper backdrop as sessions, keep their scroll position reliably when switching tabs, and include a minimal left-side dot navigator for jumping between document headings, with smooth, quiet dots and no names panel.
- Open `.md` and `.markdown` files directly with Parzi (OS "Open with" / double-click file association, single-instance handoff, and drag-and-drop onto the window).
- Markdown links and navigation work reliably: relative, parent, repo-root, extensionless, directory, and Windows drive links resolve cleanly without hijacking on-disk `projects/` or `brain/` folders; in-page `#heading` Table of Contents links and cross-file `file.md#section` anchors jump straight to the heading.
- Markdown and file tabs remember where you were scrolled (across tab switches and restarts), stay open across restarts, live-reload when edited on disk, and render local relative images (`![diagram](./arch.png)`).
- Press `Ctrl+F` (`Cmd+F` on macOS) to find in page inside threads and open files, with match highlighting and `Enter` / `Shift+Enter` navigation.
- Antigravity no longer dies mid-work. When it waited on its own subagents, or narrated while a command ran in the background, Parzi took the quiet for a hung agent, ended the turn and stopped the agent with its subagents and command. Now the turn waits until Antigravity says it's done.
- The chips above the composer (a running dev server, the session plan) have the composer's glass, so they stay readable over the thread scrolling behind them.
- Sessions and subagents are told apart. A session the agent starts reads "Started session · Audit: CRM", and clicking that step opens it. Work the agent hands to its own subagents (Claude's Agent tool, Antigravity's subagents) reads "Asked a subagent · Clean the mail app"; it runs inside the agent and can't be opened. The Running card lists the sessions this one started first, always in view, each with its state and what it's doing right now; click one to open it.
- A finished turn folds all its work into one line above the reply, "Worked 14m · 63 steps"; click it to see every step again. While the agent works, the line it's on says what it's doing in words: a thought shows its own newest sentence instead of "Thought", and a step shows the purpose the agent gave it ("Run the UI tests"). Parzi's shell tool now asks agents for that purpose.
- Streaming is smoother. Following a reply eases the view down instead of jumping a line at a time, and the thread scrolls at full frame rate again (the cards in it were re-blurring the background on every frame, which halved it). A stretch of work grows in place, with no redraw or jump when a second kind of step joins it, and no extra "Thinking" row comes and goes between steps; the last line shines instead. Long threads cost a streaming reply much less: turns out of view are skipped and finished turns are left alone.
- Stopping an agent keeps it ready. Sending a queued message now (or any message after Stop) no longer starts the agent again and reloads the whole conversation: on a long Antigravity session the next message used to sit for over a minute with nothing on screen, and now starts in seconds.
- A long stretch of work between two things the agent says folds into one line, such as "Read 7 files, ran 9 commands, searched once". It stays open while the agent works and folds shut once the agent writes again; click it to see every step.
- The thread shows the agent's work as it happens, in one quiet line per kind of step: "Read 5 files", "Edited 2 files", "Ran tests `npm test`". A line opens into a tree with each file or command, and the group the agent is working in stays open until it moves on. What the agent says between steps stays in the thread as text, and its thinking is one "Thought" line. The end of a turn no longer moves anything: the live turn and the saved one are drawn the same way. A session opened while it is writing shows the reply so far, and long code blocks stop growing at 20 lines while they're written instead of jumping back when they finish. Code shown inline has its frame again, without the empty row under it.
- Plans are per session only: the project plan, its targets chip above the composer and the `project_plan` tool are gone. A session that staffs a helper can hand it a plan (`session_spawn` with `plan`), which the helper starts with and ticks off. `models_list` now shows how much of each agent's plan limits is used, so an orchestrating session gives long work to an agent with room left.
- The Running card is plain: a spinner while something runs, a check or a cross when it's done, and the agent mark for a helper session, all in the text colour. Notices, messages from other sessions and the second line under helpers are gone (what a helper is doing is in its tooltip).
- Settings, Providers is plainer: one type for every row, a Billing row instead of a line repeating the status, and limits named Session, Weekly, Monthly (or Quota) without the model in front.
- The side column shows only cards with something in them: Context appears once the session has used some, Running once something runs.
- Antigravity's Gemini models show their 5-hour quota in the ring, read from the same model list the agent uses. Settings shows only the limits of models an agent offers, so Antigravity no longer lists a Claude/GPT quota you don't use. The ring is hover only; clicking it no longer opens Settings.
- The open tab, and a session's stack of tabs, have the cards' glass edge again, on Home over the wallpaper too. The Environment card shows a branch only for a git folder.
- Plan limits are a ring in the composer, for the model you're using: it fills with the session (5-hour) window, and hovering it shows every window that applies (weekly, monthly, model-only). The Usage card in the side column is gone. A limit that belongs to other models (Claude's Opus-only week, Antigravity's Claude/GPT quota) no longer shows on yours.
- Antigravity lists each model once (Gemini 4 Neon, Carbon, Argon…) and the effort picker chooses the variant (Low to Extra high), instead of a row per effort.
- Files are never opened from network or device paths (`\\host\share`), which on Windows would send your sign-in to that host; any local path still opens.
- Tests clear the folders earlier runs left in the temp folder instead of piling them up.
- Pages and files open in tabs stacked under their session again, instead of full screen over it: a pin, a link in the thread, a web search or a file an agent shows lands in the session's stack, and comes back after a restart (pages). The pins above the composer stay. The side file reader beside the thread is gone; files open in their own tab.
- The Usage card shows Grok, OpenCode Go and Antigravity's plan limits too, as their own /usage does: Grok's weekly (or monthly) credits, OpenCode Go's 5-hour, weekly and monthly spend, and Antigravity's 5-hour and weekly quota for each model group. Each is read from the agent's own sign-in, which Parzi never changes.
- Remade the iPhone Duo browser viewer with real hardware proportions: landscape and portrait inner displays with a rotate toggle and hidden under-display camera, plus the closed outer display with its titanium spine, asymmetric corners, and right-side vertical Dynamic Island rail.
- Opening or revealing local files and folders now works from any path without workspace-folder restrictions.
- Added a branch and worktree picker in the Environment card to switch branches, jump between worktrees, or spin up a new worktree for a session.
- Polished session cards and markdown: proposed plans collapse long step lists with quick expand, questions support number-key shortcuts, Running cards label shell commands by intent, and links, math, and pins render more cleanly.
- Hardening and reliability fixes across the engine, providers, gateway, CLI, and UI: preserved project plans and ACP settings, tightened tool approval gates, secret path guards, OAuth URL validation, and image path checks, fixed Claude usage retries and child-exit handling, kept remote device unpairing/scope checks live, and fixed session switching, draft recovery, phone-frame fullscreen, markdown fences, artifact updates, and context/running cards.
- The thread is quieter: each turn is one line (Worked 2m · 12 steps, or Thinking… while it runs) that opens to its steps. Notices such as plan saved, compacted or stopped, and messages from other sessions, are in the Running card. Errors are one line with their buttons, timestamps and rewind show on hover, the plan checklist lives behind the Plan pin, and reply chips are smaller. The tidied display of your messages is gone.
- The session manager lists sessions only: drafts stay on the card that wrote them, and the filters above the list are your projects, not folders.
- The Usage card is your plan's limits, nothing else: Session and Weekly (and Monthly where the plan has one) with the percent and when it resets, dashes until read. On an API key it shows tokens and cost. Context shows the tokens used until the agent reports its window. The project's targets are one small chip (done of total) above the composer.
- The Usage card shows your plan's real limits: Claude's 5-hour and weekly windows as Claude Code's /usage shows them, and Codex's as its /status does, read when the card shows and every 5 minutes, not only when a turn happens to report them.
- A page shown as a phone looks like the phone: an iPhone 16 Pro with its Dynamic Island, titanium edge and buttons, or a Pixel 9 with its punch-hole camera, with a status bar and home indicator in the page's own colour. The page gets the screen between them, as in Safari or Chrome. The iPhone Duo can be shown open (its 7.6-inch inner screen) or closed (its 5.4-inch outer one).
- Agents can script your connectors: from a session's shell, `parzi connector tools github` prints the tools as typed signatures and `parzi connector call github <tool> '<json>'` runs one, with the same approvals as any connector call. A chain like "list my open PRs, keep the failing ones, comment on each" becomes one script instead of a turn per call, and the bulky results stay out of the conversation. It works without the parzi CLI installed: the app answers it.
- See a page as a phone: a page opened full screen over a session switches between laptop, iPhone and Android. The phones are emulated for real (their screen size and pixel density, their browser's user agent, and touch for the mouse), drawn in a plain frame and scaled to fit, so the site lays out and behaves as it does on the phone.
- Projects have a plan: a short goal and an ordered list of targets that agents keep with `project_plan`. The open targets show above the composer, with a dot on the one being worked on; work can be linked to a target when it is drafted or handed to a helper.
- A proposed plan no longer holds the agent in the middle of a tool call: the agent stops, the plan waits on the session (even across a restart), and Accept, Not now or your own words go to it as your next message. A plan's full document is kept with the session, so the Plan pin keeps working.
- A session's side column has four cards in a fixed order: Environment (move a stopped session to another project or folder, such as a worktree on another branch), Context, Usage (each limit of the agent in use and when it resets) and Running (what the agent did, step by step). Above the composer sit the session's pins (its dev servers and its plan) and the project's open targets. Links, pins and web searches open full screen over the session with the composer still there, instead of in a new tab.
- Antigravity turns no longer hang for up to 20 minutes after replying: Antigravity reports its file reads finished only when the whole prompt ends, and Parzi no longer waits on those once the reply is written.
- Agents carry less: big connectors (GitHub, IsarOS) are listed by name until an agent asks for their tools, Parzi's own instructions are a third of their old length, and a few duplicate window tools are gone. Every agent now gets the repository's instructions, whether the repo keeps them in CLAUDE.md or AGENTS.md.
- Switching agents and back resumes the first agent's own session, and it hears only what happened while it was away. ACP agents that can load a session (but not resume one) now pick up where they left off.
- Retrying with another model resends the files the message carried.
- Parzi is smaller. Gone: the ad blocker, Bitwarden passwords, Parzi's own download handling (pages download as the browser does), the site permission bar (pages ask with the browser's own prompt), bookmark and history import with its setup step, the notifications bell and its settings, and the Files, Hosts and Changes cards. A session's tab shows how it stands instead: a spinner while it works, an amber dot when it needs you, and a green or red dot when it finished or failed and you haven't opened it yet.
- Removed the bottom fade overlays on glass code blocks and folded artifact cards.
- Bare localhost, IP, and local/intranet addresses with a port or path now linkify and open directly in a Parzi tab.
- Long threads stay snappy: sessions with large histories render the recent tail first with a "Show earlier messages" button, and tab-group corners align cleanly in the tab bar.
- Agents name sessions themselves with `session_rename` instead of running a separate formatting model; removed the Formatting agent setting, the tidied display of your messages and `ui_host_site`.
- ACP sessions that finish replying and report usage before going silent now settle cleanly instead of hanging.
- A proposed plan reads like a plan: what and why at full size, each step with what it involves, a link to the agent's full plan document, and one Accept. To change it, type what you want in the composer; it goes straight to the agent.
- Questions are calm choice cards: each answer is a tile you click to answer at once (several can be picked and sent together when the agent allows it), "Something else…" takes your own words, and Skip sits quietly by the title. No radio buttons or Submit.
- Every card (the session, the side cards, the composer, the plan, questions, menus, tooltips) shows its rounded outline in one faint hairline, so its edge reads over a dark picture and the session's corner no longer looks like a stray strip at the top left. The dark fade under the composer is gone. Working spinners are one quiet tone everywhere.
- Your message shows the moment you send it and stays: it no longer vanished (leaving only "Thinking") when the agent took a moment to start.
- Math is big enough to read: fractions, sums and integrals in a sentence are drawn full size, all math is a touch larger, and a tidied message puts an equation with fractions on its own line.
- Only pictures a tool made show in the thread (a screenshot, a diagram): a path that merely appears in a listing or a search no longer pulls in an unrelated image, and a picture that can't load is left out instead of announced.
- The queue is one calm card: "Queued · 3 · sends when the agent is done", click a message to edit it, drag to reorder, actions on hover.
- A stopped turn says it once: "Stopped after 12s · 3 steps", in the same quiet line as "Worked for…". The wallpaper as a band stays a band behind sessions too.
- Switching sessions is smooth: the thread fades out, the next one loads at its bottom out of sight and fades in, instead of a jump. The composer is the same glass on Home and in a session.
- Each session has its own plan: the agent's checklist is kept on the session, survives a restart or a switch to another agent, and shows in the thread as one Plan card; the session manager shows "3 of 7". For a bigger piece of work an agent can ask first (Use this plan / Not now). Project-wide plans, plan items and quote chips are gone.
- Work for later is a draft: an agent writes it down (a title, a brief and a rough plan) instead of a suggestion card, it waits under Drafts in the session manager, and Start runs it on the same session. Old project plans turn into drafts once, on the first start after this update (the old note is kept as plan.archived.md).
- Switching to another agent keeps the thread: at a usage limit, Switch model picks another model and resends your last message on the same session, and the new agent gets the conversation so far instead of a fresh, empty session.
- A rebuilt session manager: Needs you and Working first (with what each agent is doing), then Drafts, then sessions by day. Type to find, arrows and Enter to open, project chips to filter.
- One look across the app: everything is the frosted glass of Home (cards, the composer, menus, tooltips, toasts), buttons are one filled style with no outlines, and the dimmed picture sits behind sessions too. The Cards setting (Clear, Glass, Solid) is gone. The usage-limit card and the Plan card are calmer, and question cards lose their divider lines.

## 1.4.1 (2026-11-13)

- Files live in the side bar now: one button, one bar. A Files card sits with the others (search, changed files, the folder as a tree), and opening a file, from the card, the thread or an agent, grows the side bar a second column beside the cards to read it in, resizable, with copy, save, show in folder and close. Closing it folds the bar back; the thread is never squeezed into a third column.
- One card look everywhere: Settings, Appearance, Cards (Clear, Glass or Solid) now styles the whole app, not just Home: the session frame, the side cards, the composer, the open tab, the cards in the thread (todo list, plan, tests, tasks, questions, suggestions, artifacts) and the menus. Clear is an outline, Glass a frosted tint with no outline, Solid the panel colour with an outline, with or without a wallpaper.
- You can follow an agent without opening anything: while it works, the thread shows the last thing it said or thought and its latest steps as they run, with a spinner, a tick or a cross and how long each took. It folds into "Worked for…" when the turn ends.
- Subagents show where you are working: the ones still running appear in the thread with the step each is on (click to open), even after the parent's own turn ends, and the Running card says what each is doing, or what it reported when it finished.
- Notifications are much quieter. Settings, General, Notifications sets how much Parzi tells you: Everything, When needed (the default: approvals, questions, requests and problems) or Nothing, plus a sound only when an agent needs you. Finished runs go quietly to the Notifications card; subagents no longer announce finishing or every spawn; a stop you asked for is not reported as an error; an approval's toast goes once you answer it; a repeated notice (a retry, a hook warning) shows once in ten minutes; a failing remote sync is said once, not every two minutes; and no toast pops up while the window is in the background.
- Replies stream smoothly: only the paragraph, list, table or code block being written changes, so earlier text no longer flickers or loses your selection while the agent writes. Text comes in at an even pace, a long code block stays open until it is finished, words after a card start a new paragraph, scrolling up mid-reply lets go of the bottom at once, and the end of a turn no longer shifts or dims the reply.
- The releases page keeps itself tidy: each release removes the older dev builds and drafts left by a release that never finished. Actions, Prune releases runs it by hand.
- The composer's menus (model, effort, permissions, project, branch) open the same way every time: just above the button, lined up with it, and below only when the window is too short. The model menu no longer spills out past the composer's left edge.
- On Home over the wallpaper with glass cards, the composer's menus (model, effort, project, branch) are glass too, instead of solid panels with an outline.
- Going from Home to a session and back eases instead of cutting: the wallpaper dissolves over half a second, and the glass cards and tabs turn solid, with their outlines fading in, over the same time.
- Light themes with the wallpaper filling the window show Home over a dimmed picture with white title bar text, and the cards and composer as light frosted glass with dark text, the same over any image. With the wallpaper as a band, light themes show it in its own colours, with no white veil.
- Agents can put a file in front of you: a plan, a doc they wrote or a project file opens in the File card beside the conversation, markdown rendered (the ui_show_file tool).
- The File card browses the session's project as a tree of its folders, with the files changed in the working tree on top and a search across the whole project; click a file to read it and the arrow to go back. Your projects' folders work before any session has run in them, and opening a file from anywhere on your computer works again.
- Glass tabs use the same glass as the cards.
- Buttons on glass cards are a faint tint with no outline, one surface with the glass instead of grey on grey.
- Glass cards, the glass composer and glass tabs over the wallpaper have no outline: the frost is the edge. Clear cards keep theirs.
- Updates show up on their own: Parzi looks every half hour and when you come back to the window, retries soon if a look or a download fails, and keeps a downloaded update ready instead of fetching it again.
- Agents on your server live in Settings, Providers, next to this computer's: pick the server at the top and each agent shows as the same card, with its status, usage and an Install or Sign in button.
- The File card turns glass (or solid) over the wallpaper like the other cards, instead of staying see-through.
- Rounded things inside a box now nest with it: a picked segment, menu and picker rows, a tab's close button, plan rows and theme swatches sit one even inset from every edge, with a corner that runs parallel to the box's.
- Toggles are one height everywhere, and the picked segment sits the same distance from each edge.
- Over the wallpaper, the open tab, a hovered tab and the side-column toggle are frosted glass (solid when cards are solid), so they no longer vanish into the picture.
- The wallpaper's grain is now a dither you can tune: strength and dot size, under Settings, Appearance, Wallpaper. Agents can set them too.
- Dev builds: turn them on in Settings, General, and Parzi updates to pre-releases as soon as they are out. Off, it stays on full releases.
- Phones are coming: `parzi serve` can open a gateway for paired devices (`parzi gateway on`, `parzi devices add`), the first step of Parzi mobile.
- The side column is an inbox now: Environment first, then Inbox, then the plan. Cards swap by dragging, and the inbox sorts unread first with an Open button per row, dismiss, mark-all-read and an all-caught-up empty state.
- Plan items show what they involve: a chevron per item reveals its detail, dependencies, branch and note, with a one-line teaser when shut.
- The composer's file and plan pills and the queued-message rows follow the card look (Clear, Glass, Solid) like everything else.
- Agents can sleep until background work finishes: the `wait` tool watches shells, sessions or a plain delay and wakes with the result, instead of polling.
- New Google models arrive on their own: the Antigravity server moves to 1.4.0, a day-old cached model list quietly re-learns in the background, and Settings, Providers offers an Update button when your server is older than the pin.
- Opening a page in the system browser works for http pages too, such as local dev servers — not just https.

## 1.4.0 (2026-11-07)

- Agents can use anything in Parzi's window, the way you do: open tabs and sessions, pick the model and effort, open the side column and the file card, change settings and the theme. Named actions cover the common things, and every other button, switch and field is reachable too. Anything that deletes, removes, resets or signs out still waits for your yes.
- Ask an agent to change the look ("make it graphite", "turn on glass cards") and it does it right away instead of sending you to Settings.
- Charts animate: bars grow, lines draw on, numbers count up and rows rise in the first time a chart scrolls into view, and an updated chart eases to its new values. Reduced motion shows them still.
- The Home wallpaper can fill the whole window, and the cards over it can be clear, glass or solid (Settings, Appearance, Wallpaper).
- An accepted plan opens in the thread. The side column's plan card lists the plan's items, and steps aside while the plan is open in the thread.
- While an agent works, what it says between steps folds into its working instead of reading as its answer.

Earlier releases: see the [releases page](https://github.com/lucas19919/Parzi/releases).
