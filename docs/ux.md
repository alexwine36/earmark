# UX

The first design hypothesis for read-sync. It's meant to be argued with. The clickable version is [ux/prototype.html](ux/prototype.html); open it in a browser. The controls to its right switch sync quality, connection and reader theme.

Context: [design.md](design.md) (block-level sync, processing on the NAS, Chaptarr library) and [research.md](research.md).

## Direction

**The scene.** It's late, and you're reading in bed on your phone, in a dark room. You get up to do the dishes and tap once, and the same paragraph carries on in the narrator's voice from the phone on the counter. Next morning on the train you tap the screen, and the page opens at the paragraph you heard last. This scene is why the reader is dark-first and why one thumb has to do everything. The UI should feel like a reading lamp: the text sits in the light and everything else stays in shadow.

**Principles**

1. **One book, one position.** Reading and listening are two views of the same place, not two players. The position is a block, and both views always agree on it.
2. **The switch is one tap and never asks a question.** It acts first. If the landing is uncertain, it offers a correction afterwards.
3. **Precision is shown, not labelled.** How sure we are about a landing shows in how wide the highlight is, not in badges or percentages. Readers never see the words "anchored" or "guessed".
4. **Text first, chrome second.** In the reader and the player, controls fade out until you touch the screen. The book's own text is the best thing on screen, and that includes the listening screen.
5. **Problems sit with the book they belong to.** Processing state and errors live on the book, in plain words, with a next step. Nothing is only in the logs.
6. **Cheap by default.** System UI font, one bundled reading font, no images we don't own (covers come from the files), and transitions done in CSS. There's a true-black Night theme to save OLED battery.

**Identity.** Restrained color. The neutrals are tinted very slightly toward one moss-olive hue (≈ oklch hue 115). Moss is the accent: it marks the current position, primary actions and "synced". There's one warm amber for "close but not sure", and red only for real errors. Covers bring the rest of the color.

## The switch moment

This is the heart of the product. The mode switch is always in the same spot: a pill at the bottom-right of the reader that says **Listen** (or **Read** in the player). It's also on the lock screen and in media notifications as "Open in reader".

### Read → Listen

1. **What "here" means.** It's the block at the reading line, about 30% down the viewport, where the eye usually rests. It is not the first block on the page. If the reader tapped a paragraph in the last 10 s, that paragraph wins.
2. Tap **Listen**. Audio starts right away, and the current paragraph slides from the page into the player's "now" text (a View Transition with a shared element; a crossfade when reduced motion is on). We start playback **1.5 s before the block's start time**, so the first word isn't cut off.
3. What changes with sync quality:

| Block state | Where playback starts | What the user sees |
|---|---|---|
| **Anchored** | Block start − 1.5 s | Nothing extra. It just works. |
| **Guessed** | The low end of the block's error bound (start − bound). It's better to start a few seconds early and replay than to skip words | A small landing bar for 8 s: "Close match · ‹ Earlier · Later ›". Each tap moves one block. Using it teaches the resolver ("sample more here"). |
| **Unresolved** | The nearest anchored block **before** "here" | Landing bar: "This part isn't synced yet. Started 40 s earlier, at the last sure point." plus a **Later ›** button. |
| **Audio not processed for this chapter** | Doesn't start | The pill reads **Listen · ch. 12+** and is disabled. Tapping it explains why: "Audio sync reaches chapter 11. Listen from the start of chapter 12 anyway?" |

### Listen → Read

1. Tap **Read** in the player, or the "now" text itself. The reader opens at the block that's playing now, placed at the reading line.
2. **The landing highlight is how confidence shows:**
   - **Anchored:** one paragraph gets a soft moss wash that fades over 1.6 s. A small moss dot stays in the margin until you scroll.
   - **Guessed:** a wider, fainter wash over the block's whole error range (usually 2–4 paragraphs), with feathered edges. It means "somewhere in here", which is the truth. No text label.
   - **Unresolved:** we land at the nearest anchored block before, with the anchored-style highlight, and the landing bar says "Synced up to here. The narrator is a little further on."
3. Audio pauses when you switch to Read, by default. The setting **"Keep playing while I read"** turns on follow-along instead (below).

### Playback while reading (follow-along)

