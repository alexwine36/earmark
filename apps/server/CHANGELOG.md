# Changelog

All notable changes to this project will be documented in this file.

This changelog is managed by [monochange](https://github.com/monochange/monochange).

## server [0.13.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.13.0) (2026-12-18)

### Features

#### Admins can see what the server is working on in **Settings › Server › Jobs**: each book being processed, with its work (first pass, round, Sync again, a sync update, or improving the sync) and how far along it is; the books waiting, in the order the server will take them, and why improving synced books waits (the server is busy, or `DENSE_PASS` is off); and the last 50 finished runs with how each ended, its error, and how long it took.

The page refreshes itself while it's open, and each book opens its page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #153](https://github.com/alexwine36/earmark/pull/153) · _Closed issues:_ [#149](https://github.com/alexwine36/earmark/issues/149)

## server [0.12.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.12.0) (2026-12-18)

### Features

#### A new setting, `DENSE_PASS` (on by default), keeps improving each book's sync after it's ready: the server transcribes the rest of the audio in the background, starting where the sync is least sure, until the whole book is covered.

The book stays ready throughout, and its page says "improving sync" with how much of the audio has been checked. This work only runs when nothing else is waiting, behind new books, Sync again and updates, and on Linux only while the server isn't busy (`DENSE_MAX_LOAD`, half the CPUs by default). A book whose sync it can't improve keeps the sync it has. Set `DENSE_PASS=false` to turn it off. `earmark sync --dense-pass` runs the same pass from the command line.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #147](https://github.com/alexwine36/earmark/pull/147)

## server [0.11.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.11.0) (2026-12-18)

### Features

#### Books already synced now come up to date on their own after an upgrade that changes how the sync is built, with no need to press Sync again on each one.

Doing the least work that covers the change, the server rebuilds each book's sync from the transcripts it already stored, which takes seconds and doesn't transcribe the audio again; it transcribes again only when the upgrade changes what is heard. Updates run one book at a time, after any new books, and each book stays ready with its current sync until the update is done. After this upgrade, every book synced before it gets this year's footnote and pause improvements.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #142](https://github.com/alexwine36/earmark/pull/142) · _Closed issues:_ [#141](https://github.com/alexwine36/earmark/issues/141)

## server [0.10.2](https://github.com/alexwine36/earmark/releases/tag/server/v0.10.2) (2026-12-17)

### Changed

- **No package-specific changes were recorded; `server` was updated to 0.10.2.**

## server [0.10.1](https://github.com/alexwine36/earmark/releases/tag/server/v0.10.1) (2026-12-17)

### Changed

- **No package-specific changes were recorded; `server` was updated to 0.10.1.**

## server [0.10.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.10.0) (2026-12-17)

### Features

#### The iPhone app has Settings › Account and, for admins, Settings › Server.

Account shows the server the app is connected to, Sign out (which also signs the phone out on the server and goes back to the connect screen), and your devices, with the phone you're holding marked "This device". Admins get Users and Library: the review queue and Sync again. Connecting another phone, API keys, connecting a sign-in provider and the activity log open on the web, since the app's sign-in can't do them.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #115](https://github.com/alexwine36/earmark/pull/115) · _Closed issues:_ [#106](https://github.com/alexwine36/earmark/issues/106) · _Related issues:_ [#100](https://github.com/alexwine36/earmark/issues/100)

### Other

- **Listening to an abridged audiobook paired with the full ebook no longer shows text the narrator isn't reading.** Where the text between two matches runs faster than anyone reads aloud, processing samples there until it finds where the narrator picks up again, and the paragraphs it still can't place exactly are marked as skipped: the player shows such a paragraph without marking a sentence as the one being read. Re-sync an abridged book to get the closer map.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #122](https://github.com/alexwine36/earmark/pull/122) · _Related issues:_ [#119](https://github.com/alexwine36/earmark/issues/119)

## server [0.9.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.9.0) (2026-12-17)

### Features

#### Connect the iPhone app by scanning a QR code: Settings › Devices › Connect a phone shows a code that works once, for three minutes, and stays hidden until you tap Show code.

The app (or the iPhone's camera) scans it, asks "Connect to <server> as <you>?", and is signed in with no typing. The app can also sign in with the browser. Making and using a code are in the activity log, and a user can make only a few codes at a time.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #104](https://github.com/alexwine36/earmark/pull/104) · _Closed issues:_ [#99](https://github.com/alexwine36/earmark/issues/99)

## server [0.8.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.8.0) (2026-12-16)

### Features

#### Mobile sign-in: the app signs in through the browser, which first asks whether to sign in the app on the device it names, then takes your password or the sign-in provider, and gets its own access and refresh tokens.

The browser itself stays signed out. Settings › Account lists the devices the app is signed in on, with when and where from each last signed in or refreshed, and Revoke signs one out at once. An admin can sign out all of a user's devices from Users. The allowed app addresses and the token lifetimes are set with `MOBILE_REDIRECT_URIS`, `MOBILE_ACCESS_MINUTES` and `MOBILE_REFRESH_DAYS`.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #98](https://github.com/alexwine36/earmark/pull/98) · _Closed issues:_ [#92](https://github.com/alexwine36/earmark/issues/92) · _Related issues:_ [#93](https://github.com/alexwine36/earmark/issues/93)

## server [0.7.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.7.0) (2026-12-16)

### Features

#### Admins can fix how the library is matched in Settings › Server › Library: every book with its files and why its ebook and audiobook are one, with a search and a Needs review chip.

Split any book, even one the scan was sure of. Join any two books, including two copies of the same ebook or audiobook, and choose which copy is used. Your pairs, splits, joins and choices are listed with Undo, after which the scan decides again. Positions, bookmarks and when a book was added move with a join or an undo, as they do with a pairing. In the library, the Needs review chip links to the page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #83](https://github.com/alexwine36/earmark/pull/83) · _Closed issues:_ [#80](https://github.com/alexwine36/earmark/issues/80)

#### Finished books: a book you read or listen to the end of is finished, leaves Continue and Reading, and sits under a new Finished chip; books already at 100% count as finished.

The book page can mark a book finished or not finished, or (after asking) not started, which forgets your place but keeps your bookmarks and speed. A finished book opens at its start without losing its place, and turning a page or listening on makes it one you're reading again. It's each reader's own.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #84](https://github.com/alexwine36/earmark/pull/84) · _Closed issues:_ [#71](https://github.com/alexwine36/earmark/issues/71) · _Related issues:_ [#72](https://github.com/alexwine36/earmark/issues/72)

#### Series, number and narrator from the files: the scan reads each book's series and number (EPUB series metadata, audio tags, or names like "(Dune Chronicles #2)") and its narrator.

The book page says "Narrated by …", and library search finds books by narrator and series. Matching uses them: different numbers in one series are never one book, the same series and number by the same author confirm a close title match, and two narrators' audiobooks are different editions that go to review instead of being picked between (a copy you chose before stays chosen). Sequel numbers are read better too: "What If 2 - …" is a sequel, a year on one title only or a track number isn't, and "Part One"/"Part Two" and "Book 1"/"Book I" are read as numbers.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #89](https://github.com/alexwine36/earmark/pull/89) · _Closed issues:_ [#68](https://github.com/alexwine36/earmark/issues/68), [#74](https://github.com/alexwine36/earmark/issues/74) · _Related issues:_ [#82](https://github.com/alexwine36/earmark/issues/82)

### Fixes

- **Sync again keeps the book's current sync, its sync %, audiobook chapters and where you are, until the new run is ready, so read-along keeps working meanwhile.** If the new run fails, the old sync stays and the book shows why.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #85](https://github.com/alexwine36/earmark/pull/85) · _Closed issues:_ [#36](https://github.com/alexwine36/earmark/issues/36) · _Related issues:_ [#71](https://github.com/alexwine36/earmark/issues/71)

## server [0.6.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.6.0) (2026-12-16)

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

## server [0.5.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.5.0) (2026-12-16)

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

## server [0.4.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.4.0) (2026-12-15)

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

## server [0.3.1](https://github.com/alexwine36/earmark/releases/tag/server/v0.3.1) (2026-12-14)

### Fixes

- **Hardlinked copies of one audiobook (another downloader's) are one file, not "2 copies" to choose between; authors sort and show by the EPUB's own sort key, so "Le Guin", "van Beethoven" and organisations sort right.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #31](https://github.com/alexwine36/earmark/pull/31) · _Closed issues:_ [#24](https://github.com/alexwine36/earmark/issues/24), [#29](https://github.com/alexwine36/earmark/issues/29)
- **Models download into HF_HOME (the image also sets HOME=/data), so the server runs under any user.** If the model cache isn't writable, the server warns at startup, naming the folder. A model that can't load stops the book once, as Needs attention with the reason, instead of retrying every chunk, and errors name the file or folder. The book page shows why processing stopped, with Sync again, which a Ready book where part of processing failed has too. Workers that start together wait for one model download instead of failing, and a passing network or share blip is tried again before a book stops
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #35](https://github.com/alexwine36/earmark/pull/35) · _Closed issues:_ [#26](https://github.com/alexwine36/earmark/issues/26) · _Related issues:_ [#27](https://github.com/alexwine36/earmark/issues/27)

## server [0.3.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.3.0) (2026-12-14)

### Features

#### The library is a grid of covers with Continue in the cover's colour, and each book has its own page with Read and Listen, the sync map, chapters and a "needs review" panel

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #14](https://github.com/alexwine36/earmark/pull/14)

#### Tapping a chapter on the book page opens the book there, and an audiobook alone opens in the player with its own chapters.

Chapters are named one way everywhere, without the front matter. The library's Continue line says where you are in words, Author sorts by surname, and a missing format is a quiet line instead of a faded button

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #23](https://github.com/alexwine36/earmark/pull/23) · _Closed issues:_ [#17](https://github.com/alexwine36/earmark/issues/17) · _Related issues:_ [#24](https://github.com/alexwine36/earmark/issues/24)

### Fixes

- **A folder the scan can't read no longer stops every scan, and its books are kept as they were; an audiobook ripped into CD1/CD2 folders is one book; a broken file's cover is no longer redone on every scan.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #20](https://github.com/alexwine36/earmark/pull/20) · _Related issues:_ [#4](https://github.com/alexwine36/earmark/issues/4), [#5](https://github.com/alexwine36/earmark/issues/5), [#9](https://github.com/alexwine36/earmark/issues/9)

## server [0.2.0](https://github.com/alexwine36/earmark/releases/tag/server/v0.2.0) (2026-12-13)

### Features

#### Settings shows Earmark's version, from /api/health

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #8](https://github.com/alexwine36/earmark/pull/8)
