# UX

The first design hypothesis for Earmark. It's meant to be argued with. The clickable version is [ux/prototype.html](ux/prototype.html); open it in a browser. The controls to its right switch sync quality, connection and reader theme.

Context: [design.md](design.md) (block-level sync, processing on the NAS, a library read from folders) and [research.md](research.md).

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

This is the heart of the product. The mode switch is always in the same spot: **Listen from here** at the bottom of the reader's controls (a tap on the page shows them; in follow-along the first tap picks a paragraph instead; see "Design push decisions"), and a **Read** pill at the bottom-right of the player. It's also on the lock screen and in media notifications as "Open in reader".

### Read → Listen

1. **What "here" means.** It's the block at the reading line, about 30% down the viewport, where the eye usually rests. It is not the first block on the page. If the reader tapped a paragraph in the last 10 s, that paragraph wins.
2. Tap **Listen**. Audio starts right away. The current paragraph is planned to slide from the page into the player's "now" text (a View Transition with a shared element; a crossfade when reduced motion is on); today the switch is instant. We start playback **1.5 s before the block's start time**, so the first word isn't cut off.
3. What changes with sync quality:

| Block state | Where playback starts | What the user sees |
|---|---|---|
| **Anchored** | Block start − 1.5 s | Nothing extra. It just works. |
| **Guessed** | The low end of the block's error bound (start − bound). It's better to start a few seconds early and replay than to skip words | A small landing bar for 8 s: "Close match · ‹ Earlier · Later ›". Each tap moves one block. Using it teaches the resolver ("sample more here"). |
| **Unresolved** | The nearest anchored block **before** "here" | Landing bar: "This part isn't synced yet. Started 40 s earlier, at the last sure point." plus a **Later ›** button. |
| **No synced audio here** | Doesn't start | The pill reads **Listen from here · not synced here** (**· not synced** before any matching, **· no audio** on a book without one) and looks disabled. Tapping it explains why in one line, such as "Audio sync doesn't reach this part of the book yet." |

### Listen → Read

1. Tap **Read** in the player, or the "now" text itself. The reader opens at the block that's playing now, placed at the reading line.
2. **The landing highlight is how confidence shows:**
   - **Anchored:** one paragraph gets a soft moss wash that fades over 1.6 s. A small moss dot stays in the margin until you scroll.
   - **Guessed:** a wider, fainter wash over the block's whole error range (usually 2–4 paragraphs), with feathered edges. It means "somewhere in here", which is the truth. No text label.
   - **Unresolved:** we land at the nearest anchored block before, with the anchored-style highlight, and the landing bar says "Synced up to here. The narrator is a little further on."
3. Audio pauses when you switch to Read, by default. **"Keep playing while I read"**, in the reader's Aa sheet (and the player's Aa), turns on follow-along instead (below).

### Playback while reading (follow-along)

- The page **follows** the narrator: it scrolls or pages when the current block leaves the reading zone.
- Paging away by hand stops following. Following never fights your thumb.
- The mini player, the narrator's paragraph, **Back to the narrator** and picking a paragraph to **Play from here** are under "Design push decisions", "Follow-along mini player".

## Confidence: what readers see

Mostly nothing, on purpose. A reader cares about two things: "will it land in the right place?" and "is this book ready?".

- **In the reader and player:** only the width of the landing highlight and the landing bar after a switch (above). No badges on paragraphs.
- **On book detail:** a **sync map**, one thin strip for the narrated book with a segment per chapter, as long as its text (notes and sources aren't narrated, so they're left out, and a line says so). Moss means synced, amber means close, hatched grey means not yet. Underneath is one sentence with the same share: "About 45% synced (5 h 10 min of 11 h 30 min) · refining", the percentage alone without an audio length, "Fully synced" when it all is, "Not synced yet" before anything is. It answers "can I switch here?" at a glance; the chapter list's dots show where the gaps are.
- **In the library:** at the List size, one status line per book ("Ready", "Readable · sync 41%", "Readable · not synced" for both formats with no sync yet, "Needs review" for an unsure match, "Needs attention"). "Imported" never shows.

## Core flows

### Library → book → read

The library opens with **Continue**: the current book large, with the position in words ("Chapter 1 · about 12 min left in the chapter", from the last saved position; "Author · N%" before a book has one) and two equal buttons, **Read** and **Listen**. Picking up in either mode is the most common thing anyone does here, so it takes one tap from launch.

