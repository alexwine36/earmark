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

/// A book as the library screen shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryBook {
    pub id: String,
    pub title: String,
    pub author: String,
    /// Reading position, 0–100.
    pub progress: u8,
    /// Sync state per chapter, in reading order. Empty until processing starts.
    pub chapters: Vec<State>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_typescript_bindings() {
        let types = specta::Types::default().register::<LibraryBook>();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/bindings/src/index.ts"
        );
        specta_typescript::Typescript::default()
            .export_to(path, &types, specta_serde::Format)
            .unwrap();
    }

    #[test]
    fn serializes_camel_case() {
        let b = LibraryBook {
            id: "a".into(),
            title: "T".into(),
            author: "A".into(),
            progress: 6,
            chapters: vec![State::Guessed],
        };
        assert_eq!(
            serde_json::to_string(&b).unwrap(),
            r#"{"id":"a","title":"T","author":"A","progress":6,"chapters":["guessed"]}"#
        );
    }
}
