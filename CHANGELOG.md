# Changelog

All notable changes to this project will be documented in this file.

This changelog is managed by [monochange](https://github.com/monochange/monochange).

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
