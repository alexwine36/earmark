//! Types shared between the Rust side and the TS apps.
//! `cargo test -p types` regenerates `packages/bindings/src/index.ts`.

use serde::{Deserialize, Serialize};
use specta::Type;

/// How sure the resolver is about a block's audio position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Anchored,
    Guessed,
    Unresolved,
}

/// A book's library status, computed by the server from its files and its processing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LibraryStatus {
    /// Only the ebook is on disk: a complete book to read.
    EbookOnly,
    /// Only the audiobook is on disk: a complete book to listen to.
    AudiobookOnly,
    /// Both formats exist; not queued for processing (or awaiting review, see `Match`).
    Imported,
    /// Waiting for a worker; readable and listenable already.
    Queued,
    /// Being synced; `LibraryBook::sync` says how far.
    Processing,
    /// Synced as far as processing can take it.
    Ready,
    /// Processing failed or found no match; the book detail says why.
    NeedsAttention,
}

/// A book's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Ebook,
    Audiobook,
}

/// Whether the library scan is sure a book's files belong together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum MatchState {
    /// A sure pairing, a single format, or what the user decided.
    #[default]
    Confident,
    /// An unsure pairing or duplicate copies: the book isn't processed until the user
    /// confirms, splits, re-pairs or chooses (`/api/books/{id}/confirm` and siblings).
    NeedsReview,
}

/// How the library scan put a book together from the files on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub state: MatchState,
    /// Why it needs review, e.g. `titles differ: “The Code Breaker” and “Codebreakers”`.
    pub reasons: Vec<String>,
    /// The book's copies: the ebook and audiobook in use, then unused duplicates.
    pub sources: Vec<Source>,
    /// Why its ebook and audiobook are one book; `None` for a single format.
    #[serde(default)]
    pub by: Option<PairedBy>,
}

/// Why a book's ebook and audiobook were taken for one book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PairedBy {
    /// They share an ISBN or ASIN.
    Identifier,
    /// Their metadata gives the same series and number, and their authors agree.
    Series,
    TitleAndAuthor,
    /// The user paired them, or confirmed the pairing.
    Manual,
}

/// One copy of a book on disk, with what its metadata says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// The EPUB's path, the single audio file's, or the folder of an audiobook in parts.
    /// The review endpoints take it to name a copy.
    pub key: String,
    pub format: Format,
    pub title: String,
    pub author: String,
    /// False for a duplicate the book doesn't use.
    pub in_use: bool,
}

/// The body of a review action: `POST /api/books/{id}/confirm`, `/split`, `/choose`,
/// `/pair` or `/join`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    /// The keys of the book's `match.sources`, in order, as the client showed them. If the
    /// match changed since (a scan in between), the server answers 409 instead of deciding
    /// about copies the user didn't see.
    pub seen: Vec<String>,
    /// For split and choose: the copy's key.
    #[serde(default)]
    pub key: Option<String>,
    /// For pair and join: the other book's id.
    #[serde(default)]
    pub with: Option<String>,
    /// For pair and join: the keys of the other book's `match.sources`, as `seen` is for
    /// this one.
    #[serde(default)]
    pub with_seen: Vec<String>,
}

/// Something the user decided about the library; the matcher never overrides it. One
/// `Action` (a join, "Not this book"…) makes several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Decision {
    /// This ebook and this audiobook are one book.
    Pair { ebook: String, audiobook: String },
    /// These two copies are different books.
    Split { a: String, b: String },
    /// Of its copies, use `keep`; `over` are the others the user saw.
    Keep { keep: String, over: Vec<String> },
    /// These two copies of one format are one book, whatever the matcher thinks.
    Join { a: String, b: String },
}

impl Decision {
    fn keys(&self) -> Vec<&str> {
        match self {
            Self::Pair { ebook, audiobook } => vec![ebook, audiobook],
            Self::Split { a, b } | Self::Join { a, b } => vec![a, b],
            Self::Keep { keep, over } => std::iter::once(keep)
                .chain(over)
                .map(String::as_str)
                .collect(),
        }
    }

    /// Whether this decision, newer, makes `older` moot: a pairing, split or join of the
    /// same two copies, or a choice among some of the same copies.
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

