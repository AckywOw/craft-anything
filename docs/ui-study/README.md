# UI study: how the desktop app looks, reads and lays out

Status: study, local branch `docs/ui-ux-study`, December 2026. Nothing here is decided or built.
It describes `main` as rendered by the snapshot example (`--scale 1`, 1440×900, both themes) and
as read in `crates/ui-egui/src`. Screenshots are in `shots/`.

## Verdict

The app has a sound base that most apps this young lack: one type and spacing scale, one icon
family at one stroke weight, two themes, a contrast test, named controls for screen readers. It
does not look unprofessional because of sloppiness. It looks flat, because three things are
missing above that base:

1. **Hierarchy.** Almost everything is the same bordered dark box at the same weight. Surfaces
   differ by about 1.05:1, edges by about 1.5:1, and there is no elevation scale. The eye gets no
   help finding what matters.
2. **Structure for long content.** The project feed is one undifferentiated column with no
   speaker, no time, no grouping by turn, no folding, no navigation. That is the wall of text.
3. **Control over space.** Outside Advanced mode nothing can be resized, moved, hidden or popped
   out. On a 1920 px window roughly 600 px beside the feed is empty while the 300 px side panel
   scrolls.

The rest (icon meaning, notices, selection styles, Settings density) is drift: each a small
thing, together the reason it reads as unfinished.

## What was looked at

| Evidence | How |
| --- | --- |
| 46 scenes, dark and light | `cargo run -p craft-anything-ui-egui --example snapshot` |
| Layout, panes, feed item types | read from `lib.rs`, `project.rs`, `chat.rs`, `workbench.rs`, `crates/engine/src/feed.rs` |
| Tokens, components, drift | read from `theme.rs`, `widgets.rs` and every screen file |
| peasant (peasant-labs) | read from its public repositories; not run |

Not done: no use by a real person was observed, no screen reader was run, and nothing was
measured on macOS or Linux. Contrast figures marked *computed* were worked out from token values,
not asserted by a test.

## Findings

Ranked by how much each costs a person using the app.

### 1. The project feed is a wall of text

![project page](shots/project.png)

- Every item is a card with the same border, fill and padding: the builder's prose, a check
  result, an approval, an answer already given. Only the person's own message looks different
  (`shots/project-long-prompt.png`).
- Nothing says who is speaking or when. `FeedItem` has no time field, and turns are not grouped.
- A builder message is never folded, however long.
- Tool calls are all or nothing: hidden completely in Simple mode, shown expanded in Advanced.
  Simple mode therefore shows prose with no sign of the work between, and Advanced shows all of it.
- No search, filter, outline, jump to latest, or link to a message. The only per-message action
  is copy.
- Markdown is partial: links are not clickable, tables and numbered lists are not rendered, and
  the three heading levels are one size.
- The same facts appear twice: likeness is in each Check card and in the side panel.

### 2. Space is fixed and badly spent

- Sidebar 248 px fixed, feed capped at 720 px, side panel 300 px fixed. None can be dragged.
  At 1920 px that leaves about 310 px empty on each side of the feed (arithmetic, not measured).
- The sidebar spends 248 px on "New project", a list and "Settings".
- The side panel is seven stacked cards in one scroll: header, outcome, progress and cost, open
  questions, assets, actions, build limits. None can be hidden, reordered or moved. "Delete the
  project" sits in red, always visible, one row under "Duplicate".
- Below about 1108 px the whole side panel becomes a folded section at the top of the feed.
- Only the workbench has draggable dividers. The plan card and the "More detail" box have a
  height grip; the plan card's height is held in `UiState` and is not saved, although a comment
  says it is kept across restarts (`project.rs:1108`, `state.rs:505`).
- A pop-out window already exists: "More detail" opens in its own OS window
  (`activity_box.rs`). The mechanism for docking things out is there.

### 3. Little visual hierarchy

- Eight surface fills within 1.02 to 1.09:1 of each other; card edges about 1.5:1 (*computed*).
  Cards rely on a hairline to exist.
- No elevation scale: one shadow colour in three unrelated recipes; cards have none.
- Screen titles are inconsistent. Make, First run and Ask have one; Project and Workbench have
  none; Settings uses a smaller size.
- Primary action colour differs: primary buttons are ink-filled, Send is accent blue.
- No `info` role and no soft variants of success, warning or danger, so tints are made by hand
  with five different multipliers.

### 4. Settings is dense and hard to read

![settings](shots/settings-ai.png)

- Explanations, some about 600 characters, are 12 pt in the faintest text colour under 15 pt
  titles. Section captions are smaller and fainter than the rows they head.
- It is a modal over a page that stays legible behind it; the two compete.
- The AI tab is about 680 lines of UI with a tab strip nested inside a tab. Game-art settings are
  split across AI and Builds. There is no search.
