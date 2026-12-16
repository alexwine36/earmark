---
earmark:
  type: feat
server:
  type: feat
text:
  type: feat
library:
  type: feat
types:
  type: feat
"@repo/bindings":
  type: feat
"@repo/screens":
  type: feat
---

# Series, number and narrator from the files: the scan reads each book's series and number (EPUB series metadata, audio tags, or names like "(Dune Chronicles #2)") and its narrator. The book page says "Narrated by …", and library search finds books by narrator and series. Matching uses them: different numbers in one series are never one book, the same series and number by the same author confirm a close title match, and two narrators' audiobooks are different editions that go to review instead of being picked between (a copy you chose before stays chosen). Sequel numbers are read better too: "What If 2 - …" is a sequel, a year on one title only or a track number isn't, and "Part One"/"Part Two" and "Book 1"/"Book I" are read as numbers.