Below that is a **cover grid**, with a search box, filter chips (Reading · Finished · Ebook · Audiobook · Needs review) and a **Sort** menu (Recent · Title · Author · Added). Settings › Appearance › Library size picks Compact, Large or List; List brings back rows. Details: "Design push decisions (2026-12-11)", Library.

Tapping a book opens its **book page**, from top to bottom: cover and title in the tinted header; **Read / Listen** with the position in words; the synopsis; the needs-review panel, when there is one; the sync map and status; chapters, folded. Downloads join it on mobile. Processing steps and errors sit in the status area, so they're never missed.

### Requesting a title (Chaptarr)

On hold: Earmark reads the library from folders and has no Chaptarr integration now (design.md, "Library scan"). Kept for when integrations return as optional add-ons.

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
| Library (Continue + cover grid) | ✓ | ✓ | ✓ |
| Book page (status, sync map, downloads, chapters) | ✓ | ✓, its own page | ✓ |
| Reader | ✓ | ✓, contents in a sheet from the left, mini player floating at the bottom | ✓ |
| Player (listen mode) | ✓ full screen | ✓ full screen | ✓ |
| Request title (search sheet) | ✓ | ✓ | ✓ |
| Activity (jobs, errors) | ✓, read-only | ✓, with retry / cancel | ✓ |
| Settings: Theme, Tint from cover, Library size (reading settings are in the reader's Aa) | ✓ | ✓ | ✓ |
| Storage and downloads | ✓ | – | mobile only |
| Server connection / first run | ✓ | – (the web is served by the server) | mobile only |
| Engine and config overview (read-only view of the config file) | – | ✓ | web only |

The screens differ only in layout, through container queries in the shared screens. Mobile-only pieces (downloads, storage, media session) call the data client, which is a no-op on the web.

## Theme

### Color tokens (shadcn variables, OKLCH)

The app chrome has two themes, light and dark, and follows the system unless Settings › Appearance picks one. The **reader has four page themes** of its own, chosen in the reader. Day and Dusk mirror light and dark; Sepia and Night exist only in the reader. Sepia is a classic page tone that some readers rely on for long sessions. It's never the app background. Until the reader picks one, the page follows the app theme: Day in light, Dusk in dark.

All text pairs below were checked for contrast (WCAG AA or better; most body pairs are above 10:1).

| Variable | Light | Dark |
|---|---|---|
| `--background` | `oklch(0.975 0.01 85)` (warm paper) | `oklch(0.17 0.006 110)` |
| `--foreground` | `oklch(0.21 0.012 110)` | `oklch(0.93 0.008 100)` |
| `--card` / `--card-foreground` | `oklch(1 0 0)` / fg | `oklch(0.205 0.007 110)` / fg |
| `--popover` / `--popover-foreground` | `oklch(1 0 0)` / fg | `oklch(0.22 0.008 110)` / fg |
| `--primary` | `oklch(0.47 0.085 118)` (moss, 6.2:1 on paper) | `oklch(0.82 0.12 112)` (11:1) |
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
| `--warning` / `-foreground` | `oklch(0.65 0.15 70)` (3.1:1 on paper) / `oklch(0.25 0.05 70)` (4.8:1) | `oklch(0.8 0.13 80)` / same | "close match" bar, amber states |
| `--success` | = `--primary` | = `--primary` | "Ready", synced |
| `--sync-anchored` | `oklch(0.55 0.1 120)` | `oklch(0.72 0.12 115)` | sync map |
| `--sync-guessed` | = `--warning` | `oklch(0.75 0.12 80)` | sync map |
| `--sync-unresolved` | `oklch(0.88 0.005 110)` hatched | `oklch(0.32 0.005 110)` hatched | sync map |

**Cover tint** (on the Continue header, the book page header and the player; never the reader). The container gets the class `tint`, and `useTint(book.tint)` from `@repo/screens/appearance` gives its style: `--tint-h`, the cover's hue, and `--tint-c: 1`. With no cover, a near-grey cover (chroma below 0.02) or "Tint from cover" off, it gets no style and falls back to neutral: hue 110 at a fifth of the chroma. Every chroma below is multiplied by `--tint-c`.

| Variable | Light | Dark | Use |
|---|---|---|---|
| `--tint` | `oklch(0.91 0.035 H)` | `oklch(0.26 0.05 H)` | the container |
| `--tint-foreground` | `oklch(0.24 0.03 H)` (12.5:1 or more) | `oklch(0.95 0.015 H)` (13:1 or more) | titles, body |
| `--tint-muted-foreground` | `oklch(0.44 0.04 H)` (5.9:1 or more) | `oklch(0.78 0.03 H)` (7.6:1 or more) | author, position |
| `--tint-button` / `-foreground` | `oklch(0.47 0.11 H)` / `oklch(0.98 0.01 H)` (5.8:1 or more) | `oklch(0.86 0.07 H)` / `oklch(0.22 0.04 H)` (11:1 or more) | the strong **Listen** button; 4.7:1 or more against `--tint` |

The ratios are the lowest over every hue, in steps of 2°, with out-of-gamut colours clipped to sRGB.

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

- **Reading:** **Literata** (variable, OFL, designed for long-form screen reading), bundled as woff2 so it works offline. It's the only reading font for now; a font choice is in [ideas.md](ideas.md).
  - Default size 19 px on mobile and 21 px on desktop, adjustable in 1 px steps from 15 to 30. Line height 1.6. Measure capped at **34em (≈ 66 characters)** at any size. Paragraphs are book-style: 1.4em first-line indent, no gap, first paragraph after a heading not indented. `text-wrap: pretty`, hyphenation on.
- **UI:** the system font (`system-ui`, so SF Pro on iOS and macOS, Roboto on Android). It costs nothing, looks native in Tauri, and contrasts cleanly with the serif. A fixed rem scale with a ratio of about 1.2: 12 / 13 / 15 (base) / 17 / 20 / 24 / 30 px. Tabular numbers for times and percentages.
- The player's "now" text uses the reading font at 1.25× the reader size, so listening still looks like a book.

### Spacing, shape, motion

- A 4 px grid. Phone margins: 20 px for chrome, 24 px for the reader. Touch targets are at least 44 px. Covers keep a 2/3 ratio and a 3 px radius (books are rectangles). Controls use `--radius`.
- **Motion conveys state only.** Most transitions take 160–220 ms with `cubic-bezier(0.22, 1, 0.36, 1)` (ease-out-quint). Exceptions:
  - The **switch** (planned): a shared-element View Transition of the current paragraph, 320 ms.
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
| `BookRow` | The List size row: cover with its progress bar, title and author, `StatusLine`, "on device" mark, dimmed offline state. No format icons. |
| `ContinueCard` | The current book, position in words, Read / Listen |
| `StatusLine` | One line of status with a dot: ready / readable · n% / readable · not synced / processing stage / needs attention / needs review / not on device |
| `SyncMap` | Strip with a segment per chapter, colored by sync state |
| `ProcessingSteps` | The stage list, with the active stage and its percentage |
| `BookIssue` | Error or notice block: title, plain explanation, actions, "Details" disclosure |
| `ModeSwitch` | The Read / Listen pill, with disabled and explained states |
| `LandingBar` | Bar that appears after a switch: message plus Earlier / Later, auto-hides after 8 s |
| `ReaderPage` | Renders blocks; owns the reading line, the landing wash, the margin dot, follow-along and "Back to the narrator" |
| `ReaderSettings` | The Aa sheet: page colour, text size, layout, Keep playing while I read |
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
  4. Follow-along: paging away shows "Back to the narrator"; tapping it goes back and resumes following.
  5. Request: search, both formats selected, Request → the row shows "Requested · searching".
  6. Offline: an undownloaded book is dimmed, and tapping it explains why.

The play functions run against a fake data client with one fixture book. Its block map mixes anchored, guessed and unresolved ranges, so stories and interaction tests share one source of truth.

## Direction for the next design push (2026-12-10)

Earmark is **an ebook reader and listener first**. Everything else (matching, processing) is there to make reading and listening better, and stays out of the way.

- **The library shows books you can read or listen to.** Only books with a file on disk exist now (no wanted or missing books). Processing books are hidden by default, behind filters that start switched off. A book appears as soon as either format is usable.
- **Ebooks and audiobooks are equal.** One book, one entry, one theme, whichever formats it has. Unlike Audiobookshelf, nobody picks "ebook library" or "audiobook library". A book with only one format still looks complete; the missing format is a quiet detail, not a warning.
- **A proper library display:** covers, a real "Continue" shelf, sorting and filters, and a book page (with the sync map) designed together, not one screen at a time.
- **A unified theme for books:** the reader, the player and the library share one visual language, so moving between reading, listening and browsing feels like one app.

- **Matching the user can check.** The scan pairs ebooks with audiobooks itself and flags what it isn't sure of (`LibraryBook.match`: `needsReview`, with reasons and the copies). The redesign adds:
  - a **"Needs review"** library filter, off by default like the others;
  - a review panel on the book page, "Is this the same book?": both copies' titles and authors side by side, with **Confirm**, **Split**, **Pair with another book** and, for duplicate copies, **Use this copy**. It's backed by `POST /api/books/:id/confirm`, `/split`, `/pair` and `/choose`; the user's answer always wins over later scans.

The plain list from the server work was replaced in this push (below).

## Decisions (2026-12-09)

1. **Switching to Read pauses the audio.** Follow-along stays opt-in.
2. **Guessed blocks start early.** Replaying a few seconds (up to about 20 s) beats missing words.
3. **Page turns are the default, with scrolling as an option.** Turning pages feels better to readers, and a slipped finger can't lose your place. The reader paginates with its own CSS-columns paginator over the block model (see design.md, "Web reader and listener").
4. **One user.** Positions are not per user in v1.
5. **Chaptarr requests follow the user's Chaptarr configuration** (which formats and profiles they've set up), defaulting to both formats.

