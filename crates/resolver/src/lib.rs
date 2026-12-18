//! Transcript matches → block ↔ time map.
//!
//! Audio and text move forward together, so the anchors are the longest chain of matches
//! that increase in both time and book offset at a plausible reading speed. Blocks between
//! two close anchors get times by interpolation, allowing for the narrator's pause before
//! each block; anything else is unresolved.

pub use types::{BlockMap, MappedBlock, State};

/// One transcribed chunk: when it starts and where (if anywhere) it matched the book.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub time_ms: u64,
    pub offset: Option<u32>,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct Params {
    pub min_score: f32,
    /// Two anchors further apart than this don't vouch for the blocks between them.
    pub max_gap_ms: u64,
    /// Fastest plausible advance through the text, chars per second, plus fixed slack
    /// for short unnarrated bits (captions, epigraphs).
    pub max_chars_per_sec: f64,
    pub slack_chars: u32,
    /// Faster than any narrator, chars per second: two anchors further apart in the text
    /// than this allows skip text between them (an abridged reading). Unlike
    /// `max_chars_per_sec`, which rejects an anchor, this keeps both: their stretch is
    /// sampled further, and its blocks are marked `skipped`.
    pub max_speech_chars_per_sec: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            min_score: 0.4,
            max_gap_ms: 240_000,
            max_chars_per_sec: 40.0,
            slack_chars: 4000,
            max_speech_chars_per_sec: 25.0,
        }
    }
}

/// Least text beyond what speech covers that counts as a skip, about a sentence. Anchors a
/// dense pass puts seconds apart run over speech pace by tens of chars from match error
/// alone; measured skips (#125) are hundreds of chars or more.
const MIN_SKIP_CHARS: f64 = 200.0;

pub struct Resolution {
    /// (time_ms, global char offset), increasing in both.
    pub anchors: Vec<(u64, u32)>,
    pub states: Vec<State>,
    /// Start time of each block; `None` when unresolved.
    pub times: Vec<Option<u64>>,
    /// (char offset, pause before it plus every pause before that, ms), increasing.
    pauses: Vec<(u32, u64)>,
    max_gap_ms: u64,
    max_speech_chars_per_sec: f64,
}

/// How a book gets sampled: an even first pass, then refinement rounds at the midpoints
/// of the stretches the resolver distrusts, within a total budget of chunks.
#[derive(Debug, Clone)]
pub struct Policy {
    pub spacing_ms: u64,
    pub chunk_ms: u64,
    /// Max chunks per book, first pass and refinement together.
    pub budget: usize,
    pub max_per_round: usize,
    /// Rounds in a row that may find no new anchor before refinement stops. More than one:
    /// a round samples one midpoint per distrusted stretch, and on a hard book a whole
    /// round can miss where bisecting further would hit narration.
    pub patience: u32,
    /// Once synced, keep transcribing the audio between samples (`dense_pass`).
    pub dense: bool,
}

/// How refinement is going: how many rounds in a row found no new anchor, and the anchors
/// to compare the next round with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    /// The last round's; `None` when there's nothing to compare with: before the first
    /// round, or when a round transcribed nothing (its chunks all failed, say while a share
    /// was down), which doesn't count as finding nothing.
    pub anchors: Option<usize>,
    pub stalled: u32,
}

impl Progress {
    /// After a round that left `anchors` anchors.
    #[must_use]
    pub fn after(self, anchors: usize) -> Self {
        let stalled = match self.anchors {
            Some(n) if anchors <= n => self.stalled + 1,
            Some(_) => 0,
            None => self.stalled,
        };
        Self {
            anchors: Some(anchors),
            stalled,
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            spacing_ms: 120_000,
            chunk_ms: 10_000,
            budget: 1000,
            max_per_round: 32,
            patience: 3,
            dense: false,
        }
    }
}

impl Policy {
    #[must_use]
    pub fn first_pass(&self, total_ms: u64) -> Vec<u64> {
        let mut at = spread(0, total_ms, (total_ms / self.spacing_ms).max(1) as usize);
        at.truncate(self.budget);
        at
    }

