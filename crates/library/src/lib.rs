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
//!    Titles whose numbers differ ("What If?" and "What If? 2"), and different numbers in
//!    one series, never match, as copies or as a pair; the same series and number with
//!    agreeing authors make a candidate pair sure. Two narrators' audiobooks are never
//!    copies unless the user chose between them, and an ebook that would pair with either
//!    goes to review.
//!    The user's splits keep two copies apart forever, and their joins keep two copies of
//!    one format together.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub use types::Decision;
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

// The site's library page lists these three, in its "Supported files": a test fails when it disagrees.
/// The ebook extension.
const EBOOK: &str = "epub";
/// The one-file audiobook extension.
const M4B: &str = "m4b";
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
    /// The series, as written.
    pub series: Option<String>,
    /// The book's number in it, as written ("2", "1.0", "2/7"): see [`index`].
    pub series_number: Option<String>,
    /// Who reads the audiobook (or the EPUB's narrator), as written.
    pub narrator: Option<String>,
}

impl Meta {
    /// From audio tags: the album, else (for a single file, not a book in `parts`, whose
    /// titles are chapters) the title; the album artist, else the artist, through
    /// [`names`]; the ISBN and ASIN; the synopsis, else the description, else the comment,
    /// as written; the series and number from their tags, else from `grouping` ("Dune #2");
    /// the narrator.
    #[must_use]
    pub fn from_tags(tags: &HashMap<String, String>, parts: bool) -> Self {
        let get = |k: &str| tags.get(k).filter(|v| !v.is_empty());
        let tag = |keys: &[&str]| keys.iter().find_map(|k| get(k));
        // MP4's `©mvn`/`©mvi` would be `mvnm`/`mvin`, but ffprobe doesn't surface them yet.
        let (series, series_number) = match tag(&["series", "show", "mvnm"]) {
            Some(s) => (
                Some(s.clone()),
                tag(&["series-part", "mvin", "part"]).cloned(),
            ),
            None => get("grouping").and_then(|g| series_in(g)).unzip(),
        };
        let authors = tag(&["album_artist", "artist"]).map_or_else(Vec::new, |a| names(a));
        // Audible puts the narrator in `composer`; other rips may put the author there.
        let composer =
            get("composer").filter(|c| !authors.iter().any(|a| same_author(&words(a), &words(c))));
        Self {
            title: tag(if parts {
                &["album"]
            } else {
                &["album", "title"]
            })
            .cloned(),
            identifiers: ["isbn", "asin", "audible_asin"]
                .iter()
                .filter_map(|k| get(k).cloned())
                .collect(),
            // `synopsis` is iTunes' long description; `description` may be its first 255 characters.
            description: tag(&["synopsis", "description", "comment"]).cloned(),
            series,
            series_number,
            narrator: get("narrator").or(composer).cloned(),
            authors,
            ..Self::default()
        }
    }
}

/// A narrator as shown: without "Read by" in front or "(Narrator)" or ", Narrator" after.
fn shown_narrator(n: &str) -> String {
    let lower = n.to_lowercase();
    let start = ["read by ", "narrated by "]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map_or(0, |p| p.len());
    let end = [" (narrator)", ", narrator"]
        .iter()
        .find(|s| lower.ends_with(*s))
        .map_or(n.len(), |s| n.len() - s.len());
    n.get(start..end).unwrap_or(n).trim().to_owned()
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
            Some(EBOOK) => items.push(single(f, Format::Ebook)),
            Some(M4B) => items.push(single(f, Format::Audiobook)),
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

/// A book as the library stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub title: String,
    pub author: String,
    /// The first author as the copy shown sorts them, if its metadata says (an EPUB's).
    pub author_sort: Option<String>,
    /// The ebook's description (the copy in use first), else the audiobook's.
    pub description: Option<String>,
    /// The in-use ebook's series and number ([`index`]), else the audiobook's.
    pub series: Option<String>,
    pub series_number: Option<String>,
    /// The audiobook's narrator (the copy in use first), else the ebook's.
    pub narrator: Option<String>,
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
    /// A year ending the main title ("Best American Science Writing 2019") and a track
    /// ("… - 01"): compared only when both titles have one, and not part of `full`.
    year: Option<u32>,
    track: Option<u32>,
    /// The first number after one of [`SERIES`].
    series: Option<u32>,
}