    /// Takes copy `key` out of the book. With other copies of its format it's split from
    /// each of them, so no join holds it in, and the book keeps one of them (another copy
    /// in use, if `key` was) paired with its other format. A join that tied `key` to another
    /// copy (`decided`, the user's decisions) also tied that copy into the book, so it's
    /// joined again, to the copy that stays. Without other copies of its format, `key` is
    /// split from the other format. Empty if there's nothing to split `key` from.
    #[must_use]
    pub fn split(m: &Match, key: &str, decided: &[Self]) -> Vec<Self> {
        let Some(s) = m.sources.iter().find(|s| s.key == key) else {
            return Vec::new();
        };
        let siblings = others(m, s.format, key);
        let Some(stays) = (if s.in_use {
            siblings.first().cloned()
        } else {
            in_use(m, s.format).map(|x| x.key.clone())
        }) else {
            return in_use(m, other(s.format))
                .map(|x| Self::Split {
                    a: x.key.clone(),
                    b: key.into(),
                })
                .into_iter()
                .collect();
        };
        let splits: Vec<Self> = siblings
            .into_iter()
            .map(|a| Self::Split { a, b: key.into() })
            .collect();
        let rejoins = decided
            .iter()
            .filter(|d| splits.iter().any(|n| n.replaces(d)))
            .filter_map(|d| match d {
                Self::Join { a, b } => {
                    let held = if a == key { b } else { a };
                    (*held != stays).then(|| Self::Join {
                        a: stays.clone(),
                        b: held.clone(),
                    })
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let pair = in_use(m, other(s.format)).map(|o| match s.format {
            Format::Ebook => Self::Pair {
                ebook: stays.clone(),
                audiobook: o.key.clone(),
            },
            Format::Audiobook => Self::Pair {
                ebook: o.key.clone(),
                audiobook: stays.clone(),
            },
        });
        splits.into_iter().chain(rejoins).chain(pair).collect()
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

    /// Makes book `b` part of book `a`: every copy of a format both have is joined to every
    /// copy of it in the other (so no older split keeps one out), the copies `a` uses stay
    /// in use, and its ebook and audiobook are paired. Empty if neither has a copy.
    #[must_use]
    pub fn join(a: &Match, b: &Match) -> Vec<Self> {
        let mut out = Vec::new();
        let mut used = Vec::new();
        for f in [Format::Ebook, Format::Audiobook] {
            let (xs, ys) = (copies(a, f), copies(b, f));
            out.extend(xs.iter().flat_map(|x| {
                ys.iter().map(|y| Self::Join {
                    a: (*x).into(),
                    b: (*y).into(),
                })
            }));
            let Some(keep) = in_use(a, f).or_else(|| in_use(b, f)) else {
                continue;
            };
            if !xs.is_empty() && !ys.is_empty() {
                out.push(Self::Keep {
                    keep: keep.key.clone(),
                    over: xs
                        .iter()
                        .chain(&ys)
                        .filter(|k| **k != keep.key)
                        .map(|k| (*k).into())
                        .collect(),
                });
            }
            used.push(keep.key.clone());
        }
        if let [ebook, audiobook] = &used[..] {
            out.push(Self::Pair {
                ebook: ebook.clone(),
                audiobook: audiobook.clone(),
            });
        }
        out
    }
}

/// A review action, `POST /api/books/{id}/<action>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ReviewAction {
    Confirm,
    Split,
    Choose,
    Pair,
    Join,
}

/// What the user did (`kind`) and the decisions it made, which newer actions may replace.
/// Listed by `GET /api/library/decisions`, newest first, and undone as listed by `POST
/// /api/library/decisions/undo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Action {
    pub kind: ReviewAction,
    pub decisions: Vec<Decision>,
}

impl Action {
    /// Adds `new` to the user's actions (oldest first), dropping the older decisions it
    /// replaces, and any action left with none.
    pub fn record(actions: &mut Vec<Self>, new: Self) {
        for a in actions.iter_mut() {
            a.decisions
                .retain(|old| !new.decisions.iter().any(|n| n.replaces(old)));
        }
        actions.retain(|a| !a.decisions.is_empty());
        actions.push(new);
    }

    /// Every action's decisions, oldest first, as the matcher takes them.
    #[must_use]
    pub fn decisions(actions: &[Self]) -> Vec<Decision> {
        actions.iter().flat_map(|a| a.decisions.clone()).collect()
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

fn copies(m: &Match, format: Format) -> Vec<&str> {
    m.sources
        .iter()
        .filter(|s| s.format == format)
        .map(|s| s.key.as_str())
        .collect()
}

fn others(m: &Match, format: Format, key: &str) -> Vec<String> {
    copies(m, format)
        .into_iter()
        .filter(|k| *k != key)
        .map(String::from)
        .collect()
}

const fn other(f: Format) -> Format {
    match f {
        Format::Ebook => Format::Audiobook,
        Format::Audiobook => Format::Ebook,
    }
}

/// A book as the library screen shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBook {
    pub id: String,
    pub title: String,
    pub author: String,
    /// The first author as the book sorts them ("Le Guin, Ursula K."), when its EPUB says;
    /// `null` sorts by the surname.
    pub author_sort: Option<String>,
    /// The series, from the files' metadata, else their names ("(Dune Chronicles #2)").
    pub series: Option<String>,
    /// The book's number in the series ("2", "2.5"), when known.
    pub series_number: Option<String>,
    /// Who reads the audiobook, from its tags or the EPUB ("Ray Porter").
    pub narrator: Option<String>,
    /// Reading position, 0–100.
    pub progress: u8,
    pub status: LibraryStatus,
    /// Share of blocks synced to the audio, 0–100.
    pub sync: u8,
    /// Sync state per chapter, in reading order. Empty until processing starts.
    pub chapters: Vec<State>,
    #[serde(rename = "match")]
    pub matched: Match,
    /// The cover's version, `null` when the files have none (draw the generated cover).
    /// `/api/books/{id}/cover/{size}?v={cover}` serves it.
    pub cover: Option<String>,
    /// The cover's dominant colour; `null` with no cover.
    pub tint: Option<Tint>,
    /// The format used last; `null` before the book is first opened.
    pub mode: Option<Mode>,
    /// When the book was last read or listened to (the position's `updated_at`, Unix ms);
    /// `null` before it's first opened.
    #[specta(type = Option<f64>)]
    pub opened_at: Option<i64>,
    /// Where the position is, as the client saved it; `null` before it's opened, or for a
    /// position saved before places were.
    pub place: Option<Place>,
    /// When the scan first found the book (Unix ms), for the library's Added sort.
    #[specta(type = f64)]
    pub added_at: i64,
    /// When this reader finished the book (Unix ms): at its end, or marked by hand; `null`
    /// while it isn't.
    #[specta(type = Option<f64>)]
    pub finished_at: Option<i64>,
    /// How many times this reader has finished the book.
    pub times_finished: u32,
}

/// Where a position is in its book, worked out by the client when it saves the position
/// (the naming rule for chapters is the client's), so the library can say it in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The chapter's name; `null` outside a named chapter.
    pub chapter: Option<String>,
    /// Audio time left in the chapter, ms at 1×; `null` when it isn't timed.
    pub chapter_left_ms: Option<u32>,
}

/// A chapter of the audiobook: one the files carry, or a file without any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioChapter {
    pub title: String,
    /// Where it starts in the whole audiobook, ms.
    pub start_ms: u32,
}

/// A colour in OKLCH without its lightness, which the theme sets.
// `u32` for specta only, so the fields render `number`: it writes floats as
// `number | null`, for NaN, which a tint never is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Tint {
    /// Degrees, 0–360.
    #[specta(type = u32)]
    pub hue: f32,
    /// 0–0.4; below about 0.02 the cover is grey.
    #[specta(type = u32)]
    pub chroma: f32,
}

