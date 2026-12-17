---

title: Your library
description: Where Earmark finds books, and how it pairs ebooks with audiobooks.
---

Earmark reads your books straight from folders, in any layout. It never changes them: the folder is mounted read-only.

## What counts as a book

`LIBRARY_DIRS` holds one or more folders, separated by `:`, searched all the way down. In Docker, `compose.yaml` mounts your folder at `/media/books` and sets `LIBRARY_DIRS` to it.

- Each **EPUB** is an ebook.
- Each **M4B** is an audiobook.
- A folder's other audio files, such as MP3s, are one audiobook together: a book in parts, like `Leonardo da Vinci (23).mp3`. An audiobook ripped into `CD1`, `CD2` folders is one book too.
- Hidden files and NAS housekeeping folders (`@eaDir`, `#recycle`) are skipped.

### Supported files

Extensions are matched in any case, so `.EPUB` counts too.

- **Ebook:** `.epub`
- **Audiobook, one file:** `.m4b`
- **Audiobook in parts:** a folder's `.mp3`, `.m4a`, `.aac`, `.ogg`, `.opus`, `.flac` and `.wav` files

Every other file is ignored, including PDF, MOBI and AZW3 ebooks and DRM-protected audiobooks such as Audible's AAX and AAXC. [Why doesn't my book show up?](../faq/#why-doesnt-my-book-show-up)

The server rescans every `SCAN_INTERVAL_SECS` (300) seconds and rereads only the files whose size or modification time changed. To rescan now, such as from a downloader's script, an admin sends `POST /api/library/scan` with an [API key](../sign-in/#users-api-keys-and-activity).

Books are known by their paths. Moving a book to another folder makes it a new book, without its position.

## How ebooks and audiobooks pair up

One book is one entry, whether you have its ebook, its audiobook or both.

- Titles, authors, series and narrators come from the EPUB's metadata and the audio's tags, or else from the file and folder names.
- An ebook and an audiobook by the same author with nearly the same title become one book. Different numbers in one series are never one book.
- When Earmark isn't sure (close titles, an unclear author), or finds several copies of one format, it still makes one book but marks it **Needs review**, and doesn't process it until an admin decides.

Admins fix matches in **Settings › Server › Library**: every book with its files and why they're one book. Split any book, join any two, or choose which copy to use. Your decisions are listed there with Undo, and they always win over the scan.

## Processing

A book with both an ebook and an audiobook is processed on the server: speech-to-text listens to samples of the audiobook and finds where each part is in the text. Nothing leaves the server. The book page shows how much of the book is synced, such as "About 45% synced", and the reader can switch between reading and listening wherever it is. A book with only one format is readable or playable right away.
