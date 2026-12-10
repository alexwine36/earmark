//! A small client for Chaptarr (Readarr v1 API, see docs/research.md §5) and the
//! pairing of its ebook and audiobook records into books.
//! Typed only with the fields we use; serde ignores the rest.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context, Result};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaType {
    Ebook,
    Audiobook,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub author_id: i64,
    pub foreign_book_id: String,
    pub media_type: MediaType,
    /// ISO 8601 in UTC, so it sorts as a string.
    pub added: String,
    #[serde(default)]
    pub has_files: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookFile {
    pub path: String,
    #[serde(default)]
    pub match_provenance: MatchProvenance,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchProvenance {
    /// The book's ids across providers, e.g. `["hc:1100209", "gr:164914762"]`.
    #[serde(default)]
    pub book_provider_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: i64,
    pub author_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RootFolder {
    pub path: String,
}

/// One Chaptarr book record with its author name and files.
#[derive(Debug, Clone)]
pub struct Record {
    pub book: Book,
    pub author: String,
    pub files: Vec<BookFile>,
}

pub struct Client {
    http: reqwest::Client,
    url: String,
    key: String,
}

impl Client {
    pub fn new(url: &str, key: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            url: url.trim_end_matches('/').into(),
            key: key.into(),
        }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let res = self
            .http
            .get(format!("{}/api/v1/{path}", self.url))
            .header("X-Api-Key", &self.key)
            .send()
            .await
            .with_context(|| format!("Chaptarr GET /api/v1/{path}"))?;
        let res = res
            .error_for_status()
            .with_context(|| format!("Chaptarr GET /api/v1/{path}"))?;
        res.json()
            .await
            .with_context(|| format!("Chaptarr GET /api/v1/{path}: unexpected response"))
    }

    pub async fn root_folders(&self) -> Result<Vec<RootFolder>> {
        self.get("rootfolder").await
    }

    /// Every book record, with its author's name and its files.
    pub async fn records(&self) -> Result<Vec<Record>> {
        let authors: HashMap<i64, String> = self
            .get::<Vec<Author>>("author")
            .await?
            .into_iter()
            .map(|a| (a.id, a.author_name))
            .collect();
        let mut records = Vec::new();
        for book in self.get::<Vec<Book>>("book").await? {
            // `bookfile` needs a book id, so only ask for books that have files.
            let files = if book.has_files {
                self.get(&format!("bookfile?bookId={}", book.id)).await?
            } else {
                Vec::new()
            };
            let author = authors.get(&book.author_id).cloned().unwrap_or_default();
            records.push(Record {
                book,
                author,
                files,
            });
        }
        Ok(records)
    }
}

/// An ebook and its audiobook. At least one side is present.
#[derive(Debug, Clone)]
pub struct Pair {
    pub ebook: Option<Record>,
    pub audiobook: Option<Record>,
}

/// Pairs ebooks with audiobooks: equal `foreignBookId`, then any overlap in the
/// files' `bookProviderIds`, then (only between an ebook-only and an audiobook-only
/// group) equal normalized title and author. Of duplicate records, the one with
/// files wins, then the newest.
pub fn pair(records: Vec<Record>) -> Vec<Pair> {
    let mut by_id: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    for r in records {
        if r.book.media_type != MediaType::Other {
            by_id
                .entry(r.book.foreign_book_id.clone())
                .or_default()
                .push(r);
        }
    }
    let mut groups: Vec<Vec<Record>> = by_id.into_values().collect();
    merge_where(&mut groups, |a, b| {
        !provider_ids(a).is_disjoint(&provider_ids(b))
    });
    merge_where(&mut groups, |a, b| {
        let (fa, fb) = (formats(a), formats(b));
        fa.len() == 1 && fb.len() == 1 && fa != fb && title_key(&a[0]) == title_key(&b[0])
    });
    groups
        .into_iter()
        .map(|g| Pair {
            ebook: best(&g, MediaType::Ebook),
            audiobook: best(&g, MediaType::Audiobook),
        })
        .collect()
}

/// Merges groups until no two satisfy `same`.
fn merge_where(groups: &mut Vec<Vec<Record>>, same: impl Fn(&[Record], &[Record]) -> bool) {
    'outer: loop {
        for i in 0..groups.len() {
            for j in i + 1..groups.len() {
                if same(&groups[i], &groups[j]) {
                    let g = groups.remove(j);
                    groups[i].extend(g);
                    continue 'outer;
                }
            }
        }
        return;
    }
}

fn provider_ids(group: &[Record]) -> HashSet<&str> {
    group
        .iter()
        .flat_map(|r| {
            let files = r
                .files
                .iter()
                .flat_map(|f| &f.match_provenance.book_provider_ids);
            files
                .map(String::as_str)
                .chain([r.book.foreign_book_id.as_str()])
        })
        .collect()
}

