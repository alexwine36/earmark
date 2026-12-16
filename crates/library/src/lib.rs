//! The library as found on disk: which files are copies of which book, and the matching of
//! ebooks with their audiobooks. Pure: the server walks the folders, reads the metadata and
//! stores the books.
//!
//! Matching, in order:
//! 1. **Copies.** Copies of one format whose titles match surely and whose authors agree
//!    (or ebooks sharing an identifier) are one book. The copy used is the user's choice,
//!    else an M4B, then the largest, then the newest, then the first path. Several copies
//!    make the book need review until the user confirms or chooses.
//! 2. **Pairs.** The user's pairings first, newest first. Then every ebook with every
//!    audiobook whose authors don't differ: a shared ISBN or ASIN pairs them first (needing
//!    review if the authors are unclear). Else title similarity (normalized Levenshtein over
//!    normalized titles, the best of each side's candidate titles) of at least
//!    [`CONFIDENT`] with agreeing authors pairs them; at least [`CANDIDATE`] pairs them
//!    needing review; below that they stay apart. In a folder holding just that ebook and
//!    that audiobook, both thresholds drop by [`SAME_FOLDER`]. Best pairs are taken first.
//!    Titles whose numbers differ ("What If?" and "What If? 2") never match, as copies or
//!    as a pair.
//!    The user's splits keep two copies apart forever.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use types::{Format, Match, MatchState, PairedBy, Source};

/// Title similarity (0–1) at which an ebook and an audiobook by the same author are paired,
/// and two copies of one format are taken for the same book.
pub const CONFIDENT: f64 = 0.9;
/// Title similarity at which they're paired but the pairing needs review.
pub const CANDIDATE: f64 = 0.75;
/// How much both thresholds drop when the two are alone together in one folder.
pub const SAME_FOLDER: f64 = 0.15;

/// Words before a book's number in its series: "Dune, Book 1".
const SERIES: [&str; 4] = ["book", "volume", "vol", "part"];

/// Audio extensions besides M4B. Files of these in one folder are one book, in parts.
const AUDIO: [&str; 7] = ["mp3", "m4a", "aac", "ogg", "opus", "flac", "wav"];

/// A file under a library root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub size: u64,
    /// Modification time, unix seconds. With `size`, says whether to read the file again.
    pub mtime: i64,
    /// The file's other paths (hardlinks, such as another downloader's copy): not copies,
    /// but keys of its book, so the book keeps its id if `path` goes.
    pub links: Vec<String>,
}

impl AsRef<Path> for File {
    fn as_ref(&self) -> &Path {
        Path::new(&self.path)
    }
}

/// What a copy's own metadata says: the EPUB's OPF, or the audio's tags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: Option<String>,
    pub authors: Vec<String>,
    /// The EPUB's identifiers (ISBN, UUID), or the audio's ISBN and ASIN tags: copies
    /// sharing one are one book.
    pub identifiers: Vec<String>,
    /// The EPUB's sort key for its first author ("Le Guin, Ursula K."), if it has one.
    pub author_sort: Option<String>,
    /// What the book is about, as plain text: the EPUB's `dc:description`, the audio's
    /// `description` or `comment` tag.
    pub description: Option<String>,
}

impl Meta {
    /// From audio tags: the album, else (for a single file, not a book in `parts`, whose
    /// titles are chapters) the title; the album artist, else the artist, through
    /// [`names`]; the ISBN and ASIN; the synopsis, else the description, else the comment,
    /// as written.
    #[must_use]
    pub fn from_tags(tags: &HashMap<String, String>, parts: bool) -> Self {
        let get = |k: &str| tags.get(k).filter(|v| !v.is_empty());
        let tag = |keys: &[&str]| keys.iter().find_map(|k| get(k));
        Self {
            title: tag(if parts {
                &["album"]
            } else {
                &["album", "title"]
            })
            .cloned(),
            authors: tag(&["album_artist", "artist"]).map_or_else(Vec::new, |a| names(a)),
            identifiers: ["isbn", "asin", "audible_asin"]
                .iter()
                .filter_map(|k| get(k).cloned())
                .collect(),
            // `synopsis` is iTunes' long description; `description` may be its first 255 characters.
            description: tag(&["synopsis", "description", "comment"]).cloned(),
            ..Self::default()
        }
    }
}

