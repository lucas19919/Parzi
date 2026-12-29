# Changelog

What changed, in plain words, newest first. Add a line under **Unreleased**
with each change people would notice. A dev build shows the Unreleased list;
a full release moves it under its version. See `docs/releasing.md`.

## Unreleased

- Every agent can now see pictures and the pages of a PDF: scans, handwriting, formulas and figures, too. Antigravity could not open either by itself; Parzi now draws the pages and puts them in front of it.
- Screenshots an agent takes reach it as pictures, whichever agent it is.
- A side chat works like the main chat. It keeps what you typed, attached and quoted when you look at another tab, queues what you send while it works, shows every request and plan, runs on the same computer as its session, and knows /compact, /new, /stop and /settings.
- Fixed: a side chat dropped the pictures and files you attached, so its agent never saw them. They now go along, show in your message at once, and go again when you retry.
- Drag files and pictures onto the window: they land in the chat you drop them on.
- A picture or file can be sent without any words.
- A file that cannot go with a message (too big, on a network drive, gone) is named, with the reason, instead of being left out silently.
- Editing or rewinding a message brings its pictures and files back too.
- Attached folders and files that are not text are named to the agent instead of dropped, and it is told when it got only the start of a long file.
- Pasted pictures are kept much longer, so older messages do not lose theirs.
- No popup about a side chat you are already looking at.
- Queued messages can be dragged into another order again.
- Fixed: pictures you attached were sent again with each follow-up from another session in the same run.
- Fork is gone.
- A terminal in the side pane. When a command needs you (a sign-in, a password, a yes or no), the agent opens it there and you answer it in Parzi, no window pops up. Parzi notices when a terminal is waiting for you and says so in the thread, on the tab and on the pane; the agent waits meanwhile and carries on by itself once it is done.
- Open a terminal of your own from a New tab in the side pane.
- Notifications while you are in another app (Windows): when an agent needs you, finishes or fails. Click one to go to its session, or answer right there: allow or deny a command, pick an option, type a reply. A command too long to show in full can only be denied or opened. Nothing comes while Parzi is in front, nor when a subagent finishes, and one goes away once you answered it in Parzi. Settings has a switch for each, and a test.
- Parzi's taskbar icon shows how many agents wait for you, and flashes when one more does.
- Ctrl+Shift+N goes to the next agent waiting for you, then to the ones that finished unseen.
- Fixed: opening a session could stop the window from updating.
- Installing and signing in to agents happens inside Parzi too, in Settings and in the setup, instead of a PowerShell window.
- Opening the side pane, or a tab in it, no longer shifts the lines you are reading up or down.
- Agents put pictures right into their reply, where they talk about them, with a caption, and are asked to write explanations like a page to read rather than a report. The "Published" line is gone, a reply with cards in it no longer folds away in part, and each picture is kept with its session.
- Antigravity answers much sooner after a break. Parzi starts it from an unpacked copy instead of having it unpack 8,000 files each time, no longer clears old ones while your message waits, keeps the one you last used for an hour instead of ten minutes, and starts it as you begin typing. The copy is made once, in the background, and takes 330 MB.
- Fixed: in a narrow side pane, a document's column of section dots was drawn under its text. The dots now show only where there is room beside it.
- A reply no longer moves what you are reading. A message you send goes to the top with room for the answer below it, and the view then stays where you leave it. A button over the composer goes to the end, and says so when the agent waits for you there.
- A finished turn's steps stay as they are until your next message, instead of folding away over the answer.
- Quoted passages have the same corners as messages, and the buttons at the top of a side chat no longer cover them.
- Fixed: the wallpaper was often missing after Parzi started and stayed away. A picture that does not load at first is asked for again. Behind a session it is blurred again, as intended.
- Closed a way the window could freeze for good when it, or a web page in it, took focus: Parzi no longer hides, wakes or focuses pages from the window's own thread, where Tauri could end up waiting for itself.
- An agent that gets stuck while starting is started over once by itself, as long as it has not been given your message yet. One that takes unusually long says so in the thread, and one that never comes up is reported after two and a half minutes instead of four.
- A remote machine that is off or out of reach is tried less and less often, up to every half hour, instead of every minute. Sync now still tries at once.
- Your wallpaper shows in the first frame when Parzi opens.
- If the window ever stops answering, the log says exactly which call it is stuck in. A PC that slept is no longer logged as a stall.
- The Subagents panel shows the ones working now first, with what they were asked and a running time, then the finished ones, newest first, with the start of their answer. A subagent's answer no longer opens with the technical text Claude wraps it in.
- A side chat has a Clear context button at the top, beside "Open as its own tab": it starts the chat over in place. What you were typing stays, and the old chat stays in the session's list.
- The composer fits a narrow side pane: labels shorten and the plan limit steps aside instead of buttons running into each other.
- Quote cards show just the passage, without a label or a coloured edge.
- An unused side chat keeps its model when Parzi restarts, instead of asking you to pick one.
- Fixed: Parzi froze, on every start too, when a message had a formula inside square brackets or a link's text. And a message Parzi cannot draw now shows as plain text, instead of the whole window no longer answering.
- Minimized, Parzi stops drawing and gives memory back after ten seconds (Windows). It went on drawing out of sight, which used about a tenth of a processor core while an agent worked; now it is close to nothing. Replies still arrive.
- A session you have not looked at for ten minutes no longer stays built in memory. Going back to it opens it where you were reading, to the exact paragraph: in a very long reply it could land some way off.
- Opening and closing the side pane moves everything together: the thread's text slides at the same pace and on the same curve as the composer, the pane slides in from the edge and back out instead of vanishing, and its tabs in the title bar fade with it.
- A side chat opens at its latest message instead of showing the middle of the thread and jumping down, and one you have opened before shows its messages at once. Picking another tab in the pane fades it in.