- A row of four actions ("Use for chat", "Builds", "Check", "Turn off") has an icon on one.

### 5. The composer is crowded

Under the prompt box: an "Approvals" link, a "Change it / Just ask" switch, a "Builder's
questions" label with an "Ask me / Decide yourself" switch, and a "/btw" hint. Four controls at
24 px, in a mode meant for beginners, for choices made once per project.

### 6. Drift in the component set

- At least 9 kinds of notice with no shared component; inline warnings change colour and size
  from place to place.
- At least 14 card recipes; the same error card is padded differently in chat and in a project.
- Selection is shown five ways: pressed fill, soft accent fill, underline, sliding card, tick.
- Icons are one family, but meaning is overloaded: "x" closes, removes, folds the plan and takes
  back a note; the refresh icon means seven things; "Test" has three icons. About half of all
  buttons have no icon, including Allow and Don't allow.
- Two toggle drawings (title bar and everywhere else) and three numbered-step badges.
- Two disclosure styles inside one Check card (a triangle and a chevron).
- `docs/design-system.md` says controls are smaller in Advanced mode; the code sets one size.

### 7. Accessibility gaps

- `warning` and the four confidence colours are not in the contrast test. In the light theme
  they come to about 2 to 4:1 as text (*computed*).
- No reduced-motion setting and no OS check; several loops animate continuously.
- No high-contrast theme.
- Many 24 px controls on Simple-mode screens.

### 8. Advanced mode

![workbench](shots/experienced.png)

A rail of ten unlabelled icons, three separate tab strips, text down to 11 pt. Panels resize but
tabs cannot be moved, split or popped out.

## Proposals

### A. Rebuild the feed around turns

The largest gain, and all of it native.

1. **Turns.** Group the feed into turns: the person's message, then everything the builder did
   until it next waits. A thin header per turn: who (which builder), when, how long. Needs a time
   on feed items (a `feed.json` version bump).
2. **Prose first, work folded.** Builder prose loses its box and reads as text on the page. The
   work between two pieces of prose (tool calls, activity lines) folds into one line with counts:
   commands run, files changed, failures, time taken. Open it to see the steps. This replaces the
   Simple/Advanced all-or-nothing split with one behaviour, default folded in Simple.
3. **Boxes only for things that need a decision or carry a result.** Questions and approvals,
   check results, errors, the finish card. An answered question collapses to one line.
4. **Fold long prose** past a height, with "Show all".
5. **An outline rail.** The person's messages as a list down the left of the feed: click to jump.
   With it: jump to latest, and search within the feed.
6. **Filters by kind, not by message.** Show or hide work, checks, questions; "only problems".
7. **Finish markdown.** Clickable links, numbered lists, tables, real heading sizes.

### B. Take things out of the feed

1. **Pin.** Any message, check or answer can be pinned; pinned items sit in a "Pinned" card in
   the side panel and stay when the feed scrolls. Stored per project.
2. **A decisions tray.** Pending questions and approvals also show in one place above the prompt
   box, so a run waiting on the person is never off screen. The feed keeps the record.
3. **Checks as a view.** Check results and their screenshots move to a "Checks" tab of the side
   panel (latest first, compare rounds); the feed keeps a one-line row per check.
4. **Pop out.** The plan, checks and activity can each open in their own window, using the
   viewport mechanism "More detail" already has.

### C. The three panes, redesigned

Three panes are the right shape for this app. What is wrong is what each one holds and that the
person cannot control them. The redesign below is derived from four principles, stated first so
each choice can be checked against them.

#### The principles, and where the page breaks them today

**Frequency: what is done most must be the easiest and most obvious.** Actions on the project
page, by how often they happen (inferred from the run loop, not measured):

| How often | Action | Where it is today | Verdict |
| --- | --- | --- | --- |
| Every turn | Read what just happened | Feed, same weight as everything else | Not emphasised |
| Every turn | Type and send | Prompt box | Good |
| Every turn | Answer a question or approval | Card somewhere in the feed; open questions bottom of the right pane | Can be off screen |
| Every turn | Open the result (site, app, game) | A button in the right pane | Far from where you read |
| Often | See stage, likeness, stop or continue | Right pane; stop in the feed | Split in two places |
| Sometimes | Open folder, pin a build, add pictures, switch project | Right pane list; sidebar | Fine, but mixed with rare ones |
| Rarely | Rename, duplicate, spending and time limits, approvals policy | Always visible (right pane, under the prompt box) | Too prominent |
| Almost never | Delete the project | Always visible, in red | Far too prominent |

The page gives permanent space to the rare actions and makes two of the every-turn actions
travel across the window.