    /// Where to sample next; empty when the book is done. `sampled` holds every attempt
    /// so far, silent or not; `progress` how refinement has gone, this round included.
    #[must_use]
    pub fn refine(
        &self,
        res: &Resolution,
        sampled: &[u64],
        total_ms: u64,
        progress: Progress,
    ) -> Vec<u64> {
        if progress.stalled >= self.patience {
            return Vec::new();
        }
        let left = self.budget.saturating_sub(sampled.len());
        let min_spacing = (self.chunk_ms * 3).max(30_000);
        res.needs_samples(sampled, total_ms, min_spacing)
            .into_iter()
            .map(|(a, b)| (a + b) / 2)
            .take(left.min(self.max_per_round))
            .collect()
    }

    /// The dense pass of a synced book: chunks tiling the audio not yet sampled (`sampled`
    /// holds every attempt, each `chunk_ms` long), at most `max_per_round`, the ones
    /// furthest from an anchor first, since a time's error grows with its distance from
    /// one. Also the share of the audio sampled, in percent: 100 once nothing is left.
    #[must_use]
    pub fn dense_pass(&self, res: &Resolution, sampled: &[u64], total_ms: u64) -> (Vec<u64>, u8) {
        let len = self.chunk_ms;
        let mut done = sampled.to_vec();
        done.sort_unstable();
        let (mut at, mut from, mut left) = (Vec::new(), 0, 0);
        for t in done.into_iter().chain([total_ms]) {
            let gap = t.saturating_sub(from);
            // Gaps under half a chunk are left: a chunk there would mostly hear audio again.
            let n = (gap + len / 2) / len;
            if n > 0 {
                at.extend((0..n).map(|i| from + gap * i / n));
                left += gap;
            }
            from = from.max(t + len);
        }
        let far = |t: u64| {
            let mid = t + len / 2;
            let k = res.anchors.partition_point(|a| a.0 <= mid);
            let before = k
                .checked_sub(1)
                .map_or(u64::MAX, |k| mid - res.anchors[k].0);
            let after = res.anchors.get(k).map_or(u64::MAX, |a| a.0 - mid);
            before.min(after)
        };
        at.sort_by_key(|&t| std::cmp::Reverse(far(t)));
        at.truncate(self.max_per_round);
        // Rounded down: 100 only once nothing is left.
        let left_pct = (left * 100).div_ceil(total_ms.max(1));
        (at, 100 - u8::try_from(left_pct).unwrap_or(100))
    }
}

/// `n` evenly spaced times in `[from, to)`, centred in their slots.
#[must_use]
pub fn spread(from_ms: u64, to_ms: u64, n: usize) -> Vec<u64> {
    let span = to_ms.saturating_sub(from_ms);
    (0..n as u64)
        .map(|i| from_ms + span * (2 * i + 1) / (2 * n as u64))
        .collect()
}

/// `block_starts`: global char offset of each block plus the total length at the end.
/// `pauses_ms`: the narrator's pause before each block (none past its end, or before an
/// empty block).
pub fn resolve(
    samples: &[Sample],
    block_starts: &[u32],
    pauses_ms: &[u32],
    p: &Params,
) -> Resolution {
    let anchors = chain(samples, p);
    let n_blocks = block_starts.len() - 1;
    let pauses = block_starts
        .windows(2)
        .zip(pauses_ms)
        .filter(|(w, _)| w[1] > w[0])
        .scan(0, |total, (w, &ms)| {
            *total += u64::from(ms);
            Some((w[0], *total))
        })
        .collect();
    let mut r = Resolution {
        anchors,
        states: vec![State::Unresolved; n_blocks],
        times: vec![None; n_blocks],
        pauses,
        max_gap_ms: p.max_gap_ms,
        max_speech_chars_per_sec: p.max_speech_chars_per_sec,
    };
    for b in 0..n_blocks {
        r.place(b, block_starts[b], block_starts[b + 1]);
    }
    r
}