/// The sizes a cover is served in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CoverSize {
    /// The library.
    Grid,
    /// The book page.
    Page,
    /// The player.
    Player,
}

/// The block ↔ time map a book's processing produces, as stored and served.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlockMap {
    pub blocks: Vec<MappedBlock>,
    /// (time in ms, block index) of every anchor, in order.
    pub anchors: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MappedBlock {
    /// The block's stable id: spine index, element path and char range.
    pub id: String,
    pub state: State,
    pub start_ms: Option<u32>,
    /// Guessed blocks: the earliest the block can start, the time of the anchor before it.
    #[serde(default)]
    pub early_ms: Option<u32>,
    /// Guessed blocks: the indexes of the anchored blocks around it, so the block is
    /// somewhere between them.
    #[serde(default)]
    pub between: Option<(u32, u32)>,
    /// The anchors around it (for an anchored block, its anchor and the next) are further
    /// apart in the text than speech covers in the time between, so the narrator skips some
    /// of it (an abridged reading) and where in it they are isn't known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
}

impl BlockMap {
    /// Share of the narrated blocks that have a time (anchored or guessed), 0–100. Narrated:
    /// from the first anchor's block to the last's, plus any with a time outside them (notes
    /// read at their reference), so front and back matter the narrator skips don't count.
    // Shown while processing; the book page counts narrated chapters.
    #[must_use]
    pub fn synced_pct(&self) -> u8 {
        // Anchors rise in narrated order, and so do their blocks.
        let span = (self.anchors.first().zip(self.anchors.last()))
            .map(|(f, l)| f.1 as usize..=l.1 as usize);
        let (mut synced, mut counted) = (0, 0);
        for (i, b) in self.blocks.iter().enumerate() {
            let timed = b.start_ms.is_some();
            synced += usize::from(timed);
            counted += usize::from(timed || span.as_ref().is_some_and(|s| s.contains(&i)));
        }
        u8::try_from(100 * synced / counted.max(1)).expect("a share is at most 100")
    }
}