- A **mini player** sits above the page edge: play/pause, ‹ ¶ / ¶ › (skip a paragraph back or forward), and the chapter time left. Tap it to open the full player.
- The block being read aloud gets the margin dot and a very faint wash. The page **follows** the narrator: it scrolls or pages when the current block leaves the reading zone.
- If you scroll away by hand, following stops and a pill appears: **"Back to narrator ↓"**. Following never fights your thumb.
- Tap a paragraph, then **▶ from here** to make the narrator jump to it.

## Confidence: what readers see

Mostly nothing, on purpose. A reader cares about two things: "will it land in the right place?" and "is this book ready?".

- **In the reader and player:** only the width of the landing highlight and the landing bar after a switch (above). No badges on paragraphs.
- **On book detail:** a **sync map**, one thin strip for the whole book with a tick per chapter. Moss means synced, amber means close, hatched grey means not yet. Underneath is one sentence: "Synced through chapter 9 of 24 · refining". It answers "can I switch here?" at a glance.
- **For the owner:** Settings › Reader › **Show sync detail** colors every block's margin dot by state and shows its time and error bound when tapped. It's for debugging alignment on real books and is off by default.
- **In the library:** one status line per book ("Ready", "Readable · sync 41%", "Needs attention").

## Core flows

### Library → book → read

The library opens with **Continue**: the current book large, with the position in words ("Chapter 1 · about 12 min left in the chapter") and two equal buttons, **Read** and **Listen**. Picking up in either mode is the most common thing anyone does here, so it takes one tap from launch.

Below that, the library is a **list of rows**, not a grid of cards. Each row has a cover thumbnail, title and author, and a status line. Rows have room for status, and a grid doesn't. A filter row sits above it: All · Reading · Processing · Wanted · On this device. On desktop the same list becomes a two-column table with sortable columns.

Book detail, from top to bottom: cover and title; **Read / Listen** with the resume position; the sync map and status; downloads; chapters. Processing steps and errors sit in the status area, so they're never missed.

### Requesting a title (Chaptarr)

1. Tap **+** in the library and search. Results come from Chaptarr lookup and show both formats per title: "Ebook ✓ · Audiobook ✓", or "Audiobook not found".
2. Pick a title. Both formats are selected by default, because getting both is the point. Tap **Request**. That makes two Chaptarr adds, but the user sees one request.
3. The book shows up in the library at once, with the status "Requested · searching". After that it goes through Downloading 62% → Imported → Processing.
4. **Only one format arrives:** the book is readable or listenable alone. The status says "Waiting for the audiobook", with **Search again** and **Open in Chaptarr**.

### Processing status and errors

Processing on the NAS is slow and partial, and the UI says so honestly:

```
Waiting for files → Reading the ebook → Preparing audio → Matching (41%) → Refining → Ready
```

- **You can read and listen as soon as both files exist.** Sync covers more of the book over time, and the sync map fills in live.
- **Errors appear on the book row and on book detail**, in plain words, with what happened, what it means and the next step. Examples:
  - *Edition mismatch* (low anchor rate): "The audiobook and the ebook don't seem to be the same edition. Only 38% of the text was found in the audio, so the audiobook may be abridged." → **Show where** (opens the sync map) · **Sync what matches** · **Pick another file**.
  - *File unreadable*: "The EPUB couldn't be opened (DRM or a damaged file)." → **Re-import from Chaptarr**.
  - *Worker failure*: "Matching stopped at 41%: the GPU worker crashed twice, so it fell back to the CPU." That one is a notice, not an error. It's shown as information.
- One **Activity** screen lists every job and error across the library, with technical detail behind a "Details" disclosure (stage, engine, log tail). Its main home is the web, but it's shared.

### Offline (mobile)

- Book detail has **Downloads** with two rows: Ebook (1.2 MB) and Audiobook (212 MB, with "Wi-Fi only" on by default). Each row is a toggle with inline progress. The sync map comes with the ebook; it's small.
- Downloaded books get a small "on device" mark in the library.
- **When offline:** a quiet "Offline" chip in the library header. Books that aren't downloaded are dimmed, with the note "Not on this device". Positions are saved locally and merged when the connection returns. The newest position wins, and if two devices moved, a one-line note asks "Continue from your phone (ch. 4) or from the web (ch. 6)?".
- **Settings › Storage** shows the space used per book, with a delete swipe.

## Screens