/// Longest chain increasing in time and offset whose steps respect the speed limit.
/// O(n²), fine for the few thousand samples a book needs.
fn chain(samples: &[Sample], p: &Params) -> Vec<(u64, u32)> {
    let mut pts: Vec<(u64, u32)> = samples
        .iter()
        .filter(|s| s.score >= p.min_score)
        .filter_map(|s| Some((s.time_ms, s.offset?)))
        .collect();
    pts.sort_unstable();
    let n = pts.len();
    let mut best = vec![1usize; n];
    let mut prev = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            let (dt, ok) = (pts[i].0 - pts[j].0, pts[i].1 > pts[j].1);
            let limit = p.slack_chars as f64 + p.max_chars_per_sec * dt as f64 / 1000.0;
            if ok && dt > 0 && ((pts[i].1 - pts[j].1) as f64) <= limit && best[j] + 1 > best[i] {
                best[i] = best[j] + 1;
                prev[i] = j;
            }
        }
    }
    let mut out = Vec::new();
    let mut i = (0..n).max_by_key(|&i| best[i]).unwrap_or(usize::MAX);
    while i != usize::MAX {
        out.push(pts[i]);
        i = prev[i];
    }
    out.reverse();
    out
}

impl Resolution {
    /// Chars per ms over the whole anchored span (≈15 chars/s if unknown).
    fn mean_rate(&self) -> f64 {
        match (self.anchors.first(), self.anchors.last()) {
            (Some(a), Some(b)) if b.0 > a.0 => (b.1 - a.1) as f64 / (b.0 - a.0) as f64,
            _ => 0.015,
        }
    }

    /// Whether the narrator skips text between anchors `a` and `b`: it runs faster than
    /// speech by at least `MIN_SKIP_CHARS`.
    fn skips(&self, a: (u64, u32), b: (u64, u32)) -> bool {
        let spoken = self.max_speech_chars_per_sec * (b.0 - a.0) as f64 / 1000.0;
        f64::from(b.1 - a.1) - spoken >= MIN_SKIP_CHARS
    }

    /// Anchors bracketing a value, if both exist and are close enough to trust.
    fn bracket(
        &self,
        key: impl Fn(&(u64, u32)) -> u64,
        v: u64,
    ) -> Option<((u64, u32), (u64, u32))> {
        let k = self.anchors.partition_point(|a| key(a) <= v);
        if k == 0 || k == self.anchors.len() && key(&self.anchors[k - 1]) != v {
            return None;
        }
        let a = self.anchors[k - 1];
        let b = *self.anchors.get(k).unwrap_or(&a);
        (b.0 - a.0 <= self.max_gap_ms).then_some((a, b))
    }

    /// The pauses before chars up to `off`, in ms.
    fn paused_by(&self, off: u32) -> u64 {
        let k = self.pauses.partition_point(|p| p.0 <= off);
        k.checked_sub(1).map_or(0, |k| self.pauses[k].1)
    }

    /// Sets block `b`'s time and state from where it's read, chars `s..e`.
    pub fn place(&mut self, b: usize, s: u32, e: u32) {
        // Anchors are strictly increasing in offset.
        let k = self.anchors.partition_point(|a| a.1 < s);
        let anchored = self.anchors.get(k).filter(|a| a.1 < e).copied();
        let mut time = self.char_to_time(s);
        self.states[b] = if let Some((t, off)) = anchored {
            // First anchored block has no anchor before it; back off at the mean rate.
            let rate = self.mean_rate();
            time.get_or_insert(t.saturating_sub(((off - s) as f64 / rate) as u64));
            State::Anchored
        } else if time.is_some() {
            State::Guessed
        } else {
            State::Unresolved
        };
        self.times[b] = time;
    }

    pub fn char_to_time(&self, off: u32) -> Option<u64> {
        let (a, b) = self.bracket(|a| a.1 as u64, off as u64)?;
        Some(self.between(a, b, off))
    }