**Proximity: things that belong together sit together; a thing sits next to where it is used.**
Broken today by: open questions in the right pane that say "answer in a message below", 300 px
and a column away from the box they mean; status in three places (title bar pill, side panel
stepper, feed status row); cost in the title bar and again in the side panel; "Approvals" and
"Builder's questions" beside the prompt though they are project settings; Delete one row under
Duplicate.

**Contrast: the eye should land on the one thing that matters now.** Broken today by: every
card having the same edge and fill; panes separated only by a hairline; "needs you" looking like
any other card apart from an amber border; values in the side panel shown in faint text.

**Motion: movement explains a change, and otherwise stays still.** Broken today by: the sidebar
and side panel appear and vanish with no transition; the side panel teleports into the feed at
a width threshold; a ring pulses on the current step for as long as a build runs; no setting to
reduce motion.

#### What each pane is for

One job per pane, so a person knows where to look without reading.

| Pane | Job | Holds | Does not hold |
| --- | --- | --- | --- |
| Left | Where am I: move between projects | New project, pinned builds, projects with status, Settings | Anything about the open project |
| Centre | What is happening and what do I say | Project header, the feed, "needs you", the prompt box | Reference data, settings |
| Right | What do I know about this project | Overview, Checks, Pinned, Files, as tabs | Actions on the project, questions, limits |