impl Forms {
    fn of(raw: &str, authors: &[Vec<String>]) -> Self {
        let s = strip_brackets(&colons(raw));
        // A zero-padded number alone after a final " - " is a track ("Project Hail Mary - 01").
        let (s, track) = match s.rsplit_once(" - ") {
            Some((head, t))
                if t.trim().len() > 1
                    && t.trim().starts_with('0')
                    && t.trim().bytes().all(|b| b.is_ascii_digit()) =>
            {
                (head.to_owned(), t.trim().parse().ok())
            }
            _ => (s, None),
        };
        // A sequel's number is the main title's last word ("Rocky II") or its last before a
        // " - " subtitle ("What If 2 - Additional…"), or a part between colons that is only
        // a number ("What If: 2: …"); a subtitle's numbers aren't. Before " - ", not a lone
        // number ("2 - Dune Messiah") or an author ("Robert S. Mueller III - …").
        let mut parts = s.split(':');
        let main_raw = parts.next().unwrap_or_default();
        let mut main = words(main_raw);
        // Anywhere: "Mistborn: Book One" and "Mistborn: Book Two" differ.
        let series = words(&s).windows(2).find_map(|p| {
            SERIES
                .contains(&p[0].as_str())
                .then(|| number(&p[1], true))
                .flatten()
        });
        let last_number = |w: &[String]| match w {
            [.., p, _] if SERIES.contains(&p.as_str()) => None,
            [.., n] => number(n, false),
            [] => None,
        };
        let from_head = main_raw
            .split_once(" - ")
            .map(|(h, _)| words(h))
            .filter(|h| h.len() > 1 && !authors.iter().any(|a| same_author(h, a)))
            .and_then(|h| last_number(&h));
        let (last, year) = match from_head.or_else(|| last_number(&main)) {
            Some(n) if (1000..2100).contains(&n) => (None, Some(n)),
            n => (n, None),
        };
        // A year ending the title isn't compared as words: "The Martian 2015" is "The Martian".
        if year.is_some() && from_head.is_none() && main.len() > 1 {
            main.pop();
        }
        let numbers = last
            .into_iter()
            .chain(parts.filter_map(|p| match words(p).as_slice() {
                [n] => number(n, false),
                _ => None,
            }))
            .collect();
        let subtitle = s.split_once(':').map(|(_, rest)| words(rest));
        let full = clean(
            main.iter()
                .cloned()
                .chain(subtitle.iter().flatten().cloned())
                .collect(),
            authors,
        );
        let short = subtitle
            .map(|_| clean(main, authors))
            .filter(|m| !m.is_empty() && *m != full);
        Self {
            full,
            short,
            numbers,
            year,
            track,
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
            || self.year.zip(other.year).is_some_and(|(a, b)| a != b)
            || self.track.zip(other.track).is_some_and(|(a, b)| a != b)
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

/// A word's number: digits, or a Roman numeral of two letters or more ("I" is a word).
/// After "Book" (`marked`), any Roman numeral and "one" to "twenty" too.
fn number(w: &str, marked: bool) -> Option<u32> {
    #[rustfmt::skip]
    const SPELLED: [&str; 20] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
        "nineteen", "twenty",
    ];
    if let Ok(n) = w.parse() {
        return Some(n);
    }
    if marked && let Some(i) = SPELLED.iter().position(|s| *s == w) {
        return u32::try_from(i + 1).ok();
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

/// A number in a series as stored: "1.0" is "1", "2/7" is "2", "II" is "2"; `None` if it
/// isn't one.
fn index(n: &str) -> Option<String> {
    let n = n.split('/').next()?.trim();
    match n.parse::<f64>() {
        Ok(n) => (n.is_finite() && n >= 0.0).then(|| n.to_string()),
        Err(_) => number(&n.to_lowercase(), true).map(|n| n.to_string()),
    }
}

/// The series and number a name gives, in brackets or at the end of its main title:
/// "(Dune Chronicles #2)", "[Dune, Book 2]", "Dune, Book Two". Not "2 - Dune Messiah",
/// which has no series name (and looks like a track).
fn series_in(raw: &str) -> Option<(String, String)> {
    let raw = colons(raw);
    let brackets = raw
        .split(['(', '['])
        .skip(1)
        .filter_map(|g| g.split_once([')', ']']).map(|(g, _)| g.to_owned()));
    let main = strip_brackets(&raw)
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    brackets.chain([main]).find_map(|g| {
        let (name, n) = match g.rsplit_once('#') {
            Some((name, n)) => (name.to_owned(), index(n)?),
            None => {
                let (rest, n) = g.trim().rsplit_once(' ')?;
                let (name, marker) = rest.trim_end().rsplit_once(' ').unwrap_or(("", rest));
                let marker = marker.trim_end_matches('.').to_lowercase();
                if !SERIES.contains(&marker.as_str()) {
                    return None;
                }
                (
                    name.to_owned(),
                    number(&n.to_lowercase(), true)?.to_string(),
                )
            }
        };
        let name = name.trim().trim_end_matches(',').trim();
        (!name.is_empty()).then(|| (name.to_owned(), n))
    })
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
/// trailing "Book 3" ("Part One", "Book I") and a leading article.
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
        && number(n, true).is_some()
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
    /// The series and number ([`index`]) its metadata gives, else its names.
    series: Option<(String, Option<String>)>,
    /// The series' words, to compare.
    series_words: Vec<String>,
    /// Each narrator's words.
    narrators: Vec<Vec<String>>,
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
        let series = match &item.meta.series {
            Some(name) => Some((
                name.clone(),
                item.meta.series_number.as_deref().and_then(index),
            )),
            None => raw
                .iter()
                .find_map(|t| series_in(t))
                .map(|(s, n)| (s, Some(n))),
        };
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
            series_words: series.as_ref().map_or_else(Vec::new, |s| words(&s.0)),
            series,
            narrators: item
                .meta
                .narrator
                .as_deref()
                .map_or_else(Vec::new, names)
                .iter()
                .map(|n| words(n))
                .collect(),
        }
    }

    /// In one series, whether at the same number; `None` unless both name the series and
    /// a number in it.
    fn same_number(&self, other: &Self) -> Option<bool> {
        let ((_, x), (_, y)) = (self.series.as_ref()?, other.series.as_ref()?);
        if self.series_words != other.series_words {
            return None;
        }
        Some(x.as_ref()? == y.as_ref()?)
    }

    /// Both say who reads them, and no one reads both: different editions.
    fn narrators_differ(&self, other: &Self) -> bool {
        !self.narrators.is_empty()
            && !other.narrators.is_empty()
            && !self
                .narrators
                .iter()
                .any(|a| other.narrators.iter().any(|b| same_author(a, b)))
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

    /// 0 for different numbers in one series, unless whole titles are surely one book
    /// (series are numbered by publication or by story: Narnia), not just one's main title
    /// and the other ("Mistborn" and "Mistborn: The Well of Ascension").
    fn similarity(&self, other: &Self) -> f64 {
        let pairs = || {
            self.titles
                .iter()
                .flat_map(|x| other.titles.iter().map(move |y| (x, y)))
        };
        let same_titles =
            || pairs().any(|(x, y)| x.similarity(y) > 0.0 && sim(&x.full, &y.full) >= CONFIDENT);
        if self.same_number(other) == Some(false) && !same_titles() {
            return 0.0;
        }
        pairs().map(|(x, y)| x.similarity(y)).fold(0.0, f64::max)
    }

    /// Copies of one book in one format (but see [`Self::narrators_differ`]).
    fn same_book(&self, other: &Self) -> bool {
        let authors = self.authors(other);
        self.shares_id(other, &authors)
            || (authors == Authors::Agree && self.similarity(other) >= CONFIDENT)
    }

    /// Whether this ebook and that audiobook are one book: `Ok(why)` if surely,
    /// `Err(reason)` if maybe, with a score to rank candidates (a shared identifier first,
    /// then title similarity). The same series and number with agreeing authors make a
    /// candidate sure; they don't make one, nor when both have identifiers and none match
    /// (Calibre numbers an unnumbered series 1).
    fn pairs_with(&self, a: &Self, same_folder: bool) -> Option<(Result<PairedBy, String>, f64)> {
        let authors = self.authors(a);
        if authors == Authors::Differ {
            return None;
        }
        // A shared identifier outranks any title; unclear authors still need review.
        let id = self.shares_id(a, &authors);
        let series = authors == Authors::Agree
            && (id || self.ids.is_empty() || a.ids.is_empty())
            && self.same_number(a) == Some(true);
        let score = if id {
            f64::INFINITY
        } else {
            self.similarity(a)
        };
        let slack = if same_folder { SAME_FOLDER } else { 0.0 };
        if score < CANDIDATE - slack {
            return None;
        }
        let verdict = if score < CONFIDENT - slack && !series {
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
        } else if series {
            Ok(PairedBy::Series)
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
            Decision::Split { a, b } | Decision::Join { a, b } => vec![a, b],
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
        Decision::Split { a, b } | Decision::Join { a, b } => a != b,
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
    // Both ways round, the pairs of keys the user split; and per copy, the first of the
    // copies it's joined to, through any chain of joins (union-find).
    let index: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(i, it)| (it.key.as_str(), i))
        .collect();
    let mut splits: HashSet<(&str, &str)> = HashSet::new();
    let mut root: Vec<usize> = (0..items.len()).collect();
    let find = |root: &mut Vec<usize>, mut x: usize| {
        while root[x] != x {
            root[x] = root[root[x]];
            x = root[x];
        }
        x
    };
    // Copies the user chose among: still copies, even of two narrators' editions.
    let mut chosen: HashSet<(&str, &str)> = HashSet::new();
    for d in &decisions {
        match d {
            Decision::Split { a, b } => splits.extend([(a.as_str(), b.as_str()), (b, a)]),
            Decision::Join { a, b } => {
                if let (Some(&x), Some(&y)) = (index.get(a.as_str()), index.get(b.as_str())) {
                    let (x, y) = (find(&mut root, x), find(&mut root, y));
                    root[x.max(y)] = x.min(y);
                }
            }
            Decision::Keep { keep, over } => {
                for o in over {
                    chosen.extend([(keep.as_str(), o.as_str()), (o, keep)]);
                }
            }
            Decision::Pair { .. } => {}
        }
    }
    let root: Vec<usize> = (0..items.len()).map(|i| find(&mut root, i)).collect();
    let mut joined = vec![0usize; items.len()];
    for &r in &root {
        joined[r] += 1;
    }
    let apart = |x: usize, y: usize| splits.contains(&(&*items[x].key, &*items[y].key));

    let mut groups: Vec<Vec<usize>> = Vec::new();
    // Joined copies first, so a copy of the same book follows its joined group in any order.
    let order = (0..items.len())
        .filter(|&i| joined[root[i]] > 1)
        .chain((0..items.len()).filter(|&i| joined[root[i]] == 1));
    for i in order {
        let s = &sides[i];
        let fits = |g: &Vec<usize>, with: &dyn Fn(usize) -> bool| {
            items[g[0]].format == s.item.format
                && g.iter().any(|&j| with(j))
                && g.iter().all(|&j| !apart(i, j))
        };
        // The group the user joined it to, else one with a copy of the same book.
        let group = (joined[root[i]] > 1)
            .then(|| groups.iter().position(|g| fits(g, &|j| root[j] == root[i])))
            .flatten()
            .or_else(|| {
                groups.iter().position(|g| {
                    fits(g, &|j| sides[j].same_book(s))
                        && g.iter().all(|&j| {
                            !sides[j].narrators_differ(s)
                                || chosen.contains(&(&*items[i].key, &*items[j].key))
                        })
                })
            });
        match group {
            Some(g) => groups[g].push(i),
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
    // An ebook that pairs surely with two narrators' editions goes to review, not to either
    // one. Any copy of each may name the narrator.
    let narrator = |i: usize| {
        sides[i]
            .item
            .meta
            .narrator
            .as_deref()
            .map_or_else(String::new, shown_narrator)
    };
    let differ = |a: usize, b: usize| {
        groups[a].iter().find_map(|&x| {
            groups[b]
                .iter()
                .find(|&&y| sides[x].narrators_differ(&sides[y]))
                .map(|&y| (x, y))
        })
    };
    let rivals: Vec<Option<(usize, usize)>> = candidates
        .iter()
        .map(|(_, _, e, a)| {
            candidates
                .iter()
                .filter(|c| c.2 == *e && c.3 != *a && (c.0.is_ok() || c.1 >= CONFIDENT))
                .find_map(|c| differ(*a, c.3))
        })
        .collect();
    for (c, rival) in candidates.iter_mut().zip(rivals) {
        if let (Ok(_), Some((own, rival))) = (&c.0, rival) {
            c.0 = Err(format!(
                "narrators differ: “{}” and “{}”",
                narrator(own),
                narrator(rival)
            ));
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
        let series = [e, a]
            .into_iter()
            .flatten()
            .find_map(|g| sides[groups[g][0]].series.as_ref());
        // What the first of these formats' copies (the one in use first) says.
        let first = |gs: [Option<usize>; 2], field: &dyn Fn(&Meta) -> Option<String>| {
            gs.into_iter()
                .flatten()
                .find_map(|g| groups[g].iter().find_map(|&i| field(&items[i].meta)))
        };
        Book {
            title: main.title.clone(),
            author: main.author.clone(),
            author_sort: main.item.meta.author_sort.clone(),
            description: first([e, a], &|m| m.description.clone()),
            series: series.map(|s| s.0.clone()),
            series_number: series.and_then(|s| s.1.clone()),
            narrator: first([a, e], &|m| m.narrator.as_deref().map(shown_narrator)),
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