/// The names in an author tag, which may list several split by `;`, `&`,
/// `/`, `,` or ` and ` (not "Tetlock, Philip E."), trimmed, without a trailing separator
/// ("Randall Munroe;").
#[must_use]
fn names(field: &str) -> Vec<String> {
    field
        .trim_end_matches([';', '&', '/', ',', ' '])
        .split([';', '&', '/'])
        .flat_map(|name| {
            // A comma or "and" between names, not inside "Last, First" or "Simon and
            // Garfunkel": every part is a full name.
            // shortcut: "Le Guin, Ursula K." splits too; harmless while each part
            // still agrees with the full name.
            let parts: Vec<&str> = name.split(',').flat_map(|p| p.split(" and ")).collect();
            if parts.iter().all(|p| p.split_whitespace().count() > 1) {
                parts
            } else {
                vec![name]
            }
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// One copy of a book in one format: an EPUB, an M4B, or a folder's other audio files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The EPUB's or M4B's path, or the folder's: how decisions and reviews name the copy.
    pub key: String,
    pub format: Format,
    /// In play order; never empty. Metadata is read from the first.
    pub files: Vec<File>,
    pub meta: Meta,
}

impl Item {
    fn is_folder(&self) -> bool {
        self.key != self.files[0].path
    }

    /// The folder the copy sits in; a folder audiobook is its own.
    fn dir(&self) -> &str {
        if self.is_folder() {
            &self.key
        } else {
            parent(&self.key)
        }
    }

    /// The file's stem; for a book in parts, the folder's name (part names are chapters or
    /// numbers).
    fn name_title(&self) -> &str {
        if self.files.len() > 1 {
            file_name(&self.key)
        } else {
            self.stem()
        }
    }

    fn stem(&self) -> &str {
        Path::new(&self.files[0].path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
    }

    fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    fn mtime(&self) -> i64 {
        self.files.iter().map(|f| f.mtime).max().unwrap_or_default()
    }

    fn is_m4b(&self) -> bool {
        self.key.to_ascii_lowercase().ends_with(".m4b")
    }
}

fn parent(path: &str) -> &str {
    Path::new(path)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or_default()
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
}

/// The copies among `files` (any order), without metadata: each EPUB and M4B is one, and
/// a folder's other audio files are one together (a book in parts, or a lone MP3), and so
/// are its disc folders' (`CD1`, `CD2`) when it has none of its own.
///
/// shortcut: two single-file MP3 books loose in one folder become one book in parts;
/// give each its own folder, or make them M4Bs.
#[must_use]
pub fn items(files: Vec<File>) -> Vec<Item> {
    let single = |f: File, format| Item {
        key: f.path.clone(),
        format,
        files: vec![f],
        meta: Meta::default(),
    };
    let mut items = Vec::new();
    let mut folders: BTreeMap<String, Vec<File>> = BTreeMap::new();
    for f in files {
        let ext = Path::new(&f.path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("epub") => items.push(single(f, Format::Ebook)),
            Some("m4b") => items.push(single(f, Format::Audiobook)),
            Some(e) if AUDIO.contains(&e) => {
                folders.entry(parent(&f.path).into()).or_default().push(f);
            }
            _ => {}
        }
    }
    // A folder with no audio of its own whose audio folders are all discs (`CD1`, `Disc 2`)
    // is one book, keyed by that folder.
    let mut all_discs: HashMap<&str, bool> = HashMap::new();
    for dir in folders.keys() {
        *all_discs.entry(parent(dir)).or_insert(true) &= is_disc(file_name(dir));
    }
    let discs: Vec<String> = folders
        .keys()
        .filter(|d| all_discs[parent(d)] && !folders.contains_key(parent(d)))
        .cloned()
        .collect();
    for disc in discs {
        let files = folders.remove(&disc).unwrap_or_default();
        folders
            .entry(parent(&disc).into())
            .or_default()
            .extend(files);
    }
    for (dir, mut files) in folders {
        // Full paths, so discs play in order too.
        audio::sort_numeric(&mut files);
        items.push(Item {
            key: dir,
            format: Format::Audiobook,
            files,
            meta: Meta::default(),
        });
    }
    items.sort_by(|a, b| a.key.cmp(&b.key));
    items
}

/// Whether a folder's name is a disc's: `CD1`, `Disc 2`, `disk_03`, `Part-1`.
fn is_disc(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["cd", "disc", "disk", "part"].iter().any(|p| {
        name.strip_prefix(p).is_some_and(|n| {
            let n = n.trim_start_matches([' ', '_', '-', '.']);
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        })
    })
}

/// Something the user decided about the library; the matcher never overrides it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Decision {
    /// This ebook and this audiobook are one book.
    Pair { ebook: String, audiobook: String },
    /// These two copies are different books.
    Split { a: String, b: String },
    /// Of its copies, use `keep`; `over` are the others the user saw.
    Keep { keep: String, over: Vec<String> },
}

impl Decision {
    fn keys(&self) -> Vec<&str> {
        match self {
            Self::Pair { ebook, audiobook } => vec![ebook, audiobook],
            Self::Split { a, b } => vec![a, b],
            Self::Keep { keep, over } => std::iter::once(keep)
                .chain(over)
                .map(String::as_str)
                .collect(),
        }
    }

    /// Whether this decision, newer, makes `older` moot: a pairing or split of the same two
    /// copies, or a choice among some of the same copies.
    #[must_use]
    pub fn replaces(&self, older: &Self) -> bool {
        let (new, old) = (self.keys(), older.keys());
        match (self, older) {
            (Self::Keep { .. }, Self::Keep { .. }) => new.iter().any(|k| old.contains(k)),
            (Self::Keep { .. }, _) | (_, Self::Keep { .. }) => false,
            _ => new.iter().all(|k| old.contains(k)),
        }
    }

    /// Accepts the book as `m` shows it: its pairing and the copies it uses.
    #[must_use]
    pub fn confirm(m: &Match) -> Vec<Self> {
        let mut out = Vec::new();
        if let (Some(e), Some(a)) = (in_use(m, Format::Ebook), in_use(m, Format::Audiobook)) {
            out.push(Self::Pair {
                ebook: e.key.clone(),
                audiobook: a.key.clone(),
            });
        }
        for f in [Format::Ebook, Format::Audiobook] {
            if let Some(keep) = in_use(m, f) {
                let over = others(m, f, &keep.key);
                if !over.is_empty() {
                    out.push(Self::Keep {
                        keep: keep.key.clone(),
                        over,
                    });
                }
            }
        }
        out
    }

    /// Takes copy `key` out of the book: its other format if it's in use, else (an unused
    /// copy) the copy in use of its format. `None` if there's nothing to split it from.
    #[must_use]
    pub fn split(m: &Match, key: &str) -> Option<Self> {
        let s = m.sources.iter().find(|s| s.key == key)?;
        let format = if s.in_use { other(s.format) } else { s.format };
        Some(Self::Split {
            a: in_use(m, format)?.key.clone(),
            b: key.into(),
        })
    }

    /// Uses copy `key` over the book's other copies of its format.
    #[must_use]
    pub fn choose(m: &Match, key: &str) -> Option<Self> {
        let s = m.sources.iter().find(|s| s.key == key)?;
        let over = others(m, s.format, key);
        (!over.is_empty()).then(|| Self::Keep {
            keep: key.into(),
            over,
        })
    }

    /// Pairs two single-format books of different formats.
    #[must_use]
    pub fn pair(a: &Match, b: &Match) -> Option<Self> {
        let (a, b) = (only_source(a)?, only_source(b)?);
        let (e, a) = match (a.format, b.format) {
            (Format::Ebook, Format::Audiobook) => (a, b),
            (Format::Audiobook, Format::Ebook) => (b, a),
            _ => return None,
        };
        Some(Self::Pair {
            ebook: e.key.clone(),
            audiobook: a.key.clone(),
        })
    }
}

/// The source in use of a single-format book.
fn only_source(m: &Match) -> Option<&Source> {
    let mut used = m.sources.iter().filter(|s| s.in_use);
    match (used.next(), used.next()) {
        (Some(s), None) => Some(s),
        _ => None,
    }
}

fn in_use(m: &Match, format: Format) -> Option<&Source> {
    m.sources.iter().find(|s| s.in_use && s.format == format)
}

fn others(m: &Match, format: Format, key: &str) -> Vec<String> {
    m.sources
        .iter()
        .filter(|s| s.format == format && s.key != key)
        .map(|s| s.key.clone())
        .collect()
}

const fn other(f: Format) -> Format {
    match f {
        Format::Ebook => Format::Audiobook,
        Format::Audiobook => Format::Ebook,
    }
}

/// A book as the library stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub title: String,
    pub author: String,
    /// The first author as the copy shown sorts them, if its metadata says (an EPUB's).
    pub author_sort: Option<String>,
    /// The in-use ebook's description, else the audiobook's.
    pub description: Option<String>,
    /// The EPUB in use, if any.
    pub ebook: Vec<File>,
    /// The audiobook in use, in play order, if any.
    pub audiobook: Vec<File>,
    /// Every file of the book, unused copies' included, and their links: matching any keeps
    /// the book's id.
    pub keys: Vec<String>,
    /// (link, path of its file) of every file of the book with links.
    pub links: Vec<(String, String)>,
    pub matched: Match,
}

/// A title, normalized: all of it, the part before a subtitle if it has one, and its
/// numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Forms {
    full: String,
    short: Option<String>,
    /// A sequel's numbers: "What If? 2", "Rocky II".
    numbers: Vec<u32>,
    /// The number after one of [`SERIES`].
    series: Option<u32>,
}

