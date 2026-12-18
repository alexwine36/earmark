# Changelog

All notable changes to this project will be documented in this file.

This changelog is managed by [monochange](https://github.com/monochange/monochange).

## web [0.9.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.9.0) (2026-12-18)

### Features

#### Admins can see what the server is working on in **Settings › Server › Jobs**: each book being processed, with its work (first pass, round, Sync again, a sync update, or improving the sync) and how far along it is; the books waiting, in the order the server will take them, and why improving synced books waits (the server is busy, or `DENSE_PASS` is off); and the last 50 finished runs with how each ended, its error, and how long it took.

The page refreshes itself while it's open, and each book opens its page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #153](https://github.com/alexwine36/earmark/pull/153) · _Closed issues:_ [#149](https://github.com/alexwine36/earmark/issues/149)

## web [0.8.4](https://github.com/alexwine36/earmark/releases/tag/web/v0.8.4) (2026-12-18)

### Fixes

- **The book page, the reader and Settings › Server › Library now explain a failure to load the way the library does: in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem"), with Try again and the error behind Details.** They also try again on their own, so a link that opens a book while the server is briefly unreachable opens it once the server answers. In the iPhone app they also say to allow Local Network access.
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #146](https://github.com/alexwine36/earmark/pull/146) · _Closed issues:_ [#135](https://github.com/alexwine36/earmark/issues/135)

## web [0.8.3](https://github.com/alexwine36/earmark/releases/tag/web/v0.8.3) (2026-12-17)

### Fixes

- **When the library can't load, it now says why in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem") and what to do, with a Try again button.** The error itself is behind Details and wraps instead of running off the screen. It also tries again on its own: after a few seconds, then less often up to once a minute, and at once when the app comes back to the front or the network comes back. In the iPhone app, this covers a library that failed on the first launch after an install until the app was reopened. It also says to allow Local Network access for Earmark in the iPhone's Settings, which a server on the home network needs. The error there now also gives the network's own reason, such as "No route to host".
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #134](https://github.com/alexwine36/earmark/pull/134) · _Closed issues:_ [#133](https://github.com/alexwine36/earmark/issues/133)

## web [0.8.2](https://github.com/alexwine36/earmark/releases/tag/web/v0.8.2) (2026-12-17)

### Changed

- **No package-specific changes were recorded; `web` was updated to 0.8.2.**

## web [0.8.1](https://github.com/alexwine36/earmark/releases/tag/web/v0.8.1) (2026-12-17)

### Changed

- **No package-specific changes were recorded; `web` was updated to 0.8.1.**

## web [0.8.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.8.0) (2026-12-17)

### Features

#### On a wide screen (1024 px and up), the library and every settings page sit beside a sidebar with the library's filters and the settings pages, so a big window no longer shows a narrow column in the middle; phones and narrow windows are unchanged, and the book page, reader and player keep their own layout.

The filter that's on is now in the address (`/?filter=reading`), so it can be bookmarked or opened in a new tab. Settings › Server › Library now says what it's for, says so when nothing needs review, and shows each of your decisions by its book (cover and title), with the file paths folded under Files. The library's "Fix matches" link shows only when a book needs review.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #123](https://github.com/alexwine36/earmark/pull/123) · _Related issues:_ [#113](https://github.com/alexwine36/earmark/issues/113), [#114](https://github.com/alexwine36/earmark/issues/114)

## web [0.7.1](https://github.com/alexwine36/earmark/releases/tag/web/v0.7.1) (2026-12-17)

### Changed

- **No package-specific changes were recorded; `web` was updated to 0.7.1.**

## web [0.7.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.7.0) (2026-12-16)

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

## web [0.6.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.6.0) (2026-12-16)

### Features

#### Admins can fix how the library is matched in Settings › Server › Library: every book with its files and why its ebook and audiobook are one, with a search and a Needs review chip.

Split any book, even one the scan was sure of. Join any two books, including two copies of the same ebook or audiobook, and choose which copy is used. Your pairs, splits, joins and choices are listed with Undo, after which the scan decides again. Positions, bookmarks and when a book was added move with a join or an undo, as they do with a pairing. In the library, the Needs review chip links to the page.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #83](https://github.com/alexwine36/earmark/pull/83) · _Closed issues:_ [#80](https://github.com/alexwine36/earmark/issues/80)

#### Finished books: a book you read or listen to the end of is finished, leaves Continue and Reading, and sits under a new Finished chip; books already at 100% count as finished.

The book page can mark a book finished or not finished, or (after asking) not started, which forgets your place but keeps your bookmarks and speed. A finished book opens at its start without losing its place, and turning a page or listening on makes it one you're reading again. It's each reader's own.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #84](https://github.com/alexwine36/earmark/pull/84) · _Closed issues:_ [#71](https://github.com/alexwine36/earmark/issues/71) · _Related issues:_ [#72](https://github.com/alexwine36/earmark/issues/72)

## web [0.5.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.5.0) (2026-12-16)

### Features

#### Bookmarks work in reading and listening.

The bookmark button in the reader's controls and the player marks the place you're at, and a second tap removes it. In the player, a bookmark keeps the playhead too. The book page lists your bookmarks in book order, with the chapter, the paragraph and an optional note. Tapping one opens the book there: Read at the paragraph, Listen at the moment it was set. Pairing an ebook with an audiobook keeps the bookmarks from both.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #66](https://github.com/alexwine36/earmark/pull/66) · _Closed issues:_ [#55](https://github.com/alexwine36/earmark/issues/55) · _Related issues:_ [#54](https://github.com/alexwine36/earmark/issues/54)

#### Settings is now a short list: Appearance, Account (sign out, the sign-in provider and your API keys) and, for admins, Server (Users and Activity).

Each opens its own page at its own address, so it can be linked and Back works; old links to a section of Settings open its page. Connecting a sign-in provider comes back to Settings › Account.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #67](https://github.com/alexwine36/earmark/pull/67) · _Closed issues:_ [#65](https://github.com/alexwine36/earmark/issues/65)

#### Search in the book: the magnifier in the reader's controls finds a word or a phrase, case and accents aside, and lists each match with the words around it and its chapter; with no exact match, close spellings show instead.

Tapping one opens the reader there and highlights the paragraph.

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #81](https://github.com/alexwine36/earmark/pull/81) · _Closed issues:_ [#54](https://github.com/alexwine36/earmark/issues/54)

## web [0.4.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.4.0) (2026-12-16)

### Features

#### Upgrading behind a reverse proxy?

Set `TRUSTED_PROXIES` to the proxy's network subnet (e.g. Traefik's Docker network), or every client shares the proxy's address and its sign-in limits; the server logs a warning when it's missing. Admins manage users in Settings: add them (with or without a password), make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them; the last admin can't be demoted, turned off or deleted. Settings › Activity shows admins every sign-in (and why one failed), sign-out and admin action, with the client's address, kept 90 days. Every user makes API keys for scripts (`Authorization: Bearer ek_…`), shown once, with an optional expiry, and revokes them there; with a sign-in provider, each user connects it to their account from Settings. Sign-in failures and provider sign-ins are now limited per address. Resetting a password now also revokes that user's API keys. docs/authentik.md sets Earmark up with Authentik and Traefik

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #43](https://github.com/alexwine36/earmark/pull/43) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