## Design push decisions (2026-12-11)

Drawn on the "Earmark library directions" design canvas (claude.ai artifact, owner-only). Direction **A/C** won: A's moss-dark "reading lamp" base and layouts, with C's cover tint. This replaces the "list of rows" library above: rows survive as the List size.

**Library**
- **Continue** sits at the top, inside the cover-tinted header, with equal **Read** and **Listen** buttons.
- **Search** is one box above the chips, in the moss area, not the tinted header. It finds books with every word typed in the title, author, narrator or series, ignoring case, accents (ł, ø, ß too) and curly apostrophes, in the loaded list; nothing goes to the server. It narrows the list together with the chip and the sort, and leaves Continue as it is. No fielded syntax. With no match: "No books match “…”.", or with a chip on, "Nothing in Ebook matches “…”.", since the chip may be what hides the book. The book count is announced to screen readers as it changes.
- **Filters** are A's chips: Reading · Finished · Ebook · Audiobook · Needs review (amber dot). Reading is the books opened and not finished. A **Sort** menu (Recent · Title · Author · Added · Series) sits beside the book count. **Added** puts the books the scan found last first; a book keeps when it was first found across rescans, and two books that pair keep the earlier. **Series** goes by series name, then number as a number ("2" before "2.5" before "10"), unnumbered books after the numbered ones; books in no series follow, by title. **Author** orders each author's books the same way.
- **Series** shows as "Dune #2" under the title, in the grid, the List and on the book page. The book page's **In this series** row lists the library's books of the series in order, a number it lacks as a quiet "#3 not in library" ("#3–4" for a run).
- **Up next:** when the book opened last is finished and the library has the next number of its series ("3" or "2.5" after "2", never "4" past a missing "3") and it isn't finished, Continue offers it, labelled "Up next", with its series and number for the position, and the format used last for the finished book in the cover's hue. Otherwise Continue is the unfinished book opened last.
- **Each book** is its cover, then its title (two lines at most), then two format icons, book and headphones. A missing format's icon is faded. The format you used last is drawn in the accent colour.
- **Progress** is a 4 px bar along the cover's bottom edge, inside the cover, with no extra spacing (5 px at Large size). There's no bar before you start, and a full one once you finish.
- **List size** rows carry the same cover-edge progress bar, beside the title, author and status line. They have no format icons.