impl Forms {
    fn of(raw: &str, authors: &[Vec<String>]) -> Self {
        let s = strip_brackets(&colons(raw));
        // A sequel's number is the main title's last word ("Rocky II"), or a part between
        // colons that is only a number ("What If: 2: …"); a subtitle's numbers aren't.
        let mut parts = s.split(':');
        let main = words(parts.next().unwrap_or_default());
        let series = main
            .windows(2)
            .find(|p| SERIES.contains(&p[0].as_str()))
            .and_then(|p| number(&p[1], true));
        let last = match main.as_slice() {
            [.., p, _] if SERIES.contains(&p.as_str()) => None,
            [.., n] => number(n, false),
            [] => None,
        };
        let numbers = last
            .into_iter()
            .chain(parts.filter_map(|p| match words(p).as_slice() {
                [n] => number(n, false),
                _ => None,
            }))
            .collect();
        let full = clean(words(&s), authors);
        let short = s
            .split_once(':')
            .map(|(main, _)| clean(words(main), authors))
            .filter(|m| !m.is_empty() && *m != full);
        Self {
            full,
            short,
            numbers,
            series,
        }
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.full).chain(&self.short)
    }

    /// 0–1. Equal main titles alone only make a candidate when both have subtitles, and
    /// so does one title starting with the other (a subtitle run on without a colon).
    /// Titles whose numbers differ are different books (a sequel), but a series number on
    /// one side only ("The Hobbit" and "Hobbit, Book 1") is no difference.
    fn similarity(&self, other: &Self) -> f64 {
        if self.numbers != other.numbers
            || self.series.zip(other.series).is_some_and(|(a, b)| a != b)
        {
            return 0.0;
        }
        let full = sim(&self.full, &other.full);
        let starts = |x: &str, y: &str| {
            x.contains(' ') && y.strip_prefix(x).is_some_and(|rest| rest.starts_with(' '))
        };
        let prefix = if starts(&self.full, &other.full) || starts(&other.full, &self.full) {
            CANDIDATE
        } else {
            0.0
        };
        prefix.max(match (&self.short, &other.short) {
            (Some(x), Some(y)) => full.max(sim(x, y).min(CANDIDATE)),
            _ => self
                .all()
                .flat_map(|x| other.all().map(move |y| sim(x, y)))
                .fold(0.0, f64::max),
        })
    }
}