    pub fn time_to_char(&self, t: u64) -> Option<u32> {
        let (a, b) = self.bracket(|a| a.0, t)?;
        // The last char `between` puts at or before `t`: it increases from `a` to `b`.
        let (mut lo, mut hi) = (a.1, b.1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.between(a, b, mid) <= t {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        Some(lo)
    }

    /// When char `off` is read, from anchors `a` and `b` around it: the narrator reads at an
    /// even pace and pauses before each block, the pauses taking at most half the time between
    /// the anchors, so close anchors still spread.
    fn between(&self, a: (u64, u32), b: (u64, u32), off: u32) -> u64 {
        if b.1 == a.1 {
            return a.0;
        }
        let span = (b.0 - a.0) as f64;
        let paused = (self.paused_by(b.1) - self.paused_by(a.1)) as f64;
        // With no pause this is NaN or infinite, and `min` makes it 1.
        let scale = (span / 2.0 / paused).min(1.0);
        let before = (self.paused_by(off) - self.paused_by(a.1)) as f64 * scale;
        let reading = span - paused * scale;
        a.0 + ((off - a.1) as f64 / (b.1 - a.1) as f64 * reading + before) as u64
    }

    /// The map for blocks with these ids, in book order. `block_at` maps a char offset to
    /// its block, as `Index::block_at` does.
    #[must_use]
    pub fn block_map(
        &self,
        ids: impl IntoIterator<Item = String>,
        block_at: impl Fn(u32) -> usize,
    ) -> BlockMap {
        // Map times fit u32 ms (49 days); saturate rather than wrap if one ever doesn't.
        let ms = |t: u64| u32::try_from(t).unwrap_or(u32::MAX);
        let index = |b: usize| u32::try_from(b).unwrap_or(u32::MAX);
        // Blocks in a trusted stretch that skips: the one it starts in, which the narrator
        // leaves early, through the last before the next anchor's.
        let mut skipped = vec![false; self.states.len()];
        for w in self.anchors.windows(2) {
            let (a, b) = (w[0], w[1]);
            if b.0 - a.0 <= self.max_gap_ms && self.skips(a, b) {
                let from = block_at(a.1);
                skipped[from..block_at(b.1).max(from + 1)].fill(true);
            }
        }
        BlockMap {
            blocks: ids
                .into_iter()
                .zip(self.states.iter().zip(&self.times).zip(skipped))
                .map(|(id, ((&state, &start_ms), skipped))| {
                    // A guessed block's bound: the trusted anchors around its time.
                    let around = start_ms
                        .filter(|_| state == State::Guessed)
                        .and_then(|t| self.bracket(|a| a.0, t));
                    MappedBlock {
                        id,
                        state,
                        start_ms: start_ms.map(ms),
                        early_ms: around.map(|(a, _)| ms(a.0)),
                        between: around.map(|(a, b)| (index(block_at(a.1)), index(block_at(b.1)))),
                        skipped,
                    }
                })
                .collect(),
            anchors: self
                .anchors
                .iter()
                .map(|&(t, o)| (ms(t), index(block_at(o))))
                .collect(),
        }
    }

    pub fn block_to_time(&self, block: usize) -> Option<u64> {
        self.times.get(block).copied().flatten()
    }

    /// Time ranges worth sampling next, largest first: the biggest not-yet-sampled stretch
    /// inside each untrusted region (before the first anchor, after the last, and between
    /// anchors further apart than `max_gap_ms` or than speech covers in the time between).
    /// Stretches shorter than `min_spacing_ms` count as done, which stops the loop on audio
    /// that isn't in the book.
    pub fn needs_samples(
        &self,
        sampled: &[u64],
        total_ms: u64,
        min_spacing_ms: u64,
    ) -> Vec<(u64, u64)> {
        let mut regions = Vec::new();
        let mut last = (0, 0);
        for (i, &a) in self.anchors.iter().enumerate() {
            if i == 0 || a.0 - last.0 > self.max_gap_ms || self.skips(last, a) {
                regions.push((last.0, a.0));
            }
            last = a;
        }
        regions.push((last.0, total_ms));
        let mut out = Vec::new();
        for (a, b) in regions {
            let mut pts: Vec<u64> = sampled
                .iter()
                .copied()
                .filter(|&t| t > a && t < b)
                .collect();
            pts.extend([a, b]);
            pts.sort_unstable();
            if let Some(w) = pts.windows(2).max_by_key(|w| w[1] - w[0])
                && w[1] - w[0] >= min_spacing_ms
            {
                out.push((w[0], w[1]));
            }
        }
        out.sort_by_key(|&(a, b)| std::cmp::Reverse(b - a));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(time_ms: u64, offset: u32) -> Sample {
        Sample {
            time_ms,
            offset: Some(offset),
            score: 0.9,
        }
    }

    #[test]
    fn chain_rejects_out_of_order_and_too_fast() {
        let p = Params {
            slack_chars: 100,
            ..Params::default()
        };
        let samples = [
            s(0, 0),
            s(10_000, 150),
            s(20_000, 90_000), // jumps far ahead: too fast
            s(30_000, 450),
            s(40_000, 50), // goes backwards
            s(50_000, 750),
            Sample {
                time_ms: 60_000,
                offset: Some(900),
                score: 0.1,
            }, // weak
        ];
        let a = chain(&samples, &p);
        assert_eq!(a, vec![(0, 0), (10_000, 150), (30_000, 450), (50_000, 750)]);
    }

    #[test]
    fn interpolates_between_anchors_and_marks_states() {
        // Blocks of 100 chars; anchors at 15 chars/s in blocks 0 and 3.
        let starts = [0, 100, 200, 300, 400, 500];
        let p = Params {
            max_gap_ms: 30_000,
            ..Params::default()
        };
        let r = resolve(&[s(1_000, 10), s(20_000, 295 + 10)], &starts, &[], &p);
        assert_eq!(
            r.states,
            [
                State::Anchored,
                State::Guessed,
                State::Guessed,
                State::Anchored,
                State::Unresolved
            ]
        );
        // block 1 starts 90 chars after the first anchor: 1000 + 90/295 * 19000
        assert_eq!(
            r.block_to_time(1),
            Some(1_000 + (90.0 / 295.0 * 19_000.0) as u64)
        );
        assert!((100..200).contains(&r.time_to_char(10_000).unwrap()));
        assert_eq!(r.time_to_char(500), None);
        assert_eq!(r.block_to_time(4), None);
        // first block backs off from its anchor at the mean rate
        assert!(r.block_to_time(0).unwrap() < 1_000);
        // A guessed block's bound: from the anchor before it, between blocks 0 and 3.
        let map = r.block_map((0..5).map(|i: u32| i.to_string()), |o| {
            starts.partition_point(|&s| s <= o) - 1
        });
        let b = &map.blocks[2];
        assert_eq!((b.early_ms, b.between), (Some(1_000), Some((0, 3))));
        assert_eq!(
            (map.blocks[3].early_ms, map.blocks[3].between),
            (None, None)
        );
    }

    #[test]
    fn a_pause_before_a_block_moves_the_times_around_it() {
        // Three blocks of 100 chars read in 20 s, with a 4 s pause before the third (a
        // heading): 16 s of reading, so the second block starts at 5.3 s, not 6.7 s, and the
        // third at 14.7 s, not 13.3 s.
        let starts = [0, 100, 200, 300];
        let r = resolve(
            &[s(0, 0), s(20_000, 300)],
            &starts,
            &[0, 0, 4_000],
            &Params::default(),
        );
        assert_eq!(r.times, [Some(0), Some(5_333), Some(14_666)]);
        // Time back to text: the pause belongs to the end of the second block.
        assert_eq!(r.time_to_char(14_666), Some(200));
        assert_eq!(r.time_to_char(12_000), Some(199));
        assert_eq!(r.time_to_char(5_333), Some(100));
        // Anchors 2 s apart: the pause takes at most half the time, 1 s.
        let close = resolve(
            &[s(0, 0), s(2_000, 300)],
            &starts,
            &[0, 0, 4_000],
            &Params::default(),
        );
        assert_eq!(close.block_to_time(2), Some(1_666));
    }

    #[test]
    fn far_apart_anchors_leave_blocks_unresolved_and_ask_for_samples() {
        let starts = [0, 100, 200, 300];
        let p = Params {
            max_gap_ms: 10_000,
            ..Params::default()
        };
        let r = resolve(&[s(5_000, 10), s(65_000, 210)], &starts, &[], &p);
        assert_eq!(
            r.states,
            [State::Anchored, State::Unresolved, State::Anchored]
        );
        let sampled = [5_000, 65_000];
        let need = r.needs_samples(&sampled, 100_000, 4_000);
        assert_eq!(need, vec![(5_000, 65_000), (65_000, 100_000), (0, 5_000)]);
        // Densely sampled gaps stop asking.
        let dense: Vec<u64> = (0..100).map(|i| i * 1_000).collect();
        assert!(r.needs_samples(&dense, 100_000, 4_000).is_empty());
    }

    #[test]
    fn anchors_whose_text_runs_faster_than_speech_ask_for_samples() {
        // Abridged audio: two minutes between anchors cover 5100 chars (42 chars/s), within
        // the chain's speed limit and `max_gap_ms`, but no narrator reads that fast.
        let starts = [0, 1000, 2000, 5000, 6000, 6500, 7000];
        let r = resolve(
            &[s(0, 0), s(120_000, 5100), s(240_000, 6600)],
            &starts,
            &[],
            &Params::default(),
        );
        assert_eq!(r.anchors.len(), 3);
        let sampled = [0, 120_000, 240_000];
        // The skipping stretch asks for a sample; the one read at speech pace (12/s) doesn't.
        assert_eq!(
            r.needs_samples(&sampled, 240_000, 30_000),
            vec![(0, 120_000)]
        );
        // Its blocks are marked skipped, so no one shows where in them the narrator is: the
        // guessed ones, and the anchored one it starts in, which the narrator leaves early.
        let map = r.block_map((0..6).map(|i: u32| i.to_string()), |o| {
            starts.partition_point(|&s| s <= o) - 1
        });
        let skipped: Vec<_> = map.blocks.iter().map(|b| (b.state, b.skipped)).collect();
        assert_eq!(
            skipped,
            [
                (State::Anchored, true),
                (State::Guessed, true),
                (State::Guessed, true),
                (State::Anchored, false),
                (State::Guessed, false),
                (State::Anchored, false),
            ]
        );
        // Two anchors seconds apart, a few chars past speech pace from match error alone,
        // aren't a skip.
        let starts = [0, 1000, 2000];
        let r = resolve(
            &[s(0, 0), s(10_000, 270), s(60_000, 1200)],
            &starts,
            &[],
            &Params::default(),
        );
        let map = r.block_map(["0".into(), "1".into()], |o| {
            starts.partition_point(|&s| s <= o) - 1
        });
        assert!(map.blocks.iter().all(|b| !b.skipped));
        assert!(
            r.needs_samples(&[0, 10_000, 60_000], 60_000, 4_000)
                .is_empty()
        );
        // A skip inside one long paragraph, between two of its anchors, marks it too.
        let starts = [0, 3000, 4000];
        let r = resolve(
            &[s(0, 0), s(30_000, 1500), s(200_000, 3500)],
            &starts,
            &[],
            &Params::default(),
        );
        let map = r.block_map(["0".into(), "1".into()], |o| {
            starts.partition_point(|&s| s <= o) - 1
        });
        let skipped: Vec<_> = map.blocks.iter().map(|b| (b.state, b.skipped)).collect();
        assert_eq!(skipped, [(State::Anchored, true), (State::Anchored, false)]);
    }

    #[test]
    fn spread_is_even() {
        assert_eq!(spread(0, 100, 4), vec![12, 37, 62, 87]);
        assert_eq!(spread(50, 60, 1), vec![55]);
    }

    /// The server's loop: sample, resolve, refine until `refine` comes back empty. Returns
    /// the rounds, the chunks sampled and the blocks resolved.
    fn run(
        policy: &Policy,
        total_ms: u64,
        matches: impl Fn(u64) -> Option<u32>,
    ) -> (usize, usize, usize) {
        let starts: Vec<u32> = (0..=100).map(|b| b * 1000).collect();
        let (mut sampled, mut samples, mut rounds, mut progress) =
            (Vec::new(), Vec::new(), 0, Progress::default());
        let mut resolved = 0;
        let mut next = policy.first_pass(total_ms);
        while !next.is_empty() {
            for at in next {
                sampled.push(at);
                samples.push(Sample {
                    time_ms: at,
                    offset: matches(at),
                    score: 0.9,
                });
            }
            let res = resolve(&samples, &starts, &[], &Params::default());
            progress = progress.after(res.anchors.len());
            next = policy.refine(&res, &sampled, total_ms, progress);
            resolved = res
                .states
                .iter()
                .filter(|&&s| s != State::Unresolved)
                .count();
            rounds += 1;
            assert!(rounds < 1000, "refinement never ends");
        }
        (rounds, sampled.len(), resolved)
    }

    #[test]
    fn refinement_terminates() {
        let p = Policy::default();
        let hour = 3_600_000;
        // Audio that never matches the book: stops on spacing, within budget.
        let (rounds, n, _) = run(&p, hour, |_| None);
        assert!(n <= p.budget && rounds > 1, "{rounds} rounds, {n} chunks");
        // A tight budget caps it.
        let tight = Policy {
            budget: 40,
            ..p.clone()
        };
        assert!(run(&tight, 10 * hour, |_| None).1 <= 40);
        // A book that matches everywhere (15 chars/s) only refines its two ends.
        let (rounds, ..) = run(&p, hour, |t| Some((t / 66) as u32));
        assert!(rounds <= 4, "{rounds}");
        // Ten silent minutes mid-book: refinement stops a few rounds after they stop adding
        // anchors, not after dozens bisecting the silence.
        let silent = 20 * 60_000..30 * 60_000;
        let (rounds, ..) = run(&p, hour, |t| {
            (!silent.contains(&t)).then_some((t / 40) as u32)
        });
        assert!(rounds <= 6, "{rounds}");
    }

    #[test]
    fn a_round_whose_chunks_all_failed_is_not_a_round_without_progress() {
        let first = Progress::default().after(5);
        assert_eq!(first.stalled, 0);
        let stalled = first.after(5);
        assert_eq!(stalled.stalled, 1);
        let all_failed = Progress {
            anchors: None,
            ..stalled
        };
        assert_eq!(all_failed.after(5).stalled, 1);
        assert_eq!(stalled.after(6).stalled, 0, "a new anchor");
    }

    #[test]
    fn stopping_early_costs_a_hard_book_no_sync() {
        let p = Policy::default();
        let endless = Policy {
            patience: u32::MAX,
            ..p.clone()
        };
        for miss_pct in [50, 60, 70] {
            // A hard book: this share of chunks, spread pseudo-randomly, match nothing.
            let matches = |t: u64| {
                let miss = (t / 1000).wrapping_mul(2_654_435_761) % 100 < miss_pct;
                (!miss).then_some((t / 40) as u32)
            };
            let (.., resolved) = run(&p, 3_600_000, matches);
            let (.., without_rule) = run(&endless, 3_600_000, matches);
            eprintln!("{miss_pct}% missed: {resolved} with the rule, {without_rule} without");
            assert!(resolved >= without_rule, "{miss_pct}% missed");
        }
    }

    /// #145: the dense pass starts furthest from an anchor and ends with the audio covered.
    #[test]
    fn the_dense_pass_fills_the_farthest_gaps_first_until_covered() {
        let p = Policy {
            max_per_round: 4,
            ..Policy::default()
        };
        let total = 600_000;
        let mut sampled = p.first_pass(total);
        // Only the first sample matched: the end is furthest from an anchor.
        let res = resolve(&[s(sampled[0], 0)], &[0, 1000], &[], &Params::default());
        let ((mut at, mut pct), mut rounds) = (p.dense_pass(&res, &sampled, total), 0);
        assert_eq!((at.len(), at[0] > 550_000), (4, true), "{at:?}");
        while !at.is_empty() {
            assert!(pct < 100);
            sampled.append(&mut at);
            (at, pct) = p.dense_pass(&res, &sampled, total);
            rounds += 1;
            assert!(rounds < 100, "never covered");
        }
        assert_eq!(pct, 100);
        // Every second of the audio is within a chunk, give or take half of one.
        sampled.sort_unstable();
        let worst = sampled
            .iter()
            .zip(&sampled[1..])
            .map(|(a, b)| b - a)
            .chain([sampled[0], total - sampled.last().unwrap()])
            .max()
            .unwrap();
        assert!(worst < p.chunk_ms * 3 / 2, "{worst}");
    }
}