/// A book with its processing detail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BookDetail {
    #[serde(flatten)]
    pub book: LibraryBook,
    /// The last processing error, if any.
    pub error: Option<String>,
    /// The latest round (0 is the first pass); `None` before processing starts.
    pub round: Option<u32>,
    pub jobs: JobCounts,
    /// While processing improves a ready book's sync in the background (`DENSE_PASS`): the
    /// share of its audio transcribed so far, in percent. `null` otherwise.
    pub improving: Option<u8>,
    /// Duration of each audio file in play order, in ms; `/api/books/{id}/audio/{n}`
    /// serves file `n`. Empty until processing has probed the audio.
    pub audio_ms: Vec<u32>,
    /// The audiobook's chapters in play order; empty without audio, or with a single file
    /// that has none.
    pub audio_chapters: Vec<AudioChapter>,
    /// What the book is about, from its own metadata, as plain text: paragraphs split by a
    /// blank line. `null` when its files don't say.
    pub description: Option<String>,
    /// The speed this reader last listened at: their position's, or after "Mark as not
    /// started", the one it had. `null` before they ever listened.
    pub rate: Option<f64>,
}

/// One block of the book's text, in reading order, as the reader renders it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ContentBlock {
    /// Same id as in the `BlockMap`.
    pub id: String,
    /// Spine (chapter file) index.
    pub spine: u32,
    #[serde(flatten)]
    pub kind: BlockKind,
    /// Display text; alt text for images.
    pub text: String,
    /// A contents entry's target: the id of the block a tap opens at. `null` for a block
    /// that isn't one link into the book.
    pub link: Option<String>,
    /// The entry of the book's own table of contents (`nav.xhtml`, else `toc.ncx`) that
    /// starts here, the first when several do (entries in a row are one already, their titles
    /// joined: "Part One: Chapter 1"); `null` elsewhere, and in a book without one.
    pub nav: Option<NavEntry>,
}

/// An entry of the book's own table of contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NavEntry {
    pub title: String,
    /// 0 for a top-level entry, 1 for one inside it, and so on.
    pub depth: u32,
}

/// A place in the book's text that matches a search, as `/api/books/{id}/search` gives it:
/// the matching words with some of the text around them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// The `ContentBlock` it's in.
    pub block_id: String,
    /// The text just before the match, from a word start; "…" first when cut.
    pub before: String,
    pub hit: String,
    /// The text just after the match, to a word end; "…" last when cut.
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BlockKind {
    Paragraph,
    Heading,
    /// `href` is the image's path in the EPUB; `/api/books/{id}/assets/{href}` serves it.
    Image {
        href: String,
    },
}

/// The server's health, as `/api/health` serves it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Health {
    pub ok: bool,
    /// Earmark's version: the image's when it runs in one.
    pub version: String,
    /// Only for a signed-in caller: it names the library's folders.
    pub scan: Option<ScanStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Admin,
    User,
}

