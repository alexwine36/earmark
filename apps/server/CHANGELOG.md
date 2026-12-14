# Changelog

All notable changes to this project will be documented in this file.

This changelog is managed by [monochange](https://github.com/monochange/monochange).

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
