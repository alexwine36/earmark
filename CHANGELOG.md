# Changelog

All notable changes to this project will be documented in this file.

This changelog is managed by [monochange](https://github.com/monochange/monochange).

## [0.13.0](https://github.com/alexwine36/earmark/releases/tag/v0.13.0) (2026-12-18)

### Features

#### Admins can see what the server is working on in **Settings › Server › Jobs**: each book being processed, with its work (first pass, round, Sync again, a sync update, or improving the sync) and how far along it is; the books waiting, in the order the server will take them, and why improving synced books waits (the server is busy, or `DENSE_PASS` is off); and the last 50 finished runs with how each ended, its error, and how long it took.

The page refreshes itself while it's open, and each book opens its page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #153](https://github.com/alexwine36/earmark/pull/153) · _Closed issues:_ [#149](https://github.com/alexwine36/earmark/issues/149)

### Fixes

- **In an abridged audiobook, the player no longer highlights a sentence the narrator cut from the paragraph where a skip starts: it shows that paragraph from its start with no sentence marked, as it already did for the paragraphs inside the skip.** Synced books update themselves on the next start.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #150](https://github.com/alexwine36/earmark/pull/150) · _Closed issues:_ [#125](https://github.com/alexwine36/earmark/issues/125) · _Related issues:_ [#111](https://github.com/alexwine36/earmark/issues/111)

## [0.12.0](https://github.com/alexwine36/earmark/releases/tag/v0.12.0) (2026-12-18)

### Features

#### A new setting, `DENSE_PASS` (on by default), keeps improving each book's sync after it's ready: the server transcribes the rest of the audio in the background, starting where the sync is least sure, until the whole book is covered.

The book stays ready throughout, and its page says "improving sync" with how much of the audio has been checked. This work only runs when nothing else is waiting, behind new books, Sync again and updates, and on Linux only while the server isn't busy (`DENSE_MAX_LOAD`, half the CPUs by default). A book whose sync it can't improve keeps the sync it has. Set `DENSE_PASS=false` to turn it off. `earmark sync --dense-pass` runs the same pass from the command line.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #147](https://github.com/alexwine36/earmark/pull/147)

### Fixes

- **The book page, the reader and Settings › Server › Library now explain a failure to load the way the library does: in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem"), with Try again and the error behind Details.** They also try again on their own, so a link that opens a book while the server is briefly unreachable opens it once the server answers. In the iPhone app they also say to allow Local Network access.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #146](https://github.com/alexwine36/earmark/pull/146) · _Closed issues:_ [#135](https://github.com/alexwine36/earmark/issues/135)

## [0.11.0](https://github.com/alexwine36/earmark/releases/tag/v0.11.0) (2026-12-18)

### Features

#### Books already synced now come up to date on their own after an upgrade that changes how the sync is built, with no need to press Sync again on each one.

Doing the least work that covers the change, the server rebuilds each book's sync from the transcripts it already stored, which takes seconds and doesn't transcribe the audio again; it transcribes again only when the upgrade changes what is heard. Updates run one book at a time, after any new books, and each book stays ready with its current sync until the update is done. After this upgrade, every book synced before it gets this year's footnote and pause improvements.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #142](https://github.com/alexwine36/earmark/pull/142) · _Closed issues:_ [#141](https://github.com/alexwine36/earmark/issues/141)

## [0.10.2](https://github.com/alexwine36/earmark/releases/tag/v0.10.2) (2026-12-17)

### Fixes

- **When the library can't load, it now says why in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem") and what to do, with a Try again button.** The error itself is behind Details and wraps instead of running off the screen. It also tries again on its own: after a few seconds, then less often up to once a minute, and at once when the app comes back to the front or the network comes back. In the iPhone app, this covers a library that failed on the first launch after an install until the app was reopened. It also says to allow Local Network access for Earmark in the iPhone's Settings, which a server on the home network needs. The error there now also gives the network's own reason, such as "No route to host".
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #134](https://github.com/alexwine36/earmark/pull/134) · _Closed issues:_ [#133](https://github.com/alexwine36/earmark/issues/133)
- **The highlight now stays closer to the narrator between the points where processing matched the audio to the text.** Times between two matched points now allow for the narrator's short pause before each paragraph and a longer one before each heading, instead of spreading the text evenly. On the sample books, nine in ten passages now land within 2.6 s instead of 3.5 s on one book and within 4.3 s instead of 5.1 s on another. Books processed before this update keep their current sync until they're processed again.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #139](https://github.com/alexwine36/earmark/pull/139) · _Related issues:_ [#138](https://github.com/alexwine36/earmark/issues/138)
- **A footnote the narrator reads at its reference now has that time in the sync, so switching from reading to listening on a note starts where it's read.** The synced share shown while processing now counts only the narrated text: front matter such as the title page and contents, and back matter such as notes and acknowledgements that aren't read, no longer lower it (Mythos went from 86% to 99%, Benjamin Franklin from 52% to 100%). Books already processed update when they're synced again. `earmark sync` prints the share too.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #140](https://github.com/alexwine36/earmark/pull/140) · _Closed issues:_ [#138](https://github.com/alexwine36/earmark/issues/138)

## [0.10.1](https://github.com/alexwine36/earmark/releases/tag/v0.10.1) (2026-12-17)

### Fixes

- **A book whose first part opens with a page listing its chapters ("Volume I", "Act One", or a name like "The Shire") now keeps that part in its chapter list.** Only a page listing the whole book counts as its contents and is left out.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #129](https://github.com/alexwine36/earmark/pull/129) · _Closed issues:_ [#82](https://github.com/alexwine36/earmark/issues/82)

## [0.10.0](https://github.com/alexwine36/earmark/releases/tag/v0.10.0) (2026-12-17)

### Features

#### When an audiobook is abridged, the book page says so under Sync: "This audiobook is abridged, so the sync follows it loosely."

Earmark notices this while syncing, when the narrator skips a lot of the text. A book synced before this release gets the line after **Sync again**.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #126](https://github.com/alexwine36/earmark/pull/126) · _Closed issues:_ [#119](https://github.com/alexwine36/earmark/issues/119) · _Related issues:_ [#120](https://github.com/alexwine36/earmark/issues/120)

### Fixes

- **When the narrator reads a footnote aloud where it's referenced, the sync now stays on that paragraph, though the ebook prints the note at the back.** It used to lose its place for a moment, or jump towards the notes. Books with EPUB 3 footnotes (Mythos, for one) follow the narration more closely after **Sync again**; other books are unchanged.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #127](https://github.com/alexwine36/earmark/pull/127)

## [0.9.0](https://github.com/alexwine36/earmark/releases/tag/v0.9.0) (2026-12-17)

### Features

#### The iPhone app has Settings › Account and, for admins, Settings › Server.

Account shows the server the app is connected to, Sign out (which also signs the phone out on the server and goes back to the connect screen), and your devices, with the phone you're holding marked "This device". Admins get Users and Library: the review queue and Sync again. Connecting another phone, API keys, connecting a sign-in provider and the activity log open on the web, since the app's sign-in can't do them.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #115](https://github.com/alexwine36/earmark/pull/115) · _Closed issues:_ [#106](https://github.com/alexwine36/earmark/issues/106) · _Related issues:_ [#100](https://github.com/alexwine36/earmark/issues/100)

#### The library shows a book's series and number ("Dune #2") under its title, and a new Series sort puts each series in order ("2" before "2.5" before "10"); Author now orders each author's books by series too.

After you finish a book, Continue offers the next one in its series when the library has it, as "Up next", with the format you used last highlighted. The book page lists the series' books in order, with a quiet "#3 not in library" for a number the library lacks.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #118](https://github.com/alexwine36/earmark/pull/118) · _Closed issues:_ [#69](https://github.com/alexwine36/earmark/issues/69), [#72](https://github.com/alexwine36/earmark/issues/72) · _Related issues:_ [#4](https://github.com/alexwine36/earmark/issues/4)

#### On a wide screen (1024 px and up), the library and every settings page sit beside a sidebar with the library's filters and the settings pages, so a big window no longer shows a narrow column in the middle; phones and narrow windows are unchanged, and the book page, reader and player keep their own layout.

The filter that's on is now in the address (`/?filter=reading`), so it can be bookmarked or opened in a new tab. Settings › Server › Library now says what it's for, says so when nothing needs review, and shows each of your decisions by its book (cover and title), with the file paths folded under Files. The library's "Fix matches" link shows only when a book needs review.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #123](https://github.com/alexwine36/earmark/pull/123) · _Related issues:_ [#113](https://github.com/alexwine36/earmark/issues/113), [#114](https://github.com/alexwine36/earmark/issues/114)

#### The player uses the room on big screens: on a tablet or computer, the cover is smaller and the read-along text is a column of about ten lines in larger type, the sentence being read in full colour between the muted paragraphs around it, scrolling as the narrator goes.

The column's height never changes while you listen. Phones look as before.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #117](https://github.com/alexwine36/earmark/pull/117) · _Closed issues:_ [#112](https://github.com/alexwine36/earmark/issues/112)

#### While you listen, the player shows the book's pictures as the narrator nears them: from the paragraph that mentions one ("see fig. 21"), or the one just before it, through the second paragraph after it.

A card slides up under the title with a preview, the picture's caption ("Fig. 21. …") and **Show**; after a few seconds the picture takes the cover's place. Tap it for full screen: zoom, pan, the chapter's other pictures, and swipe down or Esc to close, with the audio carrying on in the mini player. After that, the cover returns with a **Picture** button until the chapter ends. The lock screen shows the picture as artwork while the narrator is at it. Playback never pauses for a picture.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #124](https://github.com/alexwine36/earmark/pull/124) · _Closed issues:_ [#121](https://github.com/alexwine36/earmark/issues/121)

### Fixes

- **Listening to an abridged audiobook paired with the full ebook no longer shows text the narrator isn't reading.** Where the text between two matches runs faster than anyone reads aloud, processing samples there until it finds where the narrator picks up again, and the paragraphs it still can't place exactly are marked as skipped: the player shows such a paragraph without marking a sentence as the one being read. Re-sync an abridged book to get the closer map.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #122](https://github.com/alexwine36/earmark/pull/122) · _Related issues:_ [#119](https://github.com/alexwine36/earmark/issues/119)

## [0.8.0](https://github.com/alexwine36/earmark/releases/tag/v0.8.0) (2026-12-17)

### Features

#### Connect the iPhone app by scanning a QR code: Settings › Devices › Connect a phone shows a code that works once, for three minutes, and stays hidden until you tap Show code.

The app (or the iPhone's camera) scans it, asks "Connect to <server> as <you>?", and is signed in with no typing. The app can also sign in with the browser. Making and using a code are in the activity log, and a user can make only a few codes at a time.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #104](https://github.com/alexwine36/earmark/pull/104) · _Closed issues:_ [#99](https://github.com/alexwine36/earmark/issues/99)

## [0.7.0](https://github.com/alexwine36/earmark/releases/tag/v0.7.0) (2026-12-16)

### Features

#### Mobile sign-in: the app signs in through the browser, which first asks whether to sign in the app on the device it names, then takes your password or the sign-in provider, and gets its own access and refresh tokens.

The browser itself stays signed out. Settings › Account lists the devices the app is signed in on, with when and where from each last signed in or refreshed, and Revoke signs one out at once. An admin can sign out all of a user's devices from Users. The allowed app addresses and the token lifetimes are set with `MOBILE_REDIRECT_URIS`, `MOBILE_ACCESS_MINUTES` and `MOBILE_REFRESH_DAYS`.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #98](https://github.com/alexwine36/earmark/pull/98) · _Closed issues:_ [#92](https://github.com/alexwine36/earmark/issues/92) · _Related issues:_ [#93](https://github.com/alexwine36/earmark/issues/93)

### Fixes

- **On an iPhone, Earmark now uses the whole screen, behind the notch and the home indicator, with its buttons kept clear of them; the reader and the player fill the screen.** Nothing changes on a computer.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #96](https://github.com/alexwine36/earmark/pull/96) · _Related issues:_ [#92](https://github.com/alexwine36/earmark/issues/92), [#93](https://github.com/alexwine36/earmark/issues/93)

### Other

- **The iOS app's spike (not released yet): the web app and the coming iOS app now share one HTTP client, and the screens gain the app's first-run screen (the server's address and an API key).** Nothing changes in the web app.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #96](https://github.com/alexwine36/earmark/pull/96) · _Related issues:_ [#92](https://github.com/alexwine36/earmark/issues/92), [#93](https://github.com/alexwine36/earmark/issues/93)
- **The demo library's narrator is a LibriVox reader, for the website's screenshots.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #97](https://github.com/alexwine36/earmark/pull/97) · _Closed issues:_ [#91](https://github.com/alexwine36/earmark/issues/91)

## [0.6.0](https://github.com/alexwine36/earmark/releases/tag/v0.6.0) (2026-12-16)

### Features

#### Admins can fix how the library is matched in Settings › Server › Library: every book with its files and why its ebook and audiobook are one, with a search and a Needs review chip.

Split any book, even one the scan was sure of. Join any two books, including two copies of the same ebook or audiobook, and choose which copy is used. Your pairs, splits, joins and choices are listed with Undo, after which the scan decides again. Positions, bookmarks and when a book was added move with a join or an undo, as they do with a pairing. In the library, the Needs review chip links to the page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #83](https://github.com/alexwine36/earmark/pull/83) · _Closed issues:_ [#80](https://github.com/alexwine36/earmark/issues/80)

#### Finished books: a book you read or listen to the end of is finished, leaves Continue and Reading, and sits under a new Finished chip; books already at 100% count as finished.

The book page can mark a book finished or not finished, or (after asking) not started, which forgets your place but keeps your bookmarks and speed. A finished book opens at its start without losing its place, and turning a page or listening on makes it one you're reading again. It's each reader's own.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #84](https://github.com/alexwine36/earmark/pull/84) · _Closed issues:_ [#71](https://github.com/alexwine36/earmark/issues/71) · _Related issues:_ [#72](https://github.com/alexwine36/earmark/issues/72)

#### Chapters take their names and nesting from the book's own table of contents when it has one: a part with its chapters inside it, the notes' sections inside Notes, and a chapter that starts partway through a file.

Which chapters count toward the sync is decided as before, so the sync line doesn't change. The reader's header names the chapter at the reading line.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #86](https://github.com/alexwine36/earmark/pull/86) · _Closed issues:_ [#33](https://github.com/alexwine36/earmark/issues/33) · _Related issues:_ [#82](https://github.com/alexwine36/earmark/issues/82)

#### Series, number and narrator from the files: the scan reads each book's series and number (EPUB series metadata, audio tags, or names like "(Dune Chronicles #2)") and its narrator.

The book page says "Narrated by …", and library search finds books by narrator and series. Matching uses them: different numbers in one series are never one book, the same series and number by the same author confirm a close title match, and two narrators' audiobooks are different editions that go to review instead of being picked between (a copy you chose before stays chosen). Sequel numbers are read better too: "What If 2 - …" is a sequel, a year on one title only or a track number isn't, and "Part One"/"Part Two" and "Book 1"/"Book I" are read as numbers.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #89](https://github.com/alexwine36/earmark/pull/89) · _Closed issues:_ [#68](https://github.com/alexwine36/earmark/issues/68), [#74](https://github.com/alexwine36/earmark/issues/74) · _Related issues:_ [#82](https://github.com/alexwine36/earmark/issues/82)

### Fixes

- **Sync again keeps the book's current sync, its sync %, audiobook chapters and where you are, until the new run is ready, so read-along keeps working meanwhile.** If the new run fails, the old sync stays and the book shows why.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #85](https://github.com/alexwine36/earmark/pull/85) · _Closed issues:_ [#36](https://github.com/alexwine36/earmark/issues/36) · _Related issues:_ [#71](https://github.com/alexwine36/earmark/issues/71)

## [0.5.0](https://github.com/alexwine36/earmark/releases/tag/v0.5.0) (2026-12-16)

### Features

#### Bookmarks work in reading and listening.

The bookmark button in the reader's controls and the player marks the place you're at, and a second tap removes it. In the player, a bookmark keeps the playhead too. The book page lists your bookmarks in book order, with the chapter, the paragraph and an optional note. Tapping one opens the book there: Read at the paragraph, Listen at the moment it was set. Pairing an ebook with an audiobook keeps the bookmarks from both.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #66](https://github.com/alexwine36/earmark/pull/66) · _Closed issues:_ [#55](https://github.com/alexwine36/earmark/issues/55) · _Related issues:_ [#54](https://github.com/alexwine36/earmark/issues/54)

#### Settings is now a short list: Appearance, Account (sign out, the sign-in provider and your API keys) and, for admins, Server (Users and Activity).

Each opens its own page at its own address, so it can be linked and Back works; old links to a section of Settings open its page. Connecting a sign-in provider comes back to Settings › Account.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #67](https://github.com/alexwine36/earmark/pull/67) · _Closed issues:_ [#65](https://github.com/alexwine36/earmark/issues/65)

#### The library has a search box: type any words from a book's title or author to narrow the list, together with the filter and the sort.

A new **Added** sort puts the books the server found last first. Books already in the library count as added at the upgrade.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #76](https://github.com/alexwine36/earmark/pull/76) · _Closed issues:_ [#70](https://github.com/alexwine36/earmark/issues/70), [#73](https://github.com/alexwine36/earmark/issues/73) · _Related issues:_ [#68](https://github.com/alexwine36/earmark/issues/68), [#74](https://github.com/alexwine36/earmark/issues/74)

#### Search in the book: the magnifier in the reader's controls finds a word or a phrase, case and accents aside, and lists each match with the words around it and its chapter; with no exact match, close spellings show instead.

Tapping one opens the reader there and highlights the paragraph.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #81](https://github.com/alexwine36/earmark/pull/81) · _Closed issues:_ [#54](https://github.com/alexwine36/earmark/issues/54)

#### The book page shows sync as a share of the book: "About 45% synced (5 h 10 min of 11 h 30 min)", or the percentage alone without audio, instead of "Synced through chapter N of M", which read 0 whenever the first chapter wasn't synced.

The sync bar now draws each narrated chapter as long as its text, so a one-page note no longer weighs as much as a long chapter, and it agrees with the line. Notes and sources are left out of both. Times of an hour or more read in hours: "about 1 h 15 min left in the chapter".

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #79](https://github.com/alexwine36/earmark/pull/79) · _Closed issues:_ [#78](https://github.com/alexwine36/earmark/issues/78)

### Fixes

- **A sequel is no longer taken for its first book: titles whose numbers differ ("What If?".** and "What If? 2") are different books, while the same number written either way ("Rocky II", "Rocky 2") still matches. An ebook author listed as "Randall Munroe;" now reads "Randall Munroe". A contents page under another heading (What If?'s "Questions") is front matter now, so the book page no longer reads "Synced through chapter 0".
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #77](https://github.com/alexwine36/earmark/pull/77) · _Closed issues:_ [#64](https://github.com/alexwine36/earmark/issues/64) · _Related issues:_ [#28](https://github.com/alexwine36/earmark/issues/28), [#44](https://github.com/alexwine36/earmark/issues/44)

## [0.4.0](https://github.com/alexwine36/earmark/releases/tag/v0.4.0) (2026-12-16)

### Features

#### Upgrading behind a reverse proxy?

Set `TRUSTED_PROXIES` to the proxy's network subnet (e.g. Traefik's Docker network), or every client shares the proxy's address and its sign-in limits; the server logs a warning when it's missing. Admins manage users in Settings: add them (with or without a password), make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them; the last admin can't be demoted, turned off or deleted. Settings › Activity shows admins every sign-in (and why one failed), sign-out and admin action, with the client's address, kept 90 days. Every user makes API keys for scripts (`Authorization: Bearer ek_…`), shown once, with an optional expiry, and revokes them there; with a sign-in provider, each user connects it to their account from Settings. Sign-in failures and provider sign-ins are now limited per address. Resetting a password now also revokes that user's API keys. docs/authentik.md sets Earmark up with Authentik and Traefik

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #43](https://github.com/alexwine36/earmark/pull/43) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

#### The player now works from the lock screen, a headset and media keys, which show the cover, title, author and chapter: play, pause, skip back and forward, previous and next chapter, and seek.

After a pause it resumes a little earlier, more the longer the pause, never before the paragraph's start. Each book opens at the speed you last listened to it at.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #63](https://github.com/alexwine36/earmark/pull/63) · _Closed issues:_ [#53](https://github.com/alexwine36/earmark/issues/53), [#56](https://github.com/alexwine36/earmark/issues/56)

#### The book page shows what the book is about, from its own metadata (the EPUB's description, else the audiobook's description or comment tag), with the chapters folded below it.

In the reader, the book's own contents page works: tapping an entry opens that chapter, even at the entry's left edge, where a tap used to turn back a page

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #52](https://github.com/alexwine36/earmark/pull/52) · _Closed issues:_ [#45](https://github.com/alexwine36/earmark/issues/45)

### Fixes

- **An ebook and its audiobook are now paired when the audiobook's author tag lists several authors with commas or "and" (Superforecasting: "Philip E. Tetlock" and "Philip Tetlock, Dan Gardner"), and when the audiobook's ISBN or ASIN tag matches the ebook's ISBN.** The book page says why its ebook and audiobook were paired: by ISBN or ASIN, by title and author, or by hand
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #48](https://github.com/alexwine36/earmark/pull/48) · _Closed issues:_ [#44](https://github.com/alexwine36/earmark/issues/44) · _Related issues:_ [#45](https://github.com/alexwine36/earmark/issues/45)

## [0.3.0](https://github.com/alexwine36/earmark/releases/tag/v0.3.0) (2026-12-15)

### Breaking changes

#### Earmark has accounts and sign-in.

The server now needs a first admin before it shows anything: after upgrading, set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE` (or `ADMIN_PASSWORD`), or open `/setup` with the code from the server's log (README, "Signing in"). Every saved position becomes the first admin's. Each reader has their own positions and library progress, and their theme, tint, library size and reader settings follow them to any device. Rescanning, Sync again and the review actions are for admins. Settings shows who is signed in, with Sign out. `earmark-server reset-password <username> [--admin]` recovers an account while the server runs. `AUTH_DISABLED=true` turns sign-in off for a trusted network, with a warning in the log. `/api/health` names the library's folders only to a signed-in caller

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #41](https://github.com/alexwine36/earmark/pull/41) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

### Features

#### Sign in through an OpenID Connect provider, such as Authentik, beside passwords: set `PUBLIC_URL`, `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET_FILE` (README, "Signing in").

The sign-in page shows the provider's button (`OIDC_BUTTON_TEXT`), or goes straight there with `OIDC_AUTO_LAUNCH=true` (`/sign-in?local` keeps the password form). A first sign-in links to the account with the same verified email (`OIDC_LINK_BY`), or creates one with `OIDC_AUTO_REGISTER=true`. With `OIDC_GROUPS_CLAIM` and `OIDC_ADMIN_GROUP`, admin rights follow the provider's group, and the last admin is never demoted. Signing out ends the provider's session too. A failed sign-in says why on the sign-in page and in the log, and if the provider is down, passwords still work

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #42](https://github.com/alexwine36/earmark/pull/42) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

### Fixes

- **The server stops within seconds on `docker stop` (SIGTERM) or Ctrl-C instead of being killed after the timeout: it takes no more work, closes the database, and the chunk it was running is redone at the next start without counting as a failed try.** A second signal stops it at once. A book stops refining after three rounds in a row find nothing new (a round whose chunks all failed doesn't count), instead of sampling the same gap over and over; a worker with nothing to run starts the next queued book instead of waiting, and a book in progress finishes before a requeued one starts. The log says how long planning a book and loading its engine took
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #37](https://github.com/alexwine36/earmark/pull/37) · _Related issues:_ [#27](https://github.com/alexwine36/earmark/issues/27)

## [0.2.1](https://github.com/alexwine36/earmark/releases/tag/v0.2.1) (2026-12-14)

### Fixes

- **Hardlinked copies of one audiobook (another downloader's) are one file, not "2 copies" to choose between; authors sort and show by the EPUB's own sort key, so "Le Guin", "van Beethoven" and organisations sort right.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #31](https://github.com/alexwine36/earmark/pull/31) · _Closed issues:_ [#24](https://github.com/alexwine36/earmark/issues/24), [#29](https://github.com/alexwine36/earmark/issues/29)
- **The book page counts sync against the narrated chapters, so front matter and notes no longer make it say "Synced through chapter 0", with a note saying so; a book with nothing synced says "Not synced yet".** Endnote sections sit under Notes in the chapter list, and the player's sentence no longer moves anything when it changes length
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #32](https://github.com/alexwine36/earmark/pull/32) · _Closed issues:_ [#28](https://github.com/alexwine36/earmark/issues/28) · _Related issues:_ [#33](https://github.com/alexwine36/earmark/issues/33)
- **Models download into HF_HOME (the image also sets HOME=/data), so the server runs under any user.** If the model cache isn't writable, the server warns at startup, naming the folder. A model that can't load stops the book once, as Needs attention with the reason, instead of retrying every chunk, and errors name the file or folder. The book page shows why processing stopped, with Sync again, which a Ready book where part of processing failed has too. Workers that start together wait for one model download instead of failing, and a passing network or share blip is tried again before a book stops
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #35](https://github.com/alexwine36/earmark/pull/35) · _Closed issues:_ [#26](https://github.com/alexwine36/earmark/issues/26) · _Related issues:_ [#27](https://github.com/alexwine36/earmark/issues/27)

## [0.2.0](https://github.com/alexwine36/earmark/releases/tag/v0.2.0) (2026-12-14)

### Features

#### Books without a cover get a generated one, coloured from the title, and square audiobook art is no longer cropped

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #11](https://github.com/alexwine36/earmark/pull/11)

#### The reader shows only the text, the book title and the page number; tap the middle of the page for the controls (contents, a page scrubber and Listen from here) and the edges to turn the page

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #12](https://github.com/alexwine36/earmark/pull/12)

#### The player takes the cover's colour and shows the cover, the sentence being read and a sleep timer

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #13](https://github.com/alexwine36/earmark/pull/13)

#### The library is a grid of covers with Continue in the cover's colour, and each book has its own page with Read and Listen, the sync map, chapters and a "needs review" panel

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #14](https://github.com/alexwine36/earmark/pull/14)

#### Reading along with the narrator shows a mini player in the cover's colour, a way back to the narrator's page, and Play from here on a tapped paragraph

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #13](https://github.com/alexwine36/earmark/pull/13)

#### Tapping a chapter on the book page opens the book there, and an audiobook alone opens in the player with its own chapters.

Chapters are named one way everywhere, without the front matter. The library's Continue line says where you are in words, Author sorts by surname, and a missing format is a quiet line instead of a faded button

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #23](https://github.com/alexwine36/earmark/pull/23) · _Closed issues:_ [#17](https://github.com/alexwine36/earmark/issues/17) · _Related issues:_ [#24](https://github.com/alexwine36/earmark/issues/24)

#### The reader's page follows the app theme (Day in light, Dusk in dark) until you pick one in Aa; tapping a disabled "Listen from here" says why; the player shows the whole sentence being read; the narrator's highlight stays after switching to Read; no more focus ring or grey band after a tap in the reader; no dead Search button; the web app has a favicon

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #22](https://github.com/alexwine36/earmark/pull/22) · _Related issues:_ [#4](https://github.com/alexwine36/earmark/issues/4)

### Fixes

- **Play from here starts playing even while paused and says when it starts at the last synced point; the mini player's time left and the sleep timer stay with the narrator's chapter; the player has Aa for text size and Keep playing while I read.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #13](https://github.com/alexwine36/earmark/pull/13)
- **A folder the scan can't read no longer stops every scan, and its books are kept as they were; an audiobook ripped into CD1/CD2 folders is one book; a broken file's cover is no longer redone on every scan.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #20](https://github.com/alexwine36/earmark/pull/20) · _Related issues:_ [#4](https://github.com/alexwine36/earmark/issues/4), [#5](https://github.com/alexwine36/earmark/issues/5), [#9](https://github.com/alexwine36/earmark/issues/9)

## [0.1.0](https://github.com/alexwine36/earmark/releases/tag/v0.1.0) (2026-12-13)

### Features

#### Settings shows Earmark's version, from /api/health

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #8](https://github.com/alexwine36/earmark/pull/8)