#### The book page shows what the book is about, from its own metadata (the EPUB's description, else the audiobook's description or comment tag), with the chapters folded below it.

In the reader, the book's own contents page works: tapping an entry opens that chapter, even at the entry's left edge, where a tap used to turn back a page

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #52](https://github.com/alexwine36/earmark/pull/52) · _Closed issues:_ [#45](https://github.com/alexwine36/earmark/issues/45)

## web [0.3.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.3.0) (2026-12-15)

### Breaking changes

#### Earmark has accounts and sign-in.

The server now needs a first admin before it shows anything: after upgrading, set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE` (or `ADMIN_PASSWORD`), or open `/setup` with the code from the server's log (README, "Signing in"). Every saved position becomes the first admin's. Each reader has their own positions and library progress, and their theme, tint, library size and reader settings follow them to any device. Rescanning, Sync again and the review actions are for admins. Settings shows who is signed in, with Sign out. `earmark-server reset-password <username> [--admin]` recovers an account while the server runs. `AUTH_DISABLED=true` turns sign-in off for a trusted network, with a warning in the log. `/api/health` names the library's folders only to a signed-in caller

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #41](https://github.com/alexwine36/earmark/pull/41) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

### Features

#### Sign in through an OpenID Connect provider, such as Authentik, beside passwords: set `PUBLIC_URL`, `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET_FILE` (README, "Signing in").

The sign-in page shows the provider's button (`OIDC_BUTTON_TEXT`), or goes straight there with `OIDC_AUTO_LAUNCH=true` (`/sign-in?local` keeps the password form). A first sign-in links to the account with the same verified email (`OIDC_LINK_BY`), or creates one with `OIDC_AUTO_REGISTER=true`. With `OIDC_GROUPS_CLAIM` and `OIDC_ADMIN_GROUP`, admin rights follow the provider's group, and the last admin is never demoted. Signing out ends the provider's session too. A failed sign-in says why on the sign-in page and in the log, and if the provider is down, passwords still work

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #42](https://github.com/alexwine36/earmark/pull/42) · _Related issues:_ [#39](https://github.com/alexwine36/earmark/issues/39)

## web [0.2.1](https://github.com/alexwine36/earmark/releases/tag/web/v0.2.1) (2026-12-14)

### Fixes

- **Models download into HF_HOME (the image also sets HOME=/data), so the server runs under any user.** If the model cache isn't writable, the server warns at startup, naming the folder. A model that can't load stops the book once, as Needs attention with the reason, instead of retrying every chunk, and errors name the file or folder. The book page shows why processing stopped, with Sync again, which a Ready book where part of processing failed has too. Workers that start together wait for one model download instead of failing, and a passing network or share blip is tried again before a book stops
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #35](https://github.com/alexwine36/earmark/pull/35) · _Closed issues:_ [#26](https://github.com/alexwine36/earmark/issues/26) · _Related issues:_ [#27](https://github.com/alexwine36/earmark/issues/27)

## web [0.2.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.2.0) (2026-12-14)

### Features

#### The library is a grid of covers with Continue in the cover's colour, and each book has its own page with Read and Listen, the sync map, chapters and a "needs review" panel

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #14](https://github.com/alexwine36/earmark/pull/14)

#### Tapping a chapter on the book page opens the book there, and an audiobook alone opens in the player with its own chapters.

Chapters are named one way everywhere, without the front matter. The library's Continue line says where you are in words, Author sorts by surname, and a missing format is a quiet line instead of a faded button

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #23](https://github.com/alexwine36/earmark/pull/23) · _Closed issues:_ [#17](https://github.com/alexwine36/earmark/issues/17) · _Related issues:_ [#24](https://github.com/alexwine36/earmark/issues/24)

### Fixes

- **Play from here starts playing even while paused and says when it starts at the last synced point; the mini player's time left and the sleep timer stay with the narrator's chapter; the player has Aa for text size and Keep playing while I read.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #13](https://github.com/alexwine36/earmark/pull/13)
- **The reader's page follows the app theme (Day in light, Dusk in dark) until you pick one in Aa; tapping a disabled "Listen from here" says why; the player shows the whole sentence being read; the narrator's highlight stays after switching to Read; no more focus ring or grey band after a tap in the reader; no dead Search button; the web app has a favicon.**
  _Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #22](https://github.com/alexwine36/earmark/pull/22) · _Related issues:_ [#4](https://github.com/alexwine36/earmark/issues/4)

## web [0.1.0](https://github.com/alexwine36/earmark/releases/tag/web/v0.1.0) (2026-12-13)

### Features

#### Settings shows Earmark's version, from /api/health

_Owner:_ [@alexwine36](https://github.com/alexwine36) · _Review:_ [PR #8](https://github.com/alexwine36/earmark/pull/8)