/// The signed-in user, with the settings that follow them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    /// `None` only for the first admin before setup (with `AUTH_DISABLED`).
    pub username: Option<String>,
    pub role: Role,
    /// Whether an OIDC identity is connected: Settings offers to connect one when not.
    pub oidc_linked: bool,
    /// The client's stores by key (`earmark:appearance`, `earmark:reader`), as it saved them.
    /// Opaque here: the client checks every value it reads.
    // Exported (tests only) as `unknown`: specta refuses `Value`, whose numbers include i64.
    #[cfg_attr(test, specta(type = std::collections::HashMap<String, specta_typescript::Unknown>))]
    pub preferences: serde_json::Map<String, serde_json::Value>,
}

/// `GET /api/auth`: who is calling, and what the server needs before anything else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AuthStatus {
    /// `None`: signed out.
    pub user: Option<Me>,
    /// No admin yet: only the setup page works.
    pub setup: bool,
    /// `AUTH_DISABLED`: no sign-in at all.
    pub disabled: bool,
    /// The sign-in provider's button, when OIDC is on.
    pub oidc: Option<OidcSignIn>,
}

/// How the sign-in page offers the provider (`OIDC_BUTTON_TEXT`, `OIDC_AUTO_LAUNCH`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OidcSignIn {
    pub button_text: String,
    /// Go to the provider without showing the page, unless the URL has `?local`.
    pub auto_launch: bool,
}

/// `POST /api/auth/sign-out`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SignedOut {
    /// Where the app goes next to end the provider's session too; `None`: the sign-in page.
    pub logout_url: Option<String>,
}

/// `POST /api/auth/sign-in`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SignIn {
    pub username: String,
    pub password: String,
}

/// `POST /api/auth/setup`: the code from the server's log, and the first admin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Setup {
    pub code: String,
    pub username: String,
    pub password: String,
}

/// Why sign-in or setup failed: `code` for tests and logs, `message` for the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AuthFailure {
    pub code: String,
    pub message: String,
}

/// One of the caller's API keys, as Settings lists it: never the key itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ApiKey {
    pub id: String,
    pub name: String,
    /// The key's first 8 characters (`ek_` and 5 more), to tell keys apart.
    pub prefix: String,
    /// Unix seconds.
    #[specta(type = f64)]
    pub created_at: u64,
    #[specta(type = Option<f64>)]
    pub last_used_at: Option<u64>,
    /// `None`: never expires.
    #[specta(type = Option<f64>)]
    pub expires_at: Option<u64>,
}

/// `POST /api/me/keys`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NewApiKey {
    pub name: String,
    /// Unix seconds; `None`: never expires.
    #[specta(type = Option<f64>)]
    pub expires_at: Option<u64>,
}

/// A new API key: `key` is shown this once, and only its hash is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CreatedApiKey {
    pub key: String,
    pub info: ApiKey,
}

/// `POST /api/auth/mobile/sign-in`: the password form of a sign-in the app started at
/// `/api/auth/mobile/start` (`mobile`: its id, from the sign-in page's `?mobile=`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MobileSignIn {
    pub mobile: String,
    pub username: String,
    pub password: String,
}

/// `GET /api/auth/mobile/pending/{id}`: the sign-in the app started, for the page to ask
/// whether to go on with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MobilePending {
    /// The name the app gave its device.
    pub device: String,
}

/// Where the browser goes once the app's sign-in is done: the app's URI, with the code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MobileSignedIn {
    pub url: String,
}

/// `POST /api/auth/mobile/token`: the one-time code (with the `state` and the PKCE verifier
/// the app started with), or a refresh token, for new tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "grant", rename_all = "camelCase")]
pub enum MobileGrant {
    Code {
        code: String,
        state: String,
        #[serde(rename = "codeVerifier")]
        code_verifier: String,
    },
    Refresh {
        #[serde(rename = "refreshToken")]
        refresh_token: String,
    },
    /// A pairing code from the QR code in Settings › Devices (`PairingCode`), and the name
    /// the app gives its device.
    Pair { code: String, device: String },
}

/// `POST /api/me/devices/pair`: a one-time code for the app, shown as a QR code
/// (`earmark://connect?server=<server>&pair=<code>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    /// `PUBLIC_URL`'s origin; none without it: the page's own origin is the server's.
    pub server: Option<String>,
    /// Seconds the code works.
    #[specta(type = f64)]
    pub expires_in: u64,
}

