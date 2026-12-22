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

### C. Panes the person controls

1. Make the three columns resizable with remembered widths, and let the feed column's reading
   width be chosen (narrow, comfortable, wide) instead of a fixed 720.
2. Turn the side panel into tabs (Overview, Checks, Pinned, Files) instead of one long scroll,
   each card foldable, with its folded state remembered.
3. A focus mode that folds both side columns.
4. Move destructive and rare actions (Delete, Duplicate, Rename, limits) into a project menu.
5. Decide on docking separately. Full drag-and-dock (a tiling crate) is a large change with its
   own accessibility cost; resizable columns, tabs and pop-outs give most of the benefit first.
   Recommended: not now; revisit for the workbench once the project page has settled.

```
+--------+-----------+----------------------------------+------------------+
| Projects| Outline  |  Turn 3 · Claude Code · 14:02 · 6m | Overview|Checks|  |
|  rows   |  1 Make… |  You: add a contact form           | Pinned |Files  |  |
|         |  2 Darker|  Prose, no box…                    |                  |
|         |> 3 Add a…|  > 14 commands, 6 files, 1 failure |  Progress        |
|         |          |  Prose…                            |  Likeness 93%    |
|         |          |  [Check 2: 93%  open in Checks]    |  Pinned (2)      |
| Settings|          |  [ Needs you: 1 question ]         |                  |
|         |          |  [ prompt box            ] [send]  |                  |
+--------+-----------+----------------------------------+------------------+
   drag      fold            reading width                  drag, tabs
```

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
2. One notice component; one selection style; icon rules (D3, D4, D6).
3. Feed: time on items, turns, prose without boxes, work folded with counts (A1 to A4).
4. Feed: outline, jump to latest, search, filters; markdown finished (A5 to A7).
5. Resizable columns with remembered widths; reading width; focus mode (C1, C3).
6. Side panel tabs; project menu; checks as a view (C2, C4, B3).
7. Pinning and the decisions tray (B1, B2).
8. Pop-out windows for plan and checks (B4).
9. Settings as a screen with search; composer simplified (E).
10. Reduced motion and a high-contrast theme (D8).

Steps 1 to 4 change how the app feels most for the least risk. Steps 5 to 8 are the layout work.

## Open decisions

- Whether Simple and Advanced should stay two modes for the feed, or become one feed with
  folding and filters.
- Whether to keep the current look (near-black, hairline cards, blue accent) and deepen it, or
  pick a new direction. This study assumes the first; mock-ups would settle it.
- Whether full docking is wanted at all, and if so where (workbench only, or everywhere).
- Whether to adopt a tiling crate (licence and accessibility would need checking first).