fn formats(group: &[Record]) -> HashSet<MediaType> {
    group.iter().map(|r| r.book.media_type).collect()
}

fn title_key(r: &Record) -> String {
    let norm = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect();
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!("{}|{}", norm(&r.book.title), norm(&r.author))
}

fn best(group: &[Record], media_type: MediaType) -> Option<Record> {
    group
        .iter()
        .filter(|r| r.book.media_type == media_type)
        .max_by_key(|r| (!r.files.is_empty(), &r.book.added, r.book.id))
        .cloned()
}

/// Maps a Chaptarr container path onto our mount: `from` → `to`. Paths outside
/// `from` are returned unchanged.
pub fn map_path(path: &str, from: &str, to: &str) -> String {
    let (from, to) = (from.trim_end_matches('/'), to.trim_end_matches('/'));
    match path.strip_prefix(from) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
        _ => path.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: i64, media: &str, fid: &str, title: &str, files: &[&[&str]]) -> Record {
        Record {
            book: Book {
                id,
                title: title.into(),
                author_id: 1,
                foreign_book_id: fid.into(),
                media_type: serde_json::from_value(media.into()).unwrap(),
                added: format!("2026-12-{:02}T00:00:00Z", id % 28 + 1),
                has_files: !files.is_empty(),
            },
            author: "David Mitchell".into(),
            files: files
                .iter()
                .map(|ids| BookFile {
                    path: format!("/f/{id}"),
                    match_provenance: MatchProvenance {
                        book_provider_ids: ids.iter().map(|s| s.to_string()).collect(),
                    },
                })
                .collect(),
        }
    }

    fn ids(pairs: &[Pair]) -> Vec<(Option<i64>, Option<i64>)> {
        let id = |r: &Option<Record>| r.as_ref().map(|r| r.book.id);
        let mut v: Vec<_> = pairs
            .iter()
            .map(|p| (id(&p.ebook), id(&p.audiobook)))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn pairs_on_foreign_book_id() {
        let p = pair(vec![
            rec(1, "audiobook", "hc:1", "Unruly", &[]),
            rec(2, "ebook", "hc:1", "Unruly: a history", &[]),
            rec(3, "ebook", "hc:2", "Other", &[]),
        ]);
        assert_eq!(ids(&p), [(Some(2), Some(1)), (Some(3), None)]);
    }

    #[test]
    fn pairs_on_provider_id_overlap() {
        let p = pair(vec![
            rec(
                1,
                "audiobook",
                "gr:9",
                "Unruly (Unabridged)",
                &[&["hc:1", "gr:9"]],
            ),
            rec(2, "ebook", "hc:1", "Unruly", &[]),
        ]);
        assert_eq!(ids(&p), [(Some(2), Some(1))]);
    }

    #[test]
    fn pairs_on_title_and_author_only_across_formats() {
        let p = pair(vec![
            rec(1, "audiobook", "gr:1", "Unruly!", &[]),
            rec(2, "ebook", "hc:2", "unruly", &[]),
            // Same title but both sides are ebooks: not merged.
            rec(3, "ebook", "az:3", "Mythos", &[]),
            rec(4, "ebook", "az:4", "Mythos", &[]),
        ]);
        assert_eq!(
            ids(&p),
            [(Some(2), Some(1)), (Some(3), None), (Some(4), None)]
        );
    }

    #[test]
    fn duplicates_prefer_files_then_newest() {
        let p = pair(vec![
            rec(5, "ebook", "hc:1", "Unruly", &[&["hc:1"]]),
            rec(9, "ebook", "hc:1", "Unruly", &[]),
            rec(7, "ebook", "hc:1", "Unruly", &[&["hc:1"]]),
        ]);
        assert_eq!(ids(&p), [(Some(7), None)]);
    }

    #[test]
    fn ignores_other_media_types() {
        let p = pair(vec![rec(1, "comic", "hc:1", "X", &[])]);
        assert!(p.is_empty());
    }

    #[test]
    fn maps_paths() {
        let from = "/data/media/books";
        let to = "/Volumes/data/media/books/";
        assert_eq!(
            map_path("/data/media/books/ebooks/a.epub", from, to),
            "/Volumes/data/media/books/ebooks/a.epub"
        );
        assert_eq!(
            map_path("/data/media/booksX/a", from, to),
            "/data/media/booksX/a"
        );
        assert_eq!(map_path("/elsewhere/a", from, to), "/elsewhere/a");
        assert_eq!(map_path("/data/a", "", ""), "/data/a");
    }
}