/// The app's tokens: `access_token` goes in `Authorization: Bearer`; `refresh_token` gets
/// new ones (once: it is replaced each time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MobileTokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Seconds the access token lasts.
    #[specta(type = f64)]
    pub expires_in: u64,
}

/// A device the app is signed in on, as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    /// What the app called it at sign-in.
    pub name: String,
    /// Unix seconds.
    #[specta(type = f64)]
    pub created_at: u64,
    /// When it last got new tokens.
    #[specta(type = f64)]
    pub last_used_at: u64,
    /// The address it last got them from, as `TRUSTED_PROXIES` lets the server see it.
    pub ip: Option<String>,
    /// The device asking: the app's own entry in the list.
    pub current: bool,
}

/// A user as the admin's Users list shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AdminUser {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub role: Role,
    pub disabled: bool,
    /// Has a local password (else signs in only through the provider).
    pub has_password: bool,
    pub oidc_linked: bool,
    /// Unix seconds.
    #[specta(type = f64)]
    pub created_at: u64,
    #[specta(type = Option<f64>)]
    pub last_login_at: Option<u64>,
    /// Devices the app is signed in on.
    pub devices: u32,
}

/// `GET /api/admin/users`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Users {
    pub users: Vec<AdminUser>,
    /// What to register at the provider, when OIDC is on.
    pub oidc: Option<RedirectUris>,
}

/// The URIs to register at the sign-in provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RedirectUris {
    /// `PUBLIC_URL` + `/api/auth/oidc/callback`.
    pub redirect: String,
    /// `PUBLIC_URL` + `/sign-in`.
    pub after_logout: String,
}

/// `POST /api/admin/users`: a local account. Without a password, it signs in only through
/// the provider (linked by `email`, or connected by its user).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NewUser {
    pub username: String,
    pub email: Option<String>,
    pub password: Option<String>,
    pub role: Role,
}

/// `PATCH /api/admin/users/{id}`: what changes; the rest stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct UserChange {
    pub role: Option<Role>,
    pub disabled: Option<bool>,
}

/// `PUT /api/admin/users/{id}/password`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NewPassword {
    pub password: String,
}

/// One row of the audit log: a sign-in or its failure, a sign-out, an API key made or
/// revoked, or an admin's action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AuditEntry {
    /// Unix seconds.
    #[specta(type = f64)]
    pub at: u64,
    /// The client's address, as `TRUSTED_PROXIES` lets the server see it.
    pub ip: Option<String>,
    /// Who did it (or, for a failed sign-in, the name typed), at the time.
    pub username: Option<String>,
    /// `sign_in`, `sign_in_failed`, `sign_out`, `key_created`, `user_deleted`…
    pub event: String,
    /// How they signed in, why it failed, or what an action was done to.
    pub detail: Option<String>,
}

/// The outcome of the library scan, so failures are visible outside the logs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    /// Unix seconds.
    #[specta(type = Option<f64>)]
    pub last_scan_at: Option<u64>,
    #[specta(type = Option<f64>)]
    pub last_success_at: Option<u64>,
    pub last_error: Option<String>,
    /// The folders the last successful scan couldn't read all of; their books were kept as
    /// they were.
    pub unreadable: Vec<String>,
}

/// Which view the reader was in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Read,
    Listen,
}

/// The one reading position of a book (one user in v1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    /// The block it's at; `""` for a book without text (an audiobook alone).
    pub block_id: String,
    /// Audio time of the position in ms: the playhead, or the block's start when reading.
    pub ms: u32,
    pub mode: Mode,
    /// Unix ms, set by the client; an older position never replaces a newer one.
    #[specta(type = f64)]
    pub updated_at: i64,
    /// Where this is, for the library; optional for clients from before places.
    #[serde(default)]
    pub place: Option<Place>,
    /// The playback speed the book was last listened at; optional for clients from before
    /// it, whose saves keep the stored one.
    #[serde(default)]
    pub rate: Option<f64>,
    /// Unix ms when playback paused here, set by the client; `None` while playing. Resuming
    /// rewinds by how long ago that was, even after a reload or on another device.
    #[serde(default)]
    #[specta(type = Option<f64>)]
    pub paused_at: Option<i64>,
}