| Screen | Mobile | Desktop / web | Shared in `screens` |
|---|---|---|---|
| Library (Continue + list) | ✓ | ✓, list becomes a table | ✓ |
| Book detail (status, sync map, downloads, chapters) | ✓ | ✓, as a side sheet over the library | ✓ |
| Reader | ✓ | ✓, TOC as a left panel, mini player docked at the bottom | ✓ |
| Player (listen mode) | ✓ full screen | ✓, a large panel next to the reader, or full screen | ✓ |
| Request title (search sheet) | ✓ | ✓ | ✓ |
| Activity (jobs, errors) | ✓, read-only | ✓, with retry / cancel | ✓ |
| Settings: reader, playback, server | ✓ | ✓ | ✓ |
| Storage and downloads | ✓ | – | mobile only |
| Server connection / first run | ✓ | – (the web is served by the server) | mobile only |
| Engine and config overview (read-only view of the config file) | – | ✓ | web only |

The screens differ only in layout, through container queries in the shared screens. Mobile-only pieces (downloads, storage, media session) call the data client, which is a no-op on the web.

## Theme

### Color tokens (shadcn variables, OKLCH)

The app chrome has two themes, light and dark, and follows the system. The **reader has four page themes** of its own, chosen in the reader. Day and Dusk mirror light and dark; Sepia and Night exist only in the reader. Sepia is a classic page tone that some readers rely on for long sessions. It's never the app background.

All text pairs below were checked for contrast (WCAG AA or better; most body pairs are above 10:1).

| Variable | Light | Dark |
|---|---|---|
| `--background` | `oklch(1 0 0)` | `oklch(0.17 0.006 110)` |
| `--foreground` | `oklch(0.21 0.012 110)` | `oklch(0.93 0.008 100)` |
| `--card` / `--card-foreground` | `oklch(1 0 0)` / fg | `oklch(0.205 0.007 110)` / fg |
| `--popover` / `--popover-foreground` | `oklch(1 0 0)` / fg | `oklch(0.22 0.008 110)` / fg |
| `--primary` | `oklch(0.47 0.085 118)` (moss, 6.7:1 on bg) | `oklch(0.82 0.12 112)` (11:1) |
| `--primary-foreground` | `oklch(0.985 0.01 110)` | `oklch(0.2 0.03 115)` |
| `--secondary` / `-foreground` | `oklch(0.955 0.012 110)` / `oklch(0.27 0.02 115)` | `oklch(0.25 0.008 110)` / `oklch(0.93 0.008 100)` |
| `--muted` | `oklch(0.965 0.006 110)` | `oklch(0.24 0.006 110)` |
| `--muted-foreground` | `oklch(0.47 0.012 110)` (6.2:1 on muted) | `oklch(0.7 0.01 105)` (6.7:1 on card) |
| `--accent` / `-foreground` | `oklch(0.94 0.03 112)` / `oklch(0.27 0.04 118)` | `oklch(0.28 0.03 115)` / `oklch(0.9 0.05 112)` |
| `--destructive` | `oklch(0.55 0.19 28)` | `oklch(0.68 0.17 25)` |
| `--border` | `oklch(0.91 0.008 110)` | `oklch(1 0 0 / 10%)` |
| `--input` | `oklch(0.91 0.008 110)` | `oklch(1 0 0 / 14%)` |
| `--ring` | `oklch(0.6 0.1 115)` | `oklch(0.7 0.1 112)` |
| `--radius` | `0.625rem` | |

**Extra variables** (registered in `@theme inline` like the shadcn ones):

| Variable | Light | Dark | Use |
|---|---|---|---|
| `--warning` / `-foreground` | `oklch(0.8 0.13 80)` / `oklch(0.25 0.05 70)` | same | "close match" bar, amber states |
| `--success` | = `--primary` | = `--primary` | "Ready", synced |
| `--sync-anchored` | `oklch(0.55 0.1 120)` | `oklch(0.72 0.12 115)` | sync map |
| `--sync-guessed` | `oklch(0.8 0.13 80)` | `oklch(0.75 0.12 80)` | sync map |
| `--sync-unresolved` | `oklch(0.88 0.005 110)` hatched | `oklch(0.32 0.005 110)` hatched | sync map |

**Reader page themes** (set on the reader root as `data-page="day|sepia|dusk|night"`):

