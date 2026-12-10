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

/// Where a text block starts in the audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlockTime {
    pub block_id: u32,
    pub state: State,
    // u32 so it maps to a TS `number` (49 days of audio is plenty).
    pub start_ms: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_typescript_bindings() {
        let types = specta::Types::default().register::<BlockTime>();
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
        let t = BlockTime {
            block_id: 7,
            state: State::Guessed,
            start_ms: 1500,
        };
        assert_eq!(
            serde_json::to_string(&t).unwrap(),
            r#"{"blockId":7,"state":"guessed","startMs":1500}"#
        );
    }
}