/// A marked place in a book, one reader's own: `GET /api/books/:id/bookmarks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: String,
    /// The block it's at; `""` for a book without text (an audiobook alone).
    pub block_id: String,
    /// The playhead in ms when it was set while listening; `None` when set while reading.
    pub ms: Option<u32>,
    pub note: Option<String>,
    /// Unix seconds.
    #[specta(type = f64)]
    pub created_at: u64,
}

/// `POST /api/books/:id/bookmarks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NewBookmark {
    pub block_id: String,
    #[serde(default)]
    pub ms: Option<u32>,
    #[serde(default)]
    pub note: Option<String>,
}

/// `PUT /api/books/:id/bookmarks/:bookmark`: the note, or `None` to clear it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BookmarkNote {
    pub note: Option<String>,
}

/// A book's chunk jobs by state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct JobCounts {
    pub queued: u32,
    pub leased: u32,
    pub done: u32,
    pub failed: u32,
}

/// What a book's work is, as Settings › Server › Jobs shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// Its first pass and the rounds after it.
    FirstPass,
    /// Processing from scratch again, keeping the sync it had until this run is ready.
    SyncAgain,
    /// Its sync is out of date: the map is rebuilt from the stored transcripts.
    UpdateMap,
    /// The stored transcripts are searched again in the text, then the map rebuilt.
    UpdateText,
    /// The audio is transcribed again.
    UpdateTranscript,
    /// The dense pass of a ready book (`DENSE_PASS`).
    Dense,
}

/// A book the server is working on, or will.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub title: String,
    pub kind: JobKind,
    /// The latest round (0 is the first pass); `None` before its plan.
    pub round: Option<u32>,
    /// The order the server takes work in: 0 first (a first pass, its rounds, Sync again),
    /// then 1 (an update), then 2 (the dense pass).
    pub priority: u8,
    /// Its chunk jobs, while it runs a pass that transcribes; `None` otherwise.
    pub jobs: Option<JobCounts>,
    /// A dense pass's share of the audio checked so far, in percent, as `BookDetail::improving`.
    pub improving: Option<u8>,
    /// When this run started, in Unix seconds; `None` while it waits.
    #[specta(type = Option<f64>)]
    pub started_at: Option<u64>,
}

/// Whether the dense pass runs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DensePass {
    /// `DENSE_PASS=false`.
    Off,
    /// It runs while the server is quiet.
    On,
    /// The server is busy: the 1-minute load per CPU is at or above the limit
    /// (`DENSE_MAX_LOAD`).
    Paused { load: f64, limit: f64 },
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RunOutcome {
    /// A first pass or Sync again made the book ready.
    Ready,
    /// A ready book's sync was updated, or improved by its dense pass.
    Updated,
    /// The book needs attention, for `Run::error`.
    Failed,
    /// An update or dense pass of a ready book stopped (a dense round that would have made
    /// the sync worse, say): the sync it had stays, for `Run::error`.
    Kept,
}

/// A finished run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// The book's id, while the book is still there (its id and title unchanged): ids of
    /// books gone from the library are given to new ones.
    pub id: Option<String>,
    pub title: String,
    pub kind: JobKind,
    pub outcome: RunOutcome,
    pub error: Option<String>,
    /// Unix seconds; `None` for a run that started before the server kept it.
    #[specta(type = Option<f64>)]
    pub started_at: Option<u64>,
    #[specta(type = f64)]
    pub finished_at: u64,
}