**Book page:** its own page, in A's layout, with the cover beside the title, in a cover-tinted header, and "Narrated by …" under the author when the files name a narrator. Below the header: Read / Listen with the position in words, the synopsis, the "needs review" panel (when there is one), the sync map, bookmarks (when there are any), then chapters. When processing stopped, the reason sits under the sync map with **Sync again**, which queues the book (`POST /api/books/:id/process`); a Ready book has it too when part of its processing failed. A Ready book short of 100% only because some text isn't narrated doesn't: syncing again would come out the same. Sync again keeps the book's current sync until the new run is ready, and keeps it if the run fails. The cover carries the same progress bar. On a book with one format, the missing one is a quiet "No ebook" or "No audiobook" in place of its button, not a faded button. In the player, an audiobook-only book has no Read button.
- **The synopsis** is the book's own description, read once by the library scan: the EPUB's `dc:description`, else the audiobook's description or comment tag, as plain text with its paragraphs. It shows four lines in the reading face, with **More** when there's more. With no description in the files, there's no synopsis and nothing in its place. Nothing is looked up online.
- **Chapters** sit folded under a "Chapters" heading with their count. They start open once the book is started, so where you are shows (the current chapter is marked), and folded before then, so the synopsis leads. Tapping a chapter opens the reader at its start, or for an audiobook alone the player at its start; the saved position doesn't override it.
- **Bookmarks** are each reader's own, listed in book order: the chapter, the start of the paragraph (the time, for an audiobook alone) and the note. Tapping one opens the book there in the mode it was last in: Read at the paragraph, Listen at the moment it was set, or from the paragraph's start for one set while reading. Each row adds or edits a note and removes the bookmark. One whose paragraph a rescan took away opens at its time, or sorts last without one.
- **The bookmark button** sits in the reader's top bar (after Contents) and the player's (before Aa). It's filled while the place is bookmarked. A tap marks the paragraph, with the playhead while listening, and a second tap removes the mark. Listening without a sync map (an audiobook alone, or before processing finishes), the place is the playhead: a bookmark within 10 seconds of it is here.
- **Chapter names** are the same on the book page and in the reader's Contents. Front matter is dropped by its heading (cover, title page, copyright, contents, dedication, praise…, also by…, about the author), and so is a contents page under another name (What If?'s "Questions"): one most of whose paragraphs link into the book, unless it opens a part ("Part One" listing its chapters). An untitled file continues the chapter before it. "Chapter N" appears only in a book without headings. Where the EPUB has its own table of contents (`nav.xhtml`, else `toc.ncx`), it names the chapters and nests them (one indent: a part's chapters, the notes' sections), and an entry partway through a file starts a chapter there, to name and open (the sync map still counts the whole chapter). An entry nests only inside one that's listed. It never decides what's narrated or where the headings end a chapter, so the sync line and map read the same with or without it. A label for where to start ("Begin Reading") names nothing.
- **Finished** is each reader's own, kept as a log of marks: finished, not finished, reading again, not started. The latest one decides, so changing your mind adds a mark rather than undoing one, and a mark never moves your place. The finished marks count the times you've read the book (`timesFinished`, no UI yet), except one that "not finished" cancelled: a mistake isn't a read. A book is finished when the reader gets to its end: the last block of the last narrated chapter itself, on screen in the reader (notes, sources, the index and other back matter don't count, so jumping there mid-book doesn't finish it; see `unnarrated`), or while listening, the audio's last 30 s, for the closing credits. "Mark as finished" does it by hand, from the book page. A finished book leaves Continue and Reading, sits under the **Finished** chip, and its place line on the book page says "Finished". Books already at 100% when this came in count as finished once.
- **Opening a finished book** whose place is its end starts at its beginning, and saves nothing until the reader turns a page or the audio moves on; then they're reading it again, which still counts the time before. One marked finished short of its end (a mistake, or done with it early) opens at its place, so a mistaken mark never loses it: reading on from there saves from there and cancels the mark. Either way, once they're reading it again it's back in Continue and Reading, and reaching the end finishes it again.
- **On two devices**, the latest mark wins, like the newest position. A device that had the book open when it was finished elsewhere doesn't un-finish it.
- **The marks** are small text buttons at the end of the place line, not big controls: "Mark as finished", or once it is, "Mark as not finished"; and "Mark as not started" once the book is opened or finished. "Mark as not started" asks first ("This forgets where you are in the book"); it forgets the place (kept in its mark, so it can be brought back later) and leaves the bookmarks and the listening speed. A mark's buttons wait while it's saved. When two books pair, both books' marks come along and the latest decides.
- **The needs-review panel** shows each copy's path from the folder the copies share, not the full server path.