A **project header** across the top of the centre pane carries what is used every turn or often:
project name (click: project menu), one status with stage, the result button (Open site, Play),
Stop or Continue, and the two pane toggles. This puts status in one place and the result next to
the reading column. The project menu holds Open folder, Pin this build, Add pictures, Rename,
Duplicate, "How this project runs" (approvals, builder's questions, limits), and Delete last,
behind a separator.

```
+----------+----------------------------------------------+-------------------+
| [=]      | example.com v   Building · Check 2 of 6      | Overview Checks   |
| + New    |                 [Open site] [Stop]   [<] [>] | Pinned   Files    |
|          |----------------------------------------------|-------------------|
| Pinned   |  Turn 3 · Claude Code · 14:02 · 6 min        | Stage             |
|  v1 site |  You: add a contact form                     | [==|==|= |  ]     |
|          |                                              | Study Build Check |
| Projects |  I added the form under the card and…        |                   |
| * example|  > 14 commands · 6 files · 1 failure         | Likeness   93%    |
|   Snake  |  The form posts to a placeholder address…    | [=========  ]     |
|   Notes !|  [Check 2 · 93% like the original   >]       |                   |
|          |                                              | Usage         v   |
|          |  ............................................| 12 min · about $3 |
|          |  Needs you (1)        2 open questions  v    |                   |
|          |  May I run `curl …/robots.txt`?              |                   |
|          |  [Allow once] [Always] [Don't allow]         |                   |
|          |  [ Ask for a change…              ] [send]   |                   |
| Settings |  [attach]  Change it | Just ask              |                   |
+----------+----------------------------------------------+-------------------+
  drag edge          reading width setting                 drag edge
  [=] or [<] folds to a rail                               [>] folds away
```

#### Collapsing and resizing, done properly

- **Every pane edge drags**, with a visible grip on hover and focus, arrow keys when focused, and
  double-click to reset. Widths are remembered (`Prefs`). Left 200 to 360; right 280 to 480.
- **Dragging below the minimum collapses** the pane; dragging out from the edge brings it back.
- **A toggle for each pane lives in the project header**, always in the same place, with a
  shortcut each (for example Ctrl+B left, Ctrl+Alt+B right) and a command in the palette. The
  left pane's current fold arrow sits inside the pane it folds, and the right pane has none.
- **Collapsed states are useful, not blank.** Left folds to a rail of project icons with their
  status dot (as now). Right folds away completely; its header toggle shows a dot when something
  in it changed (a new check, a new pinned item).
- **Narrow windows:** panes collapse by priority, right first, then left to its rail. A pane
  opened by its toggle in a narrow window slides over the feed as a drawer and closes on Esc or a
  click outside. The side panel is never poured into the feed.
- **Focus mode** folds both with one key and restores the previous state.
- **The feed's reading width** is a setting (narrow, comfortable, wide) instead of a fixed 720;
  the column stays centred in whatever the panes leave.

#### The right pane

Today: seven cards in one scroll, mixing status, numbers, questions, actions, settings and a
destructive button. Proposed: four tabs, each one kind of thing.

- **Overview** (default). Top to bottom by how often it is read:
  1. Stage as one compact horizontal bar of four segments with the current one named, in place
     of the tall four-row stepper. It takes one line instead of a third of the pane.
  2. Likeness: the figure large, its bar, and the change since the last check.
  3. Usage, folded to one line ("12 min · about $3.21"); open it for tokens, plan limits and the
     note about estimates.
  4. Source: where it came from and what it is built with.
  Values in normal text, labels dim; no faint paragraphs.
- **Checks.** Each round, latest first: likeness, requirements met and not, the two screenshots.
  Compare two rounds.
- **Pinned.** Messages, answers and checks the person pinned.
- **Files.** The project's folder and generated assets.

Removed from the pane: the actions list and build limits (project menu), open questions (below),
the result button (project header).

#### Questions

There are two kinds, and today they live in two places with two looks: a question or approval
the build is **waiting on** (a card in the feed, which can scroll away), and **open questions**
the builder noted but did not stop for (bottom of the right pane, read-only, answered by typing
somewhere else).

Proposed: one **"Needs you" tray docked directly above the prompt box**, because that is where
the answer is given (proximity) and answering is an every-turn action (frequency).

- **Waiting questions** show in full with their buttons, one at a time with a count if several.
  The tray has the strongest contrast on the page while it holds one: the accent edge and a
  raised surface, and nothing else on the page uses that treatment.
- **Open questions** are a quiet line in the same tray ("2 open questions"), which opens the
  list in place. Each has **Answer** (puts the question into the prompt box as the thing being
  replied to, so the answer is tied to it) and **You decide**.
- With nothing pending the tray is absent: no empty box.
- The feed keeps a one-line record of each question and its answer, in the turn where it
  happened. The right pane shows nothing about questions.
- Arriving: the tray slides up once and is announced to screen readers. No pulsing.

This also settles #3104 (the list is no longer cut at five in a 300 px column). Two stale drafts
touch the same ground and should be closed or folded into this: #1502 (answer where listed) and
#634 (one-click answers).

#### Motion rules

| Change | Motion | Time |
| --- | --- | --- |
| Hover, press, focus | Fade | 120 ms (as now) |
| Pane collapse or expand, drawer | Slide, ease out; the feed's column re-centres with it | 180 ms |
| Fold or unfold in the feed (work, long prose, a tab's card) | Height ease; nothing above it moves | 150 ms |
| "Needs you" arrives | Slide up once | 200 ms |
| A new feed item while reading older ones | No scroll jump; a "New activity" button appears | fade |
| Work in progress | One spinner by the status in the project header | continuous |

No other continuous animation: the pulsing step ring and the separate sweeps go. Everything
above becomes instant when the reduced-motion setting is on, which follows the OS by default.

#### Keyboard

Today: Ctrl/Cmd+K opens the command palette, Ctrl/Cmd with +, − and 0 zooms, Esc closes the
topmost thing, and the prompt box has Enter, Shift+Enter, Up/Down history and Tab for slash
commands. macOS adds menu shortcuts for Settings, New project and Open. There is no shortcut to
focus the prompt, search, move between panes or turns, or switch project, and no list of
shortcuts anywhere.

Three layers, so the common things need no learning and the rest reward it.

**Basics: what people already expect.** These work everywhere, including while typing.

| Keys (Cmd on macOS) | Does |
| --- | --- |
| Ctrl+F | Search this project's feed; Enter and Shift+Enter step through matches; Esc returns |
| Ctrl+L | Focus the prompt box |
| Esc in the prompt box | Move focus to the feed (a second Esc no longer leaves the project) |
| Ctrl+N, Ctrl+O, Ctrl+, | New project, Open, Settings (today macOS only) |
| Ctrl+B, Ctrl+Shift+B | Fold the left pane, the right pane |
| F6, Shift+F6 | Move focus to the next or previous pane |
| Ctrl+End, with focus in the feed | Jump to latest |
| Alt+Up, Alt+Down, with focus in the feed | Previous or next turn |
| Ctrl+1 to Ctrl+9 | Switch to that project in the list |
| Enter, Ctrl+Enter | Send, exactly as today; neither is ever given another meaning |
| Ctrl+/ or F1 | Show all shortcuts |

**Chords for people who live in the app.** Every chord starts with a modifier, so nothing here
can fire while someone is typing a message: the prompt box is the main control of this app, and
a bare letter must always be a letter. A chord starts with Ctrl+K, the starter key most code editors use, and the second key is also
pressed with Ctrl held. Ctrl+K opens the command palette today and still does: the palette is
the chord's hint, each command in it shows its second key, and a Ctrl+key pressed while it is
open runs that command and closes it. Typing plain letters into the palette still searches it.
Second keys never use the editing keys (A, C, V, X, Z, Y).

| Keys (Cmd on macOS) | Does |
| --- | --- |
| Ctrl+K, then Ctrl+O or Ctrl+H | Right pane: Overview, Checks |
| Ctrl+K, then Ctrl+J | Jump to latest |
| Ctrl+K, then Ctrl+M | Focus mode (both panes folded) |
| Ctrl+K, then Ctrl+1 to Ctrl+9 | Go to that turn's start |

When a feed item itself has keyboard focus (reached with Alt+Up/Down or Tab, never while the
caret is in a text field): Enter folds or unfolds it, and the menu key or Shift+F10 opens its
actions (Copy, Pin, Link). Pin and Copy also have modified shortcuts: Ctrl+Shift+P and the
usual Ctrl+C.

No bare-letter shortcuts anywhere. An earlier draft had them (j, k, p, a, d outside text
fields); they are dropped, because focus moves in and out of the prompt box constantly and a
keystroke meant as text must never approve a command or pin a message.

**The palette holds everything.** Every command above is in the command palette with its
shortcut shown beside it, so the palette is also where shortcuts are discovered. Tooltips show a
control's shortcut.

Rules:

- One table in code defines every command, its default keys and its name; the palette, menus,
  tooltips and the shortcut sheet read from it. Nothing binds a key anywhere else.
- Keys can be changed in Settings. Every default has a modifier or is a function key.
- A shortcut never does what the person cannot also do with a visible control.
- Nothing overrides the OS or a screen reader's keys; the defaults above need checking against
  Windows, macOS and the common Linux desktops, and against input methods, before they are
  fixed.

#### Docking

Full drag-and-dock (a tiling crate) is a large change with its own accessibility cost.
Resizable, collapsible panes, tabs and pop-out windows give most of the control for a fraction
of it. Recommended: not now; revisit for the workbench once the project page has settled.

### D. Give the visual system depth

1. Reduce to four surface levels (page, card, raised, field) with visible steps, and add an
   elevation scale of three shadows used by name.
2. Add `info` and soft variants of success, warning, danger; remove the hand-made tints. Make
   warning and "best guess" separate colours in both themes.
3. One notice component (info, success, warning, danger; inline or banner) to replace the nine.
4. One selection style per kind of control: navigation, tabs, choices.
5. One primary colour. Give every screen a title in the same place.
6. Icon rules: "x" only closes or removes; one icon per meaning; consent buttons and the other
   common actions get icons; label the workbench rail or show labels on hover and focus.
7. Put `warning` and the confidence colours under the contrast test, and fix what fails.
8. Add a reduced-motion setting that follows the OS, and a high-contrast theme.

### E. Settings and the composer

1. Settings as a full screen, not a modal: section headings larger than rows, explanations at
   body size in the normal dim colour, a search field, one topic per page (all game-art settings
   together, AI split into "Your AIs" and "Add one").
2. Composer: keep attach and send in the box. Move "Approvals" and "Builder's questions" to a
   single "How this project runs" control, since both are set once. Keep "Just ask" as a visible
   switch.

### F. peasant

peasant (peasant-labs, Apache-2.0, Go with a React dashboard) records AI coding sessions by
reading each agent's own saved sessions afterwards, and shows them in a local web viewer.

- **Embedding its viewer** is ruled out: the app is Rust only, with no webview.
- **Exporting our feed in its format** has no reader today: its format lists a closed set of
  agents and has no import command. Worth an issue upstream, not code.
- **"Open this session in peasant"** for people who have it installed is cheap, but it shows the
  agent's raw session without our plans, approvals and checks, and whether sessions started over
  ACP appear in the stores it reads is untested.
- **Its ideas** are the useful part and are what section A draws on, written in our own words
  and built natively: folding work between prose with a counted summary, filtering by kind,
  an outline of prompts, hiding bookkeeping by default, reader controls.

It is about four months old, pre-1.0 throughout, with three main contributors. Recommended: take
the ideas, add the "open in peasant" action only if someone asks, and do not depend on it.

## Suggested order

Each line is roughly one roadmap item and one PR.

1. Tokens: surface levels, elevation, `info` and soft roles, contrast test widened (D1, D2, D7).
2. Project header and project menu: one status, the result button, Stop or Continue, rare
   actions and limits moved out of view (C, frequency and proximity).
3. Panes: drag to resize, collapse with toggles and shortcuts, drawer in narrow windows,
   remembered widths, focus mode, the motion rules and a reduced-motion setting (C, D8).
4. The "Needs you" tray above the prompt box, with open questions in it (C, questions).
5. Right pane as tabs: Overview rebuilt, Checks as a view (C, B3).
6. Feed: time on items, turns, prose without boxes, work folded with counts (A1 to A4).
7. Feed: outline, jump to latest, search, filters; markdown finished (A5 to A7).
8. One notice component; one selection style; icon rules (D3, D4, D6).
9. Pinning (B1) and pop-out windows for plan and checks (B4).
10. Settings as a screen with search; composer simplified (E).
11. A high-contrast theme (D8).

Steps 2 to 5 are the pane redesign and fix what is most wrong with the project page. Step 1
comes first because the tray and the panes need the contrast it provides.

## Open decisions

- Whether Simple and Advanced should stay two modes for the feed, or become one feed with
  folding and filters.
- Whether to keep the current look (near-black, hairline cards, blue accent) and deepen it, or
  pick a new direction. This study assumes the first; mock-ups would settle it.
- Whether full docking is wanted at all, and if so where (workbench only, or everywhere).
- Whether to adopt a tiling crate (licence and accessibility would need checking first).

## Design review, 22 December 2026

An independent review in the role of a senior product designer: **pass with required changes**.
The diagnosis stands; the remedy above is not to be built as written. Where this section and the
proposals disagree, this section wins. A mock-up of the revised project page exists as a design
canvas (not in this repository).

### Accepted changes

1. **One docked region above the prompt, with a height budget.** The plan card already sits
   there and the proposals left it out. Plan, "needs you" and the prompt share one region capped
   at about 40% of the pane; the plan folds to one line while something is pending; the region
   scrolls inside itself. It must work at 760×520 and at 200% zoom.
2. **The tray summarises; the feed keeps the full card.** Several pending items are a list with
   the first open. A long command is fully readable before Allow can be reached. The tray must
   not move text being read when the person has scrolled up. Buttons have a defined stacked
   layout for long languages. It is announced politely and never takes focus from the prompt.
3. **No keystroke grants an approval from a text field.** Ctrl+Enter as "Allow once" is dropped.
   No bare-letter shortcuts (already removed above). Typing with nothing focused goes to the
   prompt box.
4. **Shortcut defaults to re-pick:** Ctrl+Alt+B (AltGr+B types a character on several layouts),
   Ctrl+. (taken by an input method and, on macOS, by the system), Ctrl+End and Alt+arrows
   (caret movement inside a text field). First round ships only: the command table, shortcuts
   shown in the palette, F6, Ctrl+F, Ctrl+L.
5. **No second header row.** The title bar already carries the project name; status, the result
   button and the pane toggles join it. Stop sits beside Send while a build runs. Rare actions go
   behind a labelled "more" button, not a clickable name.
6. **Frequency per audience and phase.** The table above omits the most common beginner
   activity: watching a long build and wondering whether it is still working. The right pane
   keeps a plain "what is happening now" line with elapsed time; the stage display must still
   say "stopped here". Advanced users read work, failures and evidence each turn. Check against
   real sessions or logged counts before fixing the layout.
7. **Two tabs, not four:** Overview and Checks. Pinned lives in Overview. Generated assets for
   games need a home.
8. **Speakers and turns defined before prose loses its box:** a gutter mark, a name and a role
   per speaker; grouping by phase or check round as well as by message, because one message can
   start hundreds of items.
9. **Simple mode stays simple:** plain words in the folded work line (no command counts, no
   recovered failures shown as alarms); only folding and jump to latest. Outline, filters, search
   and pinning are Advanced, or later.
10. **Section D needs a spec before it is built:** token names, values per theme, target ratios
    (surface steps at least 1.15:1; 3:1 for edges that carry meaning), shadow recipes, where each
    level may be used, and the anatomy of the notice component.

### Corrections to the findings

- Not every feed item is the same card: step rows are unboxed, and approvals and answered cards
  have coloured edges. The point about weak hierarchy stands.
- Tool calls in Advanced mode are already inside a fold titled with a step count; the proposal
  changes its default and its summary.
- The title bar shows cost, not status. Status is in the side panel, the feed and the sidebar.
- The side panel moves into the feed below 860 px of pane width, which is about 1108 px of window
  only while the sidebar is open.

### What has to exist first

`FeedItem` has no id, no time, no builder and no file counts, and feed items are keyed by
position. Folding, pinning, turns and counted summaries all need stable ids and times, which is a
feed file version change (an older app refuses a newer file). The feed's height cache is keyed on
kind, text length and width, so per-item folding and animated pane widths both invalidate it:
panes should slide over content, not squeeze it frame by frame.

### Revised order

1. Stable ids and times on feed items.
2. Tokens, with reduced motion (D1, D2, D7), to the spec in point 10.
3. Feed: speaker marks, work folded with plain-word summary, long prose folded, jump to latest.
4. The docked region: plan, "needs you", prompt.
5. Title bar merge; Stop beside Send; rare actions behind "more".
6. Right pane: resize, collapse, Overview and Checks.

Deferred: outline rail, filters, pinning, pop-outs, focus mode, reading-width setting, Settings
as a screen, key remapping, high-contrast theme. Section F (peasant) is not UI work.

### Not yet examined

The make flow (with a game chosen, Start falls below the fold at 900 px), the empty home page,
first run, a build that is streaming or stalled, the error card, the Ask screen, game files, the
Advanced project page, the light theme beyond one page, right-to-left, and anything at other
window sizes or in other languages.

### Features suggested by the review, by value for effort

Small: Stop where Send is; a plain "what is happening now" line with a stall warning; estimated
cost and time before Start; type-anywhere goes to the prompt; suggested next requests after a
finish; an approval explained in one sentence with a risk level; "tell me when it needs me"
notification settings; sample projects on an empty home page.
Medium: original and rebuild side by side with a swipe divider; restore points per check round;
"what changed this round" in plain words; queue a follow-up while a build runs; export a build
report; links from prose to the workbench item it is about.
Large: click a spot on the preview to say "change this".

## Decisions after the review, 22 December 2026

Made by the project owner; these settle the open points above.

### Features in scope

All of the review's small and medium suggestions are part of this work. The large one (click a
spot on the preview to say "change this") is out of scope.

| Feature | Lands with |
| --- | --- |
| Stop beside Send while a build runs | Docked region |
| A plain "what is happening now" line with elapsed time and a stall warning | Right pane, Overview |
| Estimated cost and time before Start | Make flow (its own item) |
| Typing with nothing focused goes to the prompt box | Keyboard |
| Suggested next requests after a build finishes | Feed, finish card |
| Each approval explained in one sentence with a risk level | "Needs you" |
| "Tell me when it needs me" notification settings | Settings (its own item) |
| Sample projects on an empty home page | Home (its own item) |
| Original and rebuild side by side with a swipe divider | Checks |
| Restore points per check round, with "go back to this" | Moved out: roadmap item R2.13 (projects in git) |
| "What changed this round" in plain words, files in Advanced | Feed, per check round |
| Queue a follow-up while a build runs | Docked region (waiting notes exist today) |
| Export a build report | Project "more" menu |
| Links from prose to the workbench item it is about | Feed, Advanced |

### Keyboard

- **Nothing that works today changes.** Enter and Ctrl+Enter send, Shift+Enter adds a line,
  Ctrl+K opens the palette, Ctrl with +, − and 0 zooms, Esc closes the topmost thing.
- **Chords start with Ctrl+K** (Cmd+K on macOS), as described in the Keyboard section.
- **No conflicts, and none at all with the operating system.** A default may not be:
  - anything with the Windows, Super or (on macOS) Ctrl+Cmd keys;
  - Ctrl+Alt with anything (it is AltGr on many layouts and system shortcuts on Linux);
  - Alt with a letter (menu access keys on Windows and Linux; characters on macOS);
  - Alt+Tab, Alt+F4, Alt+Space, Ctrl+Esc, Ctrl+Shift+Esc, F10, F11, PrintScreen;
  - on macOS: Cmd with H, M, Q, W, Tab, Space, backtick, comma (Settings keeps it) or full
    stop, and Ctrl with an arrow;
  - the editing keys inside a text field: Ctrl/Cmd with A, C, V, X, Z, Y, Home, End or an arrow,
    and Alt/Option with an arrow or Backspace;
  - a key an input method uses while it is composing: shortcuts are ignored during composition.
- **A test enforces it.** The command table is the only place keys are bound; a test fails on a
  duplicate, on any default from the list above, and on a chord whose second key is an editing
  key. The list is checked per platform, since Cmd replaces Ctrl on macOS.
- **Still to verify on real machines** before the defaults are fixed: Ctrl+B, Ctrl+Shift+B,
  Ctrl+L, Ctrl+F, F6 and Ctrl+1 to 9 on Windows 10 and 11, macOS, GNOME and KDE, with a screen
  reader running on each, and with Chinese, Japanese and Korean input methods. The list above is
  from general knowledge, not from testing.

### Motion

Light motion is wanted, and every piece of it is off under a **Reduce motion** setting in
Settings, which follows the operating system's preference by default.

| Where | Motion | Time |
| --- | --- | --- |
| A card or fold opening or closing | Height eases; content fades in behind it | 150 ms |
| A pane folding or showing | Slides over the content | 180 ms |
| "Needs you" arriving | Slides up once | 200 ms |
| A project's feed when it is first opened | Items appear top to bottom, each growing from its top edge with a fade, 30 ms apart, capped at the items on screen | 180 ms each, under 600 ms in all |
| A new item arriving during a build | The same grow and fade, once | 180 ms |
| Hover, press, focus | Fade | 120 ms |

Two limits from how the feed is drawn: only items on screen animate (the rest take their final
size at once, so scrolling never jumps), and the "dissolve" is a fade with a short downward
slide, not a true blur, which egui cannot draw cheaply. The times and curves live in the theme
as named values, so no screen picks its own.

### Mock-up feedback

The first mock-up still read as a lot of text. Rule added to section D: **where a fact has a
shape, draw it.** Status is an icon with its word; progress is a drawn bar or ring, not a
sentence; counts sit beside an icon; a check shows its two pictures; every repeated action has
an icon. Words stay for what only words can say: the conversation and the question being asked.

## Rounds: metrics, a change list, and when to build

Added 22 December 2026 from the owner's review of the mock-up. Facts are from reading
`crates/ai/src/rebuild` and `crates/engine/src/workspace`; nothing was run.

### Metrics

The mock-up's likeness ring with its history was liked; the app should show more of this kind.

| Metric | Recorded today? | Where, or what is needed |
| --- | --- | --- |
| Rounds so far, and the limit | Yes | `CheckResult.round`; `max_rounds` |
| Likeness per check and per page | Yes | `CheckResult.similarity`, `pages[]` |
| Requirements met and not met | Yes | `CheckResult.claims[]` |
| When each check finished | Yes | `CheckResult.at_ms` |
| Time, tokens and cost for the project | Yes, totals only | `usage.json` |
| Builder turns | Last run only | `RunUsage.turns` |
| Files changed per round | No | File digests exist in memory for one run; save them per round |
| Lines added and removed per round | No | Derive from the same saved digests and file contents |
| Time, tokens and cost per round | No | Snapshot the usage totals at each round |
| Commands run and failures per round | Partly | In the activity log and feed work items, not counted per round |

Overview shows: rounds (2 of 6), likeness with its history across checks, files changed, time,
cost. Checks shows the same per round. All of it is also returned by the project's tools, so the
CLI and MCP report the same numbers (AGENTS.md rule 14).

### A change list per round

There is no changelog today. What exists: the builder's closing summary (`last_reply`), a
"Ready" line, and in refining rounds the builder is already asked for one or two plain sentences
on what it changed. Nothing is stored per round, and the project's `app/` folder is described as
a git repository but no code was found that creates or commits to it.

Proposed: each round stores a short list of changes in plain words, written for the person and
not as commit messages.

- **Shape:** three to six lines, each with a kind (added, changed, fixed, removed) and one
  sentence. The kind gives each line its icon.
- **Source:** the builder writes it as the end of its turn, in a fixed form, so it costs no
  extra request. The saved file digests give the facts to check it against: a line that names a
  file no round touched is dropped, and a round with changed files but no list falls back to
  "Changed 6 files", never to an invented sentence (rule 15).
- **Where it shows:** under each check in the Checks tab ("What changed since check 1"), and as
  one line in the feed at the end of the round. Advanced mode adds the files behind each line.
- **Restore points are not part of this redesign.** "Go back to this version" belongs with git
  support for projects (a local repository by default, or a cloned or existing one), which is
  its own roadmap item (R2.13, issue #1789). The Checks tab leaves room for the action.

### When to build and check (scratched)

**Scratched on 22 December 2026 by the project owner:** today's behaviour, a build and check
after each change, stays for now. The analysis is kept for the record; nothing below is planned.

Today, every "Change it" message sent while nothing is running starts a whole run: at least one
builder turn, then always a check round, then refining up to the limit (6 by default) until the
result is good enough. The one saving is that an unchanged result reuses the last passing
check. No setting skips the check, and even a limit of 0 runs one turn and one check. "Just ask"
never builds. A check is not cheap: a website check serves the build, captures every studied
page at every width and compares them; app and game checks build and launch the program, with
timeouts measured in minutes to hours.

So "make the button blue" costs the same ceremony as the first build. Proposed: the amount of
checking follows the size of the change.

| Level | What runs | When it is the default |
| --- | --- | --- |
| Change only | One builder turn. No check, no refining | A follow-up message on a project that has already passed a check |
| Change and check | One turn, one check, no refining | When the builder says the change was large, or several unchecked changes have built up |
| Full | Turn, check, refine until good enough | The first build, and whenever the person asks for it |

- **The person can always choose.** The send button offers the three levels; the default is
  shown on it. A "Check now" action is always available in the header and the Checks tab.
- **A check is never silently skipped for long.** One runs before a build is pinned, exported
  or marked done, and after a set number of unchecked changes.
- **An unchecked result is never shown as verified** (rule 15). The status reads "Changed, not
  checked yet", and likeness is shown greyed with "as of check 2" until the next check.
- **Several messages can be one change.** While a run is going, messages already wait and are
  folded in. The same should be possible when idle: "Add to the next change" collects messages
  and one "Build" sends them together.
- **One setting per project**, in "How this project runs": check after every change (today's
  behaviour), or check when it matters (the table above).
- **Engine first.** The level is a parameter of the run, set through the same tools the CLI and
  MCP use; the app only chooses a default.

Open decision: whether "check when it matters" becomes the default for everyone, or stays opt-in
for a release while its effect on results is watched.

## Implementation

Agreed on 22 December 2026: the redesign goes ahead as roadmap item R2.14, one pending change
per PR, in the revised order above. Every change follows the usual rules: behaviour tests that
fail without the change, relations asserted and not chosen values, both themes, keyboard and
the accessibility tree read with each screenshot, every action reachable without the GUI, and
English strings only.
