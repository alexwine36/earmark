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
    /// Neither the ebook nor the audiobook is downloaded.
    Wanted,
    EbookMissing,
    AudiobookMissing,
    /// Both files exist; not queued for processing.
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

impl LibraryStatus {
    pub fn from_files(has_ebook: bool, has_audiobook: bool) -> Self {
        match (has_ebook, has_audiobook) {
            (true, true) => Self::Imported,
            (true, false) => Self::AudiobookMissing,
            (false, true) => Self::EbookMissing,
            (false, false) => Self::Wanted,
        }
    }
}

/// A book as the library screen shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBook {
    pub id: String,
    pub title: String,
    pub author: String,
    /// Reading position, 0–100.
    pub progress: u8,
    pub status: LibraryStatus,
    /// Share of blocks synced to the audio, 0–100.
    pub sync: u8,
    /// Sync state per chapter, in reading order. Empty until processing starts.
    pub chapters: Vec<State>,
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
}

impl BlockMap {
    /// Share of blocks that have a time (anchored or guessed), 0–100.
    #[must_use]
    pub fn synced_pct(&self) -> u8 {
        let synced = self.blocks.iter().filter(|b| b.start_ms.is_some()).count();
        u8::try_from(100 * synced / self.blocks.len().max(1)).expect("a share is at most 100")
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
}

/// A book's chunk jobs by state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct JobCounts {
    pub queued: u32,
    pub leased: u32,
    pub done: u32,
    pub failed: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_typescript_bindings() {
        let types = specta::Types::default()
            .register::<LibraryBook>()
            .register::<BookDetail>()
            .register::<BlockMap>();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/bindings/src/index.ts"
        );
        specta_typescript::Typescript::default()
            .export_to(path, &types, specta_serde::Format)
            .unwrap();
    }

    #[test]
    fn status_from_files() {
        use LibraryStatus::*;
        assert_eq!(LibraryStatus::from_files(true, true), Imported);
        assert_eq!(LibraryStatus::from_files(true, false), AudiobookMissing);
        assert_eq!(LibraryStatus::from_files(false, true), EbookMissing);
        assert_eq!(LibraryStatus::from_files(false, false), Wanted);
    }

    #[test]
    fn serializes_camel_case() {
        let b = LibraryBook {
            id: "a".into(),
            title: "T".into(),
            author: "A".into(),
            progress: 6,
            status: LibraryStatus::AudiobookMissing,
            sync: 0,
            chapters: vec![State::Guessed],
        };
        assert_eq!(
            serde_json::to_string(&b).unwrap(),
            r#"{"id":"a","title":"T","author":"A","progress":6,"status":"audiobookMissing","sync":0,"chapters":["guessed"]}"#
        );
    }
}
