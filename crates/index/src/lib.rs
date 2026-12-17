//! Character-trigram index over the book's normalized text.
//!
//! Blocks are concatenated (space separated) into one string; offsets are char positions
//! in it. A query votes on alignment diagonals (book_pos − query_pos); the densest
//! diagonal window is where the query sits in the book, which tolerates ASR typos and
//! small insertions or deletions.
//!
//! shortcut: built in memory each run (≈1 s for a long book); persist per book once a
//! server keeps it around.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub struct Index {
    /// Global char offset where each block starts, plus the total length at the end.
    block_starts: Vec<u32>,
    postings: HashMap<u64, Vec<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub block: usize,
    /// Global char offset where the query starts in the book.
    pub offset: u32,
    /// Fraction of the query's trigrams found on that diagonal, 0..=1.
    pub score: f32,
}

/// The block holding char `offset`, given where each block starts plus the total length.
#[must_use]
pub fn block_at(starts: &[u32], offset: u32) -> usize {
    starts
        .partition_point(|&s| s <= offset)
        .saturating_sub(1)
        .min(starts.len().saturating_sub(2))
}

fn key(c: &[char]) -> u64 {
    (c[0] as u64) << 42 | (c[1] as u64) << 21 | c[2] as u64
}

impl Index {
    pub fn from_book(book: &text::Book) -> Self {
        Self::new(book.blocks.iter().map(|b| b.norm.as_str()))
    }

    /// `blocks` must already be normalized ([`text::normalize`]); see [`Index::from_book`].
    pub fn new<'a>(blocks: impl IntoIterator<Item = &'a str>) -> Self {
        let mut text = Vec::new();
        let mut block_starts = Vec::new();
        for b in blocks {
            block_starts.push(text.len() as u32);
            text.extend(b.chars());
            text.push(' ');
        }
        block_starts.push(text.len() as u32);
        let mut postings: HashMap<u64, Vec<u32>> = HashMap::new();
        for (i, w) in text.windows(3).enumerate() {
            postings.entry(key(w)).or_default().push(i as u32);
        }
        Self {
            block_starts,
            postings,
        }
    }

    pub fn block_starts(&self) -> &[u32] {
        &self.block_starts
    }

    pub fn block_at(&self, offset: u32) -> usize {
        block_at(&self.block_starts, offset)
    }

    /// Best `k` non-overlapping places the query (raw transcript text) matches, best first.
    pub fn search(&self, query: &str, k: usize) -> Vec<Hit> {
        let q: Vec<char> = text::normalize(query).0.chars().collect();
        if q.len() < 3 {
            return vec![];
        }
        // Very common trigrams ("the") cost a lot and say little.
        let max_df = (self.block_starts.last().copied().unwrap_or(0) as usize / 500).max(50);
        let mut diags: Vec<i64> = Vec::new();
        let mut used = 0usize;
        for (qi, w) in q.windows(3).enumerate() {
            match self.postings.get(&key(w)) {
                Some(p) if p.len() > max_df => {}
                Some(p) => {
                    used += 1;
                    diags.extend(p.iter().map(|&b| b as i64 - qi as i64));
                }
                None => used += 1,
            }
        }
        if diags.is_empty() {
            return vec![];
        }
        diags.sort_unstable();
        let width = (q.len() as i64 / 8).max(8);
        // Count per window start via two pointers.
        let mut windows: Vec<(usize, usize, usize)> = Vec::new(); // (count, first, last)
        let mut j = 0;
        for i in 0..diags.len() {
            while diags[j] < diags[i] - width {
                j += 1;
            }
            windows.push((i - j + 1, j, i));
        }
        windows.sort_unstable_by_key(|w| std::cmp::Reverse(w.0));
        let mut hits: Vec<Hit> = Vec::new();
        for (count, first, last) in windows {
            if hits.len() == k {
                break;
            }
            let offset = diags[(first + last) / 2].max(0) as u32;
            if hits
                .iter()
                .any(|h| h.offset.abs_diff(offset) < q.len() as u32)
            {
                continue;
            }
            hits.push(Hit {
                block: self.block_at(offset),
                offset,
                score: (count as f32 / used as f32).min(1.0),
            });
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Vec<&'static str> {
        vec![
            "chapter one",
            "it was a bright cold day in april and the clocks were striking thirteen",
            "winston smith his chin nuzzled into his breast in an effort to escape the vile wind",
            "slipped quickly through the glass doors of victory mansions",
        ]
    }

    #[test]
    fn finds_exact_and_noisy_queries() {
        let idx = Index::new(book());
        let h = idx.search("the clocks were striking thirteen", 3)[0];
        assert_eq!(h.block, 1);
        assert!(h.score > 0.9);
        // Raw transcript text: search normalizes it (case, punctuation, numbers).
        let raw = idx.search("The clocks were striking 13!", 1)[0];
        assert_eq!((raw.block, raw.offset), (h.block, h.offset));
        // ASR-ish errors: dropped and substituted words.
        let h = idx.search(
            "winston smith his chin nuzzled in to his chest in an effort to escape",
            3,
        )[0];
        assert_eq!(h.block, 2);
        assert!(h.score > 0.5, "{h:?}");
        let start = idx.block_starts()[2];
        assert!(h.offset >= start && h.offset < start + 5, "{h:?}");
    }

    #[test]
    fn unrelated_query_scores_low() {
        let idx = Index::new(book());
        let hits = idx.search("quantum chromodynamics lattice simulation", 3);
        assert!(hits.iter().all(|h| h.score < 0.3), "{hits:?}");
    }

    #[test]
    fn block_at_edges() {
        let idx = Index::new(book());
        assert_eq!(idx.block_at(0), 0);
        assert_eq!(idx.block_at(idx.block_starts()[1]), 1);
        assert_eq!(idx.block_at(u32::MAX), 3);
    }
}