- Switching tabs is much smoother. The last three sessions you read stay ready, so going back to one shows it at once, where you left it, instead of rebuilding it (a long study session took about half a second each way).
- No more stutter when opening the side pane or moving between Home and a session. The pane opens at full width and slides its card in, instead of squeezing the thread frame by frame. Glass blur no longer animates. In a session the composers are solid rather than frosted, which spares the graphics card hundreds of milliseconds per change.
- A custom wallpaper behind a session is blurred once, as intended: it was being blurred live on every frame, which kept the frame rate low.
- Everything that slides or fades moves at the same pace and on the same curve, the folding composer included.
- Long replies stream smoothly to the end. Only the newest part of a reply is re-read as it arrives, instead of the whole reply on every frame, which cost up to 9 ms a frame on long answers.
- The end of a reply no longer freezes the window for a moment (about 0.4 s in a long, maths-heavy session). The finished reply reuses what streamed instead of being drawn again, and the session's earlier messages are left as they are.
- A note under a table keeps its style while the reply streams, so it no longer changes look when the reply finishes.
- Stopping a background command, and reading the session list with a slow remote machine connected, no longer hold up the window.
- Web pages show as soon as they can be read instead of waiting for every picture and script. The bar at the top keeps running until they finish, and the loading shimmer no longer repaints the pane each frame.
- The composer can fold to one line while you read a session: the chevron by the send button turns it on and folds it straight away. It slides open when you point at it, click into it or type, and folds again a moment after you leave; the send arrow stays put. A side chat's composer folds the same way.
- Star models in the model picker to keep them at the top, under Favorites (Ctrl+D stars the one in focus).
- The composer keeps the model you pick: coming back to a session no longer snaps it back to the one the session last used, and a side chat keeps its own model instead of taking the session's whenever the pane redraws it.
- Math-heavy chats are much lighter: formulas are drawn by the window itself (MathML) instead of dozens of tiny pieces each, a third of the page in a long study session. Boxed formulas and aligned equations keep the old drawing.
- Long replies are laid out only where you are reading, and the blurred wallpaper behind a session is blurred once instead of on every scrolled frame.
- Settings, General shows how much memory Parzi is using, and the log notes it every ten minutes.
- Select text in a chat and pick "Quote in side chat": the passage goes on the side chat's composer as a quote card, the agent gets it as the passage you are asking about, and the card stays over your message in the thread. Formulas come along as TeX; footnote numbers stay behind. Copying math out of a chat gives TeX too.
- A side chat knows its session better: it sees the last few exchanges and can read the rest of that session on its own.
- A code block's label and Copy sit on a row of their own, so they no longer cover the first line.
- Side chats drop the "Side session from" label over their first message.
- In a side chat you can take a message back: Edit puts it in the composer, Rewind goes on from before it, and Try again and Switch model work after a usage limit. A side chat taken back stays under its session.
- When the window stops answering, the log now says which command and window event came last, to find the cause.
- A side chat filling the window reads like a session: its messages and composer sit in the same centred column instead of stretching edge to edge.
- Going to another tab and back keeps your place in a chat instead of jumping away; a chat you left at the bottom still follows the reply.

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