fn sim(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        0.0
    } else {
        strsim::normalized_levenshtein(a, b)
    }
}

/// A word's number: digits, or a Roman numeral of two letters or more ("I" is a word),
/// any length after "Book" (`marked`).
fn number(w: &str, marked: bool) -> Option<u32> {
    if let Ok(n) = w.parse() {
        return Some(n);
    }
    let v: Vec<i64> = w
        .bytes()
        .map(|b| match b {
            b'i' => Some(1),
            b'v' => Some(5),
            b'x' => Some(10),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if v.len() < 2 && !marked {
        return None;
    }
    // A letter before a larger one subtracts: "iv" is 4. The sum stays positive.
    let n: i64 = v
        .iter()
        .zip(v[1..].iter().chain([&0]))
        .map(|(&a, &b)| if b > a { -a } else { a })
        .sum();
    u32::try_from(n).ok()
}

/// Filesystems can't hold `:`, so names carry `_ ` (Shelfmark) or a look-alike instead.
fn colons(s: &str) -> String {
    s.replace("_ ", ": ")
        .replace(['꞉', '∶', '：'], ":")
        .replace('_', " ")
}

/// Drops `(…)` and `[…]`: (Unabridged), years, series and numbers of parts.
fn strip_brackets(s: &str) -> String {
    let mut depth = 0u32;
    s.chars()
        .filter(|c| match c {
            '(' | '[' => {
                depth += 1;
                false
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect()
}

/// Lowercase words of letters and digits; apostrophes dropped.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’'))
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Drops an author's name in front ("Mark Forsyth - The Etymologicon"), (Un)abridged, a
/// trailing "Book 3" and a leading article.
fn clean(mut w: Vec<String>, authors: &[Vec<String>]) -> String {
    for a in authors {
        let reversed: Vec<String> = a.iter().rev().cloned().collect();
        if !a.is_empty() && w.len() > a.len() && (w.starts_with(a) || w.starts_with(&reversed)) {
            w.drain(..a.len());
            break;
        }
    }
    w.retain(|t| t != "unabridged" && t != "abridged");
    if let [.., marker, n] = w.as_slice()
        && w.len() > 2
        && SERIES.contains(&marker.as_str())
        && n.chars().all(|c| c.is_ascii_digit())
    {
        w.truncate(w.len() - 2);
    }
    if w.len() > 1 && matches!(w[0].as_str(), "the" | "a" | "an") {
        w.remove(0);
    }
    w.join(" ")
}

/// Order and initials don't matter: "Isaacson, Walter" is "Walter Isaacson", and
/// "J.R.R. Tolkien" is "John Ronald Reuel Tolkien". One full word must be shared.
fn same_author(a: &[String], b: &[String]) -> bool {
    // Every word of `x` is in `y`, or is the initial of one there.
    let covers = |x: &[String], y: &[String]| {
        x.iter().all(|t| {
            y.iter()
                .any(|l| l == t || (t.len() == 1 && l.starts_with(t.as_str())))
        })
    };
    a.iter().any(|t| t.len() > 1 && b.contains(t)) && (covers(a, b) || covers(b, a))
}

#[derive(Debug, PartialEq, Eq)]
enum Authors {
    Agree,
    /// One side has no author, or only a folder name that doesn't agree.
    Unclear,
    Differ,
}

/// An item as the matcher compares it.
struct Side<'a> {
    item: &'a Item,
    title: String,
    author: String,
    authors: Vec<Vec<String>>,
    /// The authors are only the folder's name.
    weak: bool,
    titles: Vec<Forms>,
    /// The identifiers, through [`norm_id`].
    ///
    /// shortcut: an ISBN-10 and its ISBN-13 don't match; convert if real tags mix them.
    ids: Vec<String>,
}

impl<'a> Side<'a> {
    fn of(item: &'a Item) -> Self {
        let mut authors = item.meta.authors.clone();
        let mut weak = false;
        if authors.is_empty() {
            // "Walter Isaacson - Leonardo da Vinci (23).mp3"
            match item.stem().split_once(" - ") {
                Some((a, _)) => authors.push(a.trim().into()),
                None => {
                    authors.push(file_name(parent(&item.key)).into());
                    weak = true;
                }
            }
            authors.retain(|a| !a.is_empty());
        }
        let author_words: Vec<Vec<String>> = authors.iter().map(|a| words(a)).collect();
        let raw: Vec<&str> = item
            .meta
            .title
            .iter()
            .map(String::as_str)
            .chain([item.name_title()])
            .collect();
        let mut titles: Vec<Forms> = raw.iter().map(|t| Forms::of(t, &author_words)).collect();
        // Usually the tag and the file name agree: compare them once.
        titles.dedup();
        Self {
            item,
            title: display_title(raw[0], &author_words),
            author: authors.join(", "),
            titles,
            authors: author_words,
            weak,
            ids: item
                .meta
                .identifiers
                .iter()
                .filter_map(|i| norm_id(i))
                .collect(),
        }
    }

    /// Identifiers alone aren't enough: Calibre numbers its books from 1 in every library.
    fn shares_id(&self, other: &Self, authors: &Authors) -> bool {
        *authors != Authors::Differ && self.ids.iter().any(|i| other.ids.contains(i))
    }

    fn authors(&self, other: &Self) -> Authors {
        if self.authors.is_empty() || other.authors.is_empty() {
            Authors::Unclear
        } else if self
            .authors
            .iter()
            .any(|a| other.authors.iter().any(|b| same_author(a, b)))
        {
            Authors::Agree
        } else if self.weak || other.weak {
            Authors::Unclear
        } else {
            Authors::Differ
        }
    }

    fn similarity(&self, other: &Self) -> f64 {
        self.titles
            .iter()
            .flat_map(|x| other.titles.iter().map(|y| x.similarity(y)))
            .fold(0.0, f64::max)
    }

    /// Copies of one book in one format.
    fn same_book(&self, other: &Self) -> bool {
        let authors = self.authors(other);
        self.shares_id(other, &authors)
            || (authors == Authors::Agree && self.similarity(other) >= CONFIDENT)
    }

    /// Whether this ebook and that audiobook are one book: `Ok(why)` if surely,
    /// `Err(reason)` if maybe, with a score to rank candidates (a shared identifier first,
    /// then title similarity).
    fn pairs_with(&self, a: &Self, same_folder: bool) -> Option<(Result<PairedBy, String>, f64)> {
        let authors = self.authors(a);
        if authors == Authors::Differ {
            return None;
        }
        // A shared identifier outranks any title; unclear authors still need review.
        let id = self.shares_id(a, &authors);
        let score = if id {
            f64::INFINITY
        } else {
            self.similarity(a)
        };
        let slack = if same_folder { SAME_FOLDER } else { 0.0 };
        if score < CANDIDATE - slack {
            return None;
        }
        let verdict = if score < CONFIDENT - slack {
            Err(format!("titles differ: “{}” and “{}”", self.title, a.title))
        } else if authors == Authors::Unclear {
            let name = |s: &Self| {
                if s.author.is_empty() {
                    "unknown".to_string()
                } else {
                    format!("“{}”", s.author)
                }
            };
            Err(format!("authors unclear: {} and {}", name(self), name(a)))
        } else if id {
            Ok(PairedBy::Identifier)
        } else {
            Ok(PairedBy::TitleAndAuthor)
        };
        Some((verdict, score))
    }
}

/// An ISBN-10, ISBN-13 or ASIN without scheme, separators or case (`urn:isbn:978-0-…`
/// and `ISBN 978-0-…` are `9780…`); `None` for anything else ("0", "N/A", a UUID).
fn norm_id(i: &str) -> Option<String> {
    let id: String = i
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let id = id.strip_prefix("isbn").unwrap_or(&id);
    matches!(id.len(), 10 | 13).then(|| id.into())
}

/// The title to show: colons back, and an author's name in front dropped.
fn display_title(raw: &str, authors: &[Vec<String>]) -> String {
    let s = colons(raw);
    match s.split_once(" - ") {
        Some((a, rest)) if authors.iter().any(|x| same_author(&words(a), x)) => rest.trim().into(),
        _ => s.trim().into(),
    }
}

/// Points decisions about a copy that's now part of another at that copy, and drops those
/// left naming one copy twice: a disc folder (`T/CD1`), from before discs were joined, at
/// the joined copy (`T`); a file's other path (a hardlink) or its folder, at the copy
/// holding the file. True if any changed, to be stored.
#[must_use]
pub fn fold_decisions(decisions: &mut Vec<Decision>, items: &[Item]) -> bool {
    let folded = |key: &str| -> Option<&str> {
        if items.iter().any(|i| i.key == key) {
            return None;
        }
        let names = |p: &String| p == key || parent(p) == key;
        items
            .iter()
            .find(|i| {
                i.files
                    .iter()
                    .any(|f| parent(&f.path) == key || f.links.iter().any(names))
            })
            .map(|i| i.key.as_str())
    };
    let before = decisions.clone();
    for d in decisions.iter_mut() {
        let keys: Vec<&mut String> = match d {
            Decision::Pair { ebook, audiobook } => vec![ebook, audiobook],
            Decision::Split { a, b } => vec![a, b],
            Decision::Keep { keep, over } => std::iter::once(keep).chain(over).collect(),
        };
        for k in keys {
            if let Some(to) = folded(k) {
                *k = to.into();
            }
        }
        if let Decision::Keep { keep, over } = d {
            let mut seen = HashSet::new();
            over.retain(|o| o != keep && seen.insert(o.clone()));
        }
    }
    decisions.retain(|d| match d {
        Decision::Split { a, b } => a != b,
        Decision::Keep { over, .. } => !over.is_empty(),
        Decision::Pair { .. } => true,
    });
    *decisions != before
}

/// The library's books from the copies on disk and the user's decisions (oldest first).
/// Decisions naming copies that are gone are ignored. `in_use` holds the paths of the
/// files books used before: such a copy stays in use over a new one, so a re-download
/// doesn't throw away the processing done on it. Books with an ebook come first.
#[must_use]
pub fn match_books(items: &[Item], decisions: &[Decision], in_use: &HashSet<String>) -> Vec<Book> {
    let decisions: Vec<&Decision> = decisions
        .iter()
        .enumerate()
        .filter(|(i, d)| !decisions[i + 1..].iter().any(|n| n.replaces(d)))
        .map(|(_, d)| d)
        .collect();
    let sides: Vec<Side> = items.iter().map(Side::of).collect();
    let splits: HashSet<(&str, &str)> = decisions
        .iter()
        .filter_map(|d| match d {
            Decision::Split { a, b } => Some([(a.as_str(), b.as_str()), (b, a)]),
            _ => None,
        })
        .flatten()
        .collect();
    let apart = |x: usize, y: usize| splits.contains(&(&*items[x].key, &*items[y].key));

    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, s) in sides.iter().enumerate() {
        let group = groups.iter_mut().find(|g| {
            items[g[0]].format == s.item.format
                && g.iter().any(|&j| sides[j].same_book(s))
                && g.iter().all(|&j| !apart(i, j))
        });
        match group {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    // The copy in use first; whether the user settled which one to use.
    let settled: Vec<bool> = groups
        .iter_mut()
        .map(|g| {
            let keep = decisions.iter().rev().find_map(|d| match d {
                Decision::Keep { keep, over } if g.iter().any(|&i| items[i].key == *keep) => {
                    Some((keep, over))
                }
                _ => None,
            });
            g.sort_by(|&x, &y| {
                let (x, y) = (&items[x], &items[y]);
                let rank = |i: &Item| {
                    (
                        keep.is_some_and(|(k, _)| *k == i.key),
                        in_use.contains(&i.files[0].path),
                        i.is_m4b(),
                        i.size(),
                        i.mtime(),
                    )
                };
                rank(y).cmp(&rank(x)).then_with(|| x.key.cmp(&y.key))
            });
            g.len() == 1
                || keep.is_some_and(|(k, over)| {
                    g.iter()
                        .all(|&i| items[i].key == *k || over.contains(&items[i].key))
                })
        })
        .collect();

    let group_of = |key: &str| {
        groups
            .iter()
            .position(|g| g.iter().any(|&i| items[i].key == key))
    };
    let mut per_folder: HashMap<(&str, Format), usize> = HashMap::new();
    for i in items {
        *per_folder.entry((i.dir(), i.format)).or_default() += 1;
    }
    let alone_together = |e: &Item, a: &Item| {
        e.dir() == a.dir()
            && per_folder[&(e.dir(), Format::Ebook)] == 1
            && per_folder[&(a.dir(), Format::Audiobook)] == 1
    };
    let mut taken = vec![false; groups.len()];
    // (ebook group, audiobook group, why they're one book or why that needs review)
    let mut pairs: Vec<(usize, usize, Result<PairedBy, String>)> = Vec::new();
    for d in decisions.iter().rev() {
        if let Decision::Pair { ebook, audiobook } = d
            && let (Some(e), Some(a)) = (group_of(ebook), group_of(audiobook))
            && !taken[e]
            && !taken[a]
            && items[groups[e][0]].format == Format::Ebook
            && items[groups[a][0]].format == Format::Audiobook
        {
            taken[e] = true;
            taken[a] = true;
            // Confirming a sure pair keeps its reason; only the user's own pairing is manual.
            let (se, sa) = (&sides[groups[e][0]], &sides[groups[a][0]]);
            let by = match se.pairs_with(sa, alone_together(se.item, sa.item)) {
                Some((Ok(by), _)) => by,
                _ => PairedBy::Manual,
            };
            pairs.push((e, a, Ok(by)));
        }
    }
    let free = |f: Format| -> Vec<usize> {
        (0..groups.len())
            .filter(|&g| !taken[g] && items[groups[g][0]].format == f)
            .collect()
    };
    let mut candidates = Vec::new();
    let audiobooks = free(Format::Audiobook);
    for e in free(Format::Ebook) {
        for &a in &audiobooks {
            let (se, sa) = (&sides[groups[e][0]], &sides[groups[a][0]]);
            let split = groups[e]
                .iter()
                .any(|&x| groups[a].iter().any(|&y| apart(x, y)));
            if !split
                && let Some((verdict, score)) = se.pairs_with(sa, alone_together(se.item, sa.item))
            {
                candidates.push((verdict, score, e, a));
            }
        }
    }
    candidates.sort_by(|x, y| {
        (x.0.is_err().cmp(&y.0.is_err()))
            .then(y.1.total_cmp(&x.1))
            .then((x.2, x.3).cmp(&(y.2, y.3)))
    });
    for (verdict, _, e, a) in candidates {
        if !taken[e] && !taken[a] {
            taken[e] = true;
            taken[a] = true;
            pairs.push((e, a, verdict));
        }
    }

    // `None` for a single format.
    let book = |e: Option<usize>, a: Option<usize>, verdict: Option<Result<PairedBy, String>>| {
        let (by, mut reasons) = match verdict {
            Some(Ok(by)) => (Some(by), vec![]),
            Some(Err(reason)) => (None, vec![reason]),
            None => (None, vec![]),
        };
        let mut sources = Vec::new();
        let mut keys = Vec::new();
        let mut links = Vec::new();
        for g in [e, a].into_iter().flatten() {
            let format = items[groups[g][0]].format;
            if !settled[g] {
                let name = if format == Format::Ebook {
                    "ebook"
                } else {
                    "audiobook"
                };
                reasons.push(format!("{} copies of the {name}", groups[g].len()));
            }
            for (n, &i) in groups[g].iter().enumerate() {
                sources.push(Source {
                    key: items[i].key.clone(),
                    format,
                    title: sides[i].title.clone(),
                    author: sides[i].author.clone(),
                    in_use: n == 0,
                });
                for f in &items[i].files {
                    keys.extend(std::iter::once(&f.path).chain(&f.links).cloned());
                    links.extend(f.links.iter().map(|l| (l.clone(), f.path.clone())));
                }
            }
        }
        let files =
            |g: Option<usize>| g.map_or_else(Vec::new, |g| items[groups[g][0]].files.clone());
        let main = &sides[groups[e.or(a).expect("a book has a format")][0]];
        Book {
            title: main.title.clone(),
            author: main.author.clone(),
            author_sort: main.item.meta.author_sort.clone(),
            description: [e, a]
                .into_iter()
                .flatten()
                .find_map(|g| items[groups[g][0]].meta.description.clone()),
            ebook: files(e),
            audiobook: files(a),
            keys,
            links,
            matched: Match {
                state: if reasons.is_empty() {
                    MatchState::Confident
                } else {
                    MatchState::NeedsReview
                },
                reasons,
                sources,
                by,
            },
        }
    };
    let mut books: Vec<Book> = pairs
        .into_iter()
        .map(|(e, a, verdict)| book(Some(e), Some(a), Some(verdict)))
        .collect();
    for (g, group) in groups.iter().enumerate() {
        if !taken[g] {
            let ebook = items[group[0]].format == Format::Ebook;
            books.push(if ebook {
                book(Some(g), None, None)
            } else {
                book(None, Some(g), None)
            });
        }
    }
    books.sort_by(|x, y| {
        (x.ebook.is_empty(), &x.title, &x.keys).cmp(&(y.ebook.is_empty(), &y.title, &y.keys))
    });
    books
}

#[cfg(test)]
mod tests;