/// `GET /api/admin/jobs`: what the server is working on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Jobs {
    pub running: Vec<Job>,
    /// In the order the server will take them: the first 100 (`waiting_total` counts them all).
    pub waiting: Vec<Job>,
    pub waiting_total: u32,
    pub dense: DensePass,
    /// The latest finished runs, newest first.
    pub recent: Vec<Run>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_typescript_bindings() {
        let types = specta::Types::default()
            .register::<LibraryBook>()
            .register::<CoverSize>()
            .register::<BookDetail>()
            .register::<BlockMap>()
            .register::<ContentBlock>()
            .register::<SearchHit>()
            .register::<Position>()
            .register::<Bookmark>()
            .register::<NewBookmark>()
            .register::<BookmarkNote>()
            .register::<Review>()
            .register::<Decision>()
            .register::<Action>()
            .register::<Health>()
            .register::<AuthStatus>()
            .register::<SignIn>()
            .register::<Setup>()
            .register::<AuthFailure>()
            .register::<OidcSignIn>()
            .register::<SignedOut>()
            .register::<NewApiKey>()
            .register::<CreatedApiKey>()
            .register::<AuditEntry>()
            .register::<MobileSignIn>()
            .register::<MobilePending>()
            .register::<MobileSignedIn>()
            .register::<MobileGrant>()
            .register::<MobileTokens>()
            .register::<PairingCode>()
            .register::<Device>()
            .register::<Users>()
            .register::<NewUser>()
            .register::<UserChange>()
            .register::<NewPassword>()
            .register::<Jobs>();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/bindings/src/index.ts"
        );
        specta_typescript::Typescript::default()
            .export_to(path, &types, specta_serde::Format)
            .unwrap();
    }

    /// Decisions are stored as this JSON: it must stay loadable.
    #[test]
    fn stored_decisions_stay_loadable() {
        let stored = r#"[
            {"kind":"pair","ebook":"/e","audiobook":"/a"},
            {"kind":"split","a":"/a","b":"/b"},
            {"kind":"keep","keep":"/k","over":["/o"]},
            {"kind":"join","a":"/x","b":"/y"}
        ]"#;
        let s = String::from;
        assert_eq!(
            serde_json::from_str::<Vec<Decision>>(stored).unwrap(),
            [
                Decision::Pair {
                    ebook: s("/e"),
                    audiobook: s("/a")
                },
                Decision::Split {
                    a: s("/a"),
                    b: s("/b")
                },
                Decision::Keep {
                    keep: s("/k"),
                    over: vec![s("/o")]
                },
                Decision::Join {
                    a: s("/x"),
                    b: s("/y")
                },
            ]
        );
    }

    #[test]
    fn serializes_camel_case() {
        let b = LibraryBook {
            id: "a".into(),
            title: "T".into(),
            author: "A".into(),
            author_sort: Some("A, B".into()),
            series: Some("S".into()),
            series_number: Some("2".into()),
            narrator: Some("N".into()),
            progress: 6,
            status: LibraryStatus::EbookOnly,
            sync: 0,
            chapters: vec![State::Guessed],
            matched: Match {
                state: MatchState::NeedsReview,
                reasons: vec!["r".into()],
                sources: vec![Source {
                    key: "/b/a.epub".into(),
                    format: Format::Ebook,
                    title: "T".into(),
                    author: "A".into(),
                    in_use: true,
                }],
                by: None,
            },
            cover: Some("v1".into()),
            tint: Some(Tint {
                hue: 29.5,
                chroma: 0.25,
            }),
            mode: Some(Mode::Listen),
            opened_at: Some(7),
            place: None,
            added_at: 9,
            finished_at: Some(11),
            times_finished: 2,
        };
        assert_eq!(
            serde_json::to_string(&b).unwrap(),
            r#"{"id":"a","title":"T","author":"A","authorSort":"A, B","series":"S","seriesNumber":"2","narrator":"N","progress":6,"status":"ebookOnly","sync":0,"chapters":["guessed"],"match":{"state":"needsReview","reasons":["r"],"sources":[{"key":"/b/a.epub","format":"ebook","title":"T","author":"A","inUse":true}],"by":null},"cover":"v1","tint":{"hue":29.5,"chroma":0.25},"mode":"listen","openedAt":7,"place":null,"addedAt":9,"finishedAt":11,"timesFinished":2}"#
        );
    }

    #[test]
    fn synced_share_counts_only_narrated_blocks() {
        let block = |start_ms: Option<u32>| MappedBlock {
            id: String::new(),
            state: State::Unresolved,
            start_ms,
            early_ms: None,
            between: None,
            skipped: false,
        };
        // Front matter, the narrated text (one block of it unsynced), back matter, and a
        // note printed at the end that has its reference's time.
        let map = BlockMap {
            blocks: vec![
                block(None),
                block(Some(0)),
                block(None),
                block(Some(2_000)),
                block(None),
                block(Some(1_000)),
            ],
            anchors: vec![(0, 1), (2_000, 3)],
        };
        assert_eq!(map.synced_pct(), 75);
        let unmatched = BlockMap {
            blocks: vec![block(None)],
            anchors: vec![],
        };
        assert_eq!(unmatched.synced_pct(), 0);
    }
}