**Settings** is a short list, each entry its own page and route (`/settings/<page>`): **Appearance**; **Account** (who is signed in, sign out, the sign-in provider, API keys); and for admins **Server** (Library, Jobs, Users, Activity, and later anything server-wide). A non-admin never sees Server, and opening its route (or Library's) lands on the list. With sign-in off (`AUTH_DISABLED`) everyone is an admin: Server shows Library, but not Users or Activity, which are about sign-in. New settings join the page they belong to, not the list.

**Settings › Server › Library** (`/settings/server/library`, admins only) is how an admin fixes what the library scan got wrong, sure or not. It's a list with actions, not a dashboard. One line under the title says so: how the server put each book together from its files, and that a decision stays through every scan.
- **Every book**, with a search box and a **Needs review** chip (a pill, as in the library), by title. With the chip on and nothing to review: "No books need review. Every book is matched." Each row shows the title, the author and why its ebook and audiobook are one ("Paired by ISBN or ASIN", "series and number", "title and author" or "hand"), with the amber dot when it needs review. Tapping a row opens its copies (paths from the folder they share), the same list as the book page's review panel: **Not this book** takes a copy out, **Use this copy** picks among copies of one format, and **Join with** makes another book part of this one. Joining an ebook-only book with an audiobook-only book pairs them. Joining books that share a format makes every copy of it one book, overriding any older split between them; this book's copies stay in use (so its sync and its place in the files don't move) and its ebook stays paired with its audiobook, and **Use this copy** can pick another. **Not this book** is on every copy of a book with more than one: a copy with others of its format leaves them (if it was the one in use, another takes over, still paired with the other format), and the only copy of a format leaves the other format. The rest stay together, even where a join only held them through that copy. A book that needs review also has **Looks right**. A book with both formats and no review pending has **Sync again**, synced or not: it asks first, since it starts the sync over; the book keeps its current sync until the new run finishes. (The book page keeps its own rule: Sync again only where processing failed.)
- **Your decisions**, newest first: one row per action that overrides the scan (a pairing, **Not this book**, a join, a choice of copy), with the books it was about (cover, title, author) and their file paths folded under **Files** (a copy no book holds any more shows as its path), and one **Undo**, which undoes all of it: the scan decides about those copies again. A decision about the same two copies replaces the older one instead of stacking on it: joining then splitting leaves only the split, and undoing that goes back to the scan's own match, not to the join.
- Positions, bookmarks and when a book was added move with a join or an undo by the same rules as a pairing or a split.
- If a scan changed either book since the page showed it, the action is refused and the page shows the library as it is now.
- In the library, with the **Needs review** chip on and a book needing review, an admin sees "Fix matches in Settings › Server › Library", which opens this page with its own chip on.

**Settings › Server › Jobs** (`/settings/server/jobs`, admins only) shows what the server is working on, so a busy server or a book that seems stuck needs no `docker logs`. Read-only: actions stay on the book page and Library. It asks the server again every 5 s while the page is shown; when that fails it keeps what it showed, says when that's from, and backs off as any screen that fails to load (signed out, it stops and asks to sign in).
- **Running now**: each book being processed, with its work (First pass, Round N, Sync again, Sync update (map, text or audio), Improving sync), its chunks done of the run's or, for Improving sync, the share of the audio checked, and when it started.
- **Waiting**: the books in the order the server takes them (the same rule it leases by), the first 100 and "And N more.", and why Improving sync waits: the server is busy (its load against `DENSE_MAX_LOAD`), or `DENSE_PASS` is off.
- **Recent**: the last 50 finished runs, newest first: the work, how it ended (Ready, Updated, Failed with its error, or Kept the sync it had, with why: an update that failed, or a dense round that would have made the sync worse), when, and how long it took. A book gone from the library since shows its title without a link.
- Each title opens its book page.

**Wide screens (user decision, 2026-12-17).** This replaces the single centred column for the library and Settings. From 64rem (1024 px) of width, the library (`/`) and every settings page sit beside a **sidebar**:
- **Library**, with its filters under it (Reading · Finished · Ebook · Audiobook · Needs review), each a link (`/?filter=reading`) that opens in a new tab too. Series stays a sort, in the Sort menu.
- **Settings**: Appearance, Account and, for admins, Server with its Library and Jobs under it. The server's version sits at the sidebar's foot.
- The open page is marked (`aria-current="page"`). The sidebar is a `nav` landmark.
- Nothing shows twice: beside the sidebar, the library has no chip row and no Settings button, and settings pages have no Back. `/settings` goes on to Appearance, replacing itself in the history; narrower, it's the list again.
- The filter that's on is the URL's (`?filter=`), for the chips and the sidebar alike.
- Book pages, the reader and the player keep their own focused layout, with no sidebar. Phones and narrow windows (and the phone app) are as before. There's no setting for it.

**Appearance settings** (Settings › Appearance). These are the only app settings; everything else is one fixed design. Reading settings live in the reader's Aa sheet (below).

| Setting | Options | Default |
|---|---|---|
| Theme | Dark · Light · System | System |
| Tint from cover | on / off | on |
| Library size | Compact (3 per row) · Large (2 per row) · List | Compact |

They're kept on the device (localStorage on the web), in `useAppearance()` from `@repo/screens/appearance`. The theme is applied by a script in the page head, so there's no flash on load.

- **Cover tint** colours the Continue header, the book page header and the whole player, taken from the book's cover. In dark it's a deep shade of the cover's hue with light text. In light it's a pale wash with dark text and a strong cover-hue **Listen** button. The reader page is never tinted. The library chrome and the progress fills stay moss.
- **Light theme** uses a warm paper background (`oklch(0.975 0.01 85)`, as drawn), not pure white. Its amber is darker so it stays readable on paper. `--background` and `--warning` under "Theme" are these values.

**Reader: text first, controls on tap** (closer to Apple Books)
- **By default** the reader shows only the book's title at the top, the page, and the page number at the bottom. Text is justified and hyphenated.
- **A tap on the middle of the page** shows the controls, and the page dims behind them:
  - a top bar: back (**Back to the book**, to the book page), chapter, contents, bookmark, Aa;
  - a floating bottom panel: page scrubber, "p. 84 of 412 · 9 min left in chapter", search, and **Listen from here**.
- **Taps near the edges** turn the page.
- **Aa** holds the page colour (Day · Sepia · Dusk · Night), text size, layout (Pages · Scrolling) and **Keep playing while I read**. The page colour follows the app theme until the reader picks one.
- **Search** (the magnifier at the left of the bottom panel) opens a panel: type a word or a phrase, and after a short pause the matches list in reading order, each with the words around it and its chapter. Case and accents don't matter; with no exact match, close spellings show instead. Tapping one opens the reader there with the landing highlight; Escape or close leaves you where you were. The panel keeps the last search.
- A disabled **Listen from here** explains itself in one line when tapped (see "The switch moment").
- The landing highlight after a switch is unchanged.
- **The book's own contents page** works: an entry that is one link into the book opens there (a chapter's start, or the paragraph its `#id` names), from anywhere on the entry, edge-zone taps included. Links out of the book, and links inside prose, stay plain text.

**Follow-along mini player** ("Keep playing while I read")
- **The bar:** a floating bar at the bottom of the page, in the cover tint. Left to right: a small cover with its progress bar, the chapter, time left and speed, then ‹¶, play/pause and ¶›. Tapping the cover or the text opens the full player. The page number is hidden while the bar is up.
- **Current paragraph:** a very faint moss wash, plus the margin dot.
- **Paging away** stops following. A **Back to the narrator · p. 87** button appears above the bar.
- **Taps while following along:**
  - a tap on a paragraph outlines it, and **Play from here** appears;
  - a tap on another paragraph moves the pick there;
  - a tap on the picked paragraph again, or off the text, clears the pick and opens the controls;
  - taps near the edges still turn the page;
  - the keyboard's **Show controls** never picks a paragraph.
- Outside follow-along, a tap shows the controls.
- Highlight and Copy next to Play from here were suggestions from the canvas; neither has been planned.

**Player:** tinted from the cover. From top to bottom:
- a top bar: back (**Back to the book**), the bookmark and Aa (the reading settings, so text size and "Keep playing while I read" are reachable while listening);
- a large cover;
- the chapter and title;
- the sentence being read now, in italics (tap it to open the reader there), in a box of fixed height so nothing moves while you listen. On a phone, the sentence alone in four lines. With room (a container 48rem wide), the cover is smaller and the box is a column of up to ten lines in larger type (1.2×): the narrator's paragraph between the end of the one before and the start of the one after, all muted but the sentence, which scrolls to two lines from the top (at once with reduced motion). No setting;
- the chapter scrubber;
- speed, −15 s, play/pause, +30 s and the sleep timer (Off → 15 → 30 → 60 min → end of chapter);
- **Read** at the bottom right.

Speed is kept per book, per reader, with the position: a book opens at the speed it was last listened at.

**Resuming after a pause** goes back a little, by fixed steps, so the listener picks up the thread. No setting.
- Paused under 10 s: no rewind. From 10 s: 2 s. From 1 min: 5 s. From 1 h: 15 s.
- Never before the start of the paragraph playing (with its lead-in).
- The pause counts from when playback paused. That time is saved with the position, so a reload or another device rewinds by it too. A book last saved while playing (the page was closed) counts from that save.
- A seek while paused (a scrub, a switch, a tap on a paragraph) already chose where to start, so there's no rewind.

The 4 px progress bar runs along the bottom edge of both the reader and the player.

**Pictures while listening** (ideas.md, "Figures while listening"; storyboarded with *Leonardo da Vinci*)
1. When the narration nears a picture, a card slides up under the title: preview, name, **Show**. Playback never pauses, and the card never covers the controls.
   - **Near a picture** ("you're close to a picture, here it is") starts at the paragraph that mentions it by its caption's label ("see fig. 21", "Figure 3", "Plate IV"; any case, the nearest mention before it in its chapter). Without a mention, it starts at the text just before the picture.
   - It lasts through the second text paragraph after the picture. Captions don't count, and neither do paragraphs the narrator skips, so a picture in an abridged stretch still shows once the narration passes it.
   - Where two windows overlap, the picture the narration is heading for wins. The name is the caption ("Fig. 21. …"), else the alt text unless it says nothing ("Image").
2. After a few seconds (or on **Show**), the picture takes the cover's place. The cover shrinks next to the title.
3. Tapping the picture opens it full screen (zoom, pan, "Picture 1 of 3 in this chapter", swipe down to close). Audio carries on in the mini player.
4. Once the narration leaves the window, the cover returns, and coming back to it starts with the card again. A small **Picture** button stays on the cover's corner until the chapter ends.

**Lock screen and notifications**
- **Web (now):** the Media Session shows the cover, title and author, with the chapter on the artist line (Android shows title and artist only; iOS adds the album, which gets the author). It offers play, pause, −15 s / +30 s, seek, and previous and next chapter (previous within 3 s of a chapter's start goes to the one before; a book with one chapter or none offers no previous or next). It is cleared when the player closes or the book ends.
  - Which of these a device shows is its choice. An iPhone lock screen likely shows one pair of buttons, either the skips or previous/next, not both; still to be checked on a device.
- **iPhone, standard Now Playing (first):** the artwork switches to the picture while it's showing, then back. Tapping it opens Earmark at the full-screen picture. No custom UI.
- **iPhone, Live Activity (later):** our own card with a large picture, **Open in reader** and pause. Limits to check against Apple's docs before building:
  - the card is about 160 pt tall at most;
  - update payloads are small;
  - images must already be on the device.
- **Android:** a media notification with the picture as artwork, plus a custom **Picture** action next to the standard controls.

**Covers come from the files** (principle 6)
- **Source, in order:**
  1. the EPUB's declared cover (EPUB 3 `properties="cover-image"`, EPUB 2 `<meta name="cover">`);
  2. the audiobook's embedded artwork;
  3. a generated cover: the title and author set in Literata on a colour picked from the title.
- The ebook cover wins when both exist, because it's the 2:3 book shape the grid is built around. Square audiobook art is shown centred on its own tint.
- **When:** the library scan extracts the cover once per book. It stores resized copies (grid, book page and player sizes) and the tint colour taken from the same image, and serves them from a cover endpoint.
- The design canvas draws covers as coloured blocks only because the mockups have no real cover images.

## Still open

- **Audio downloads:** whole book on Wi-Fi, or only the next few chapters?
- **Live Activity:** worth building after the standard Now Playing artwork, given its limits? (Design above.)

## Wording

UI copy says "the server" or "processing", never "your NAS" or "self-hosted". A hosted version may come later ([ideas.md](ideas.md)), and the same screens should read correctly in both.