| Variable | Day | Sepia | Dusk | Night (OLED) |
|---|---|---|---|---|
| `--page` | `oklch(1 0 0)` | `oklch(0.92 0.03 80)` | `oklch(0.17 0.006 110)` | `oklch(0 0 0)` |
| `--page-ink` | `oklch(0.21 0.012 110)` | `oklch(0.29 0.03 60)` | `oklch(0.88 0.008 100)` | `oklch(0.8 0.01 100)` |
| `--page-muted` | `oklch(0.47 0.012 110)` | `oklch(0.48 0.03 65)` | `oklch(0.68 0.01 105)` | `oklch(0.6 0.01 100)` |
| `--page-now` (landing / current wash) | `oklch(0.95 0.045 112)` | `oklch(0.86 0.05 85)` | `oklch(0.27 0.035 112)` | `oklch(0.2 0.03 112)` |
| `--page-mark` (margin dot) | `--primary` | `oklch(0.5 0.08 100)` | `--primary` | `oklch(0.7 0.1 112)` |

Night text is deliberately dimmer than Dusk (11:1, not 15:1), because full white on black glares in a dark room.

### Typography

- **Reading:** **Literata** (variable, OFL, designed for long-form screen reading), bundled as woff2 so it works offline. The reader can also pick **Charter** (it ships on Apple platforms; bundle it elsewhere) or **Atkinson Hyperlegible Next** for low vision. The EPUB's own fonts are offered as "Publisher".
  - Default size 19 px on mobile and 21 px on desktop, adjustable in 1 px steps from 15 to 30. Line height 1.6. Measure capped at **34em (≈ 66 characters)** at any size. Paragraphs are book-style: 1.4em first-line indent, no gap, first paragraph after a heading not indented. A "Spaced paragraphs" switch is the alternative. `text-wrap: pretty`, hyphenation on.
- **UI:** the system font (`system-ui`, so SF Pro on iOS and macOS, Roboto on Android). It costs nothing, looks native in Tauri, and contrasts cleanly with the serif. A fixed rem scale with a ratio of about 1.2: 12 / 13 / 15 (base) / 17 / 20 / 24 / 30 px. Tabular numbers for times and percentages.
- The player's "now" text uses the reading font at 1.25× the reader size, so listening still looks like a book.

### Spacing, shape, motion

- A 4 px grid. Phone margins: 20 px for chrome, 24 px for the reader. Touch targets are at least 44 px. Covers keep a 2/3 ratio and a 3 px radius (books are rectangles). Controls use `--radius`.
- **Motion conveys state only.** Most transitions take 160–220 ms with `cubic-bezier(0.22, 1, 0.36, 1)` (ease-out-quint). Exceptions:
  - The **switch**: a shared-element View Transition of the current paragraph, 320 ms.
  - The **landing wash**: it fades over 1.6 s, so the eye has time to find it.
  - Follow-along scrolling: smooth, at most 400 ms, and never while the user is touching the screen.
- `prefers-reduced-motion`: the switch becomes a 120 ms crossfade, the wash stays at full strength for 1.6 s and then disappears without a fade, and following jumps instead of scrolling.
- z-index scale: content 0 → sticky chrome 10 → mini player 20 → sheet backdrop 30 → sheet 40 → landing bar / toast 50 → tooltip 60.

## `ui` package components

shadcn primitives used as they come: Button, Toggle, ToggleGroup, Slider, Sheet, Drawer, Dialog (rarely), DropdownMenu, Tabs, Input, Command (search), Progress, Skeleton, Sonner (toasts), Switch, ScrollArea, Tooltip, Badge.

Our own components (in `ui`, so they have no data dependencies):

| Component | Notes |
|---|---|
| `BookCover` | Cover image with a typographic fallback (title and author on a color derived from the title). Loading skeleton. |
| `BookRow` | Cover, title and author, `StatusLine`, "on device" mark, dimmed offline state |
| `ContinueCard` | The current book, position in words, Read / Listen |
| `StatusLine` | One line of status with a dot: ready / readable · n% / processing stage / needs attention / wanted / not on device |
| `SyncMap` | Strip of chapter ticks colored by sync state, with a "you are here" marker. Tapping a chapter shows its state in a tooltip. |
| `ProcessingSteps` | The stage list, with the active stage and its percentage |
| `BookIssue` | Error or notice block: title, plain explanation, actions, "Details" disclosure |
| `ModeSwitch` | The Read / Listen pill, with disabled and explained states |
| `LandingBar` | Bar that appears after a switch: message plus Earlier / Later, auto-hides after 8 s |
| `ReaderPage` | Renders blocks; owns the reading line, the landing wash, the margin dot, follow-along and "Back to narrator" |
| `ReaderSettings` | Page theme, font, size, spacing |
| `MiniPlayer` | Compact transport for follow-along |
| `Transport` | Play/pause, −15 s / +30 s, ¶ back / forward, speed, sleep timer |
| `NowText` | The player's large "now" paragraph, with fades at top and bottom |
| `Scrubber` | Chapter-relative slider with chapter ticks; shows unsynced ranges hatched |
| `DownloadRow` | Format, size, toggle, progress, Wi-Fi-only |
| `RequestResult` | Lookup result with format checkboxes |
| `OfflineChip` | Connection state |

### First Storybook stories

- **Components:** `StatusLine` (all states), `SyncMap` (full / partial / edition mismatch / not started), `ModeSwitch` (Listen / Read / disabled with an explanation), `LandingBar` (close / unsynced / auto-hide), `BookIssue` (error / notice), `BookCover` (image / fallback / loading), `Transport`, `ReaderPage` in all four page themes with long and short paragraphs.
- **Pages:** Library (typical / empty first run / offline / all-processing), Book detail (ready / processing 41% / edition mismatch / ebook-only), Reader (idle / follow-along / after landing anchored / guessed / unresolved), Player (playing / unsynced chapter).
- **Interactions (play functions):**
  1. Read → Listen on an anchored block: playback starts at block start − 1.5 s, no landing bar.
  2. Read → Listen on a guessed block: the landing bar appears; **Later ›** moves one block; the bar hides after 8 s.
  3. Listen → Read: the reader scrolls the playing block to the reading line, and the wash width matches the state.
  4. Follow-along: a manual scroll shows "Back to narrator"; tapping it scrolls back and resumes following.
  5. Request: search, both formats selected, Request → the row shows "Requested · searching".
  6. Offline: an undownloaded book is dimmed, and tapping it explains why.

The play functions run against a fake data client with one fixture book. Its block map mixes anchored, guessed and unresolved ranges, so stories and interaction tests share one source of truth.

## Direction for the next design push (2026-12-10)

Earmark is **an ebook reader and listener first**. Everything else (Chaptarr, processing, requests) is there to make reading and listening better, and stays out of the way.

- **The library shows books you can read or listen to.** Wanted, missing-file and processing books are hidden by default, behind filters that start switched off. A book appears as soon as either format is usable.
- **Ebooks and audiobooks are equal.** One book, one entry, one theme, whichever formats it has. Unlike Audiobookshelf, nobody picks "ebook library" or "audiobook library". A book with only one format still looks complete; the missing format is a quiet detail, not a warning.
- **A proper library display:** covers, a real "Continue" shelf, sorting and filters, and a book page (with the sync map) designed together, not one screen at a time.
- **A unified theme for books:** the reader, the player and the library share one visual language, so moving between reading, listening and browsing feels like one app.

The current library (all Chaptarr books, with "Wanted" rows) is a placeholder from the server work and gets replaced in this push.

## Decisions (2026-12-09)

1. **Switching to Read pauses the audio.** Follow-along stays opt-in.
2. **Guessed blocks start early.** Replaying a few seconds (up to about 20 s) beats missing words.
3. **Page turns are the default, with scrolling as an option.** Turning pages feels better to readers, and a slipped finger can't lose your place. The reader paginates with its own CSS-columns paginator over the block model (see design.md, "Web reader and listener").
4. **One user.** Positions are not per user in v1.
5. **Chaptarr requests follow the user's Chaptarr configuration** (which formats and profiles they've set up), defaulting to both formats.

## Still open

- **Sync detail:** show it permanently while tuning, or keep it behind the setting?
- **Audio downloads:** whole book on Wi-Fi, or only the next few chapters?
- **Lock-screen "Open in reader":** worth the custom iOS action?

## Wording

UI copy says "the server" or "processing", never "your NAS" or "self-hosted". A hosted version may come later ([ideas.md](ideas.md)), and the same screens should read correctly in both.
