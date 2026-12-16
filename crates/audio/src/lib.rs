//! Many audio files as one timeline; decoding, voiced regions and chunk picking.

use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: u32 = 16_000;

pub struct Timeline {
    pub files: Vec<PathBuf>,
    /// Global start of each file, plus the total length as the last entry.
    starts_ms: Vec<u64>,
}

impl Timeline {
    /// Files must already be in play order; see [`sort_numeric`]. Probes up to
    /// eight files at a time.
    pub fn open(files: Vec<PathBuf>) -> Result<Self> {
        let durations = probe_each(&files, probe_ms)
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::from_durations(files, &durations))
    }

    pub fn from_durations(files: Vec<PathBuf>, durations_ms: &[u64]) -> Self {
        let mut starts_ms = vec![0];
        for d in durations_ms {
            starts_ms.push(starts_ms.last().unwrap() + d);
        }
        Self { files, starts_ms }
    }

    /// Each file's duration, in play order.
    pub fn durations_ms(&self) -> impl Iterator<Item = u64> + '_ {
        self.starts_ms.windows(2).map(|w| w[1] - w[0])
    }

    pub fn total_ms(&self) -> u64 {
        *self.starts_ms.last().unwrap()
    }

    /// Global time → (file index, offset within that file).
    pub fn locate(&self, global_ms: u64) -> (usize, u64) {
        let i = self.starts_ms[1..]
            .partition_point(|&end| end <= global_ms)
            .min(self.files.len() - 1);
        (i, global_ms - self.starts_ms[i])
    }

    pub fn global(&self, file: usize, offset_ms: u64) -> u64 {
        self.starts_ms[file] + offset_ms
    }

    /// Decode `[start, start + dur)` of the timeline to 16 kHz mono, crossing file
    /// boundaries if needed.
    pub fn decode(&self, start_ms: u64, dur_ms: u64) -> Result<Vec<f32>> {
        let end = (start_ms + dur_ms).min(self.total_ms());
        let mut out = Vec::new();
        let mut t = start_ms;
        while t < end {
            let (i, off) = self.locate(t);
            let take = (self.starts_ms[i + 1] - t).min(end - t);
            out.extend(decode_file(&self.files[i], off, take)?);
            t += take;
        }
        Ok(out)
    }
}

/// Sort paths so "Book (2).mp3" comes before "Book (10).mp3".
pub fn sort_numeric<P: AsRef<Path>>(paths: &mut [P]) {
    paths.sort_by(|a, b| natural_cmp(&a.as_ref().to_string_lossy(), &b.as_ref().to_string_lossy()));
}

/// The file's container-level tags (`album`, `artist`, ...), keys lowercased.
pub fn probe_tags(path: &Path) -> Result<HashMap<String, String>> {
    Ok(tags_of(&ffprobe(
        path,
        "format_tags",
        "default=noprint_wrappers=1",
    )?))
}

/// ffprobe's `TAG:key=value` lines; a line without `TAG:` goes on the last value (a
/// description's later lines).
fn tags_of(out: &str) -> HashMap<String, String> {
    let mut tags: Vec<(String, String)> = Vec::new();
    for l in out.lines() {
        match (
            l.strip_prefix("TAG:").and_then(|t| t.split_once('=')),
            tags.last_mut(),
        ) {
            (Some((k, v)), _) => tags.push((k.to_lowercase(), v.to_string())),
            (None, Some((_, v))) => {
                v.push('\n');
                v.push_str(l);
            }
            (None, None) => {}
        }
    }
    tags.into_iter()
        .map(|(k, v)| (k, v.trim().to_string()))
        .collect()
}

/// `probe` on each file, up to eight files at a time; the results in the files' order.
pub fn probe_each<P: AsRef<Path> + Sync, T: Send>(
    files: &[P],
    probe: impl Fn(&Path) -> T + Sync,
) -> Vec<T> {
    let per_thread = files.len().div_ceil(8).max(1);
    let probe = &probe;
    std::thread::scope(|s| {
        let probes: Vec<_> = files
            .chunks(per_thread)
            .map(|c| s.spawn(move || c.iter().map(|f| probe(f.as_ref())).collect::<Vec<_>>()))
            .collect();
        probes
            .into_iter()
            .flat_map(|p| p.join().expect("a probe thread only runs ffprobe"))
            .collect()
    })
}

/// The file's embedded chapters (M4B, some MP3s) in order: start in ms and title, `""` for
/// an untitled one. Empty for a file without chapters.
pub fn probe_chapters(path: &Path) -> Result<Vec<(u64, String)>> {
    Ok(ffprobe(
        path,
        "chapter=start_time:chapter_tags=title",
        "compact=p=0:nk=1",
    )?
    .lines()
    .filter_map(|l| {
        let (start, title) = l.split_once('|').unwrap_or((l, ""));
        let secs: f64 = start.trim().parse().ok()?;
        // The compact format escapes `\` and `|` with a backslash, and line breaks as `\n`
        // and the like: a space in a title.
        let mut chars = title.trim().chars();
        let mut name = String::new();
        while let Some(c) = chars.next() {
            name.push(match c {
                '\\' => match chars.next() {
                    Some('n' | 'r' | 't' | 'b' | 'f') => ' ',
                    e => e.unwrap_or(c),
                },
                c => c,
            });
        }
        Some(((secs * 1000.0) as u64, name))
    })
    .collect())
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(|c| c.is_ascii_digit()) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (na, nb) = (num(&mut a), num(&mut b));
                let ord = na.len().cmp(&nb.len()).then(na.cmp(&nb));
                if ord.is_ne() {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

// shortcut: shells out to ffprobe/ffmpeg; move to symphonia (or ffmpeg bindings) for the server.
fn probe_ms(path: &Path) -> Result<u64> {
    let secs: f64 = ffprobe(path, "format=duration", "csv=p=0")?
        .trim()
        .parse()?;
    Ok((secs * 1000.0) as u64)
}

/// ffprobe's output for `-show_entries <entries> -of <format>`.
fn ffprobe(path: &Path, entries: &str, format: &str) -> Result<String> {
    let out = output(
        Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", entries, "-of", format])
            .arg(path),
        LIMIT,
    )
    .with_context(|| format!("running ffprobe on {}", path.display()))?;
    if !out.status.success() {
        bail!("ffprobe failed on {}", path.display());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The index of the file's embedded artwork stream (an attached picture, as M4B and MP3
/// carry), if it has one. Not any video stream: M4B chapter images aren't the cover.
pub fn art_stream(path: &Path) -> Result<Option<usize>> {
    Ok(ffprobe(
        path,
        "stream=index:stream_disposition=attached_pic",
        "csv=p=0",
    )?
    .lines()
    .find_map(|l| l.trim().strip_suffix(",1")?.parse().ok()))
}

/// How long one ffprobe or ffmpeg run may take: a stalled share mustn't hang the scan.
/// Generous, as decoding a long chunk from a slow share takes a while.
const LIMIT: Duration = Duration::from_secs(60);

/// Runs `cmd` to the end, or kills it after `limit`; its output.
fn output(cmd: &mut Command, limit: Duration) -> Result<Output> {
    let mut child = cmd
        // Its own process group: a terminal's Ctrl-C reaches the whole group, and a child
        // killed by it would count against its chunk while the server shuts down.
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Read on threads, so a full pipe can't stall the child.
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        let mut pipe = pipe.expect("piped");
        std::thread::spawn(move || {
            let mut v = Vec::new();
            pipe.read_to_end(&mut v).map(|_| v)
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as _));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() <= limit => {}
            // Killed and reaped either way, so no child outlives the call.
            done => {
                child.kill().ok();
                child.wait().ok();
                done?;
                // An I/O error, so callers can tell it passes from a broken file.
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("timed out after {}s", limit.as_secs_f32()),
                )
                .into());
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let join = |t: std::thread::JoinHandle<std::io::Result<Vec<u8>>>| {
        t.join().expect("pipe reader panicked")
    };
    Ok(Output {
        status,
        stdout: join(stdout)?,
        stderr: join(stderr)?,
    })
}

/// Runs ffmpeg quietly (`-v error -nostdin`) with the arguments `args` adds; its output.
/// The workspace's one ffmpeg runner: the server's cover images use it too.
pub fn ffmpeg(args: impl FnOnce(&mut Command) -> &mut Command) -> Result<Vec<u8>> {
    let out = output(
        args(Command::new("ffmpeg").args(["-v", "error", "-nostdin"])),
        LIMIT,
    )
    .context("running ffmpeg")?;
    if !out.status.success() {
        bail!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

fn decode_file(path: &Path, offset_ms: u64, dur_ms: u64) -> Result<Vec<f32>> {
    let secs = |ms: u64| format!("{:.3}", ms as f64 / 1000.0);
    let out = ffmpeg(|c| {
        c.arg("-ss")
            .arg(secs(offset_ms))
            .arg("-t")
            .arg(secs(dur_ms))
            .arg("-i")
            .arg(path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
    })
    .with_context(|| format!("decoding {}", path.display()))?;
    let (samples, _) = out.as_chunks::<4>();
    Ok(samples.iter().copied().map(f32::from_le_bytes).collect())
}

const FRAME: usize = SAMPLE_RATE as usize / 50; // 20 ms

/// Per-20ms-frame voiced flags from an energy threshold relative to the window's own
/// loudness, so quiet and loud recordings behave the same.
pub fn voiced_frames(samples: &[f32]) -> Vec<bool> {
    let rms: Vec<f32> = samples
        .chunks(FRAME)
        .map(|f| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(f32::total_cmp);
    let loud = sorted.get(sorted.len() * 9 / 10).copied().unwrap_or(0.0);
    let threshold = (loud * 0.1).max(1e-4);
    rms.iter().map(|&r| r > threshold).collect()
}

pub struct Chunk {
    pub start_ms: u64,
    pub samples: Vec<f32>,
}

impl Chunk {
    pub fn dur_ms(&self) -> u64 {
        self.samples.len() as u64 * 1000 / SAMPLE_RATE as u64
    }
}

/// A chunk of about `len_ms` starting near `at_ms`, with both edges moved to the nearest
/// pause so words aren't cut. `None` if the region is mostly silence.
pub fn pick_chunk(tl: &Timeline, at_ms: u64, len_ms: u64) -> Result<Option<Chunk>> {
    const SLACK_MS: u64 = 1500;
    let start = at_ms.min(tl.total_ms().saturating_sub(len_ms + SLACK_MS));
    let window = tl.decode(start, len_ms + SLACK_MS)?;
    let voiced = voiced_frames(&window);
    if voiced.iter().filter(|&&v| v).count() < voiced.len() / 3 {
        return Ok(None);
    }
    let slack_frames = (SLACK_MS / 20) as usize;
    // First silent frame near the start, last silent frame in the final slack.
    let begin = voiced
        .iter()
        .take(slack_frames)
        .position(|&v| !v)
        .unwrap_or(0);
    let tail = voiced.len().saturating_sub(slack_frames);
    let end = (tail..voiced.len())
        .find(|&i| !voiced[i])
        .unwrap_or(voiced.len());
    let (a, b) = (begin * FRAME, (end * FRAME).min(window.len()));
    Ok(Some(Chunk {
        start_ms: start + (begin as u64) * 20,
        samples: window[a..b].to_vec(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_maps_both_ways() {
        let tl =
            Timeline::from_durations(vec!["a".into(), "b".into(), "c".into()], &[1000, 500, 2000]);
        assert_eq!(tl.total_ms(), 3500);
        assert_eq!(tl.locate(0), (0, 0));
        assert_eq!(tl.locate(999), (0, 999));
        assert_eq!(tl.locate(1000), (1, 0));
        assert_eq!(tl.locate(1700), (2, 200));
        assert_eq!(tl.locate(3500), (2, 2000)); // end clamps to last file
        assert_eq!(tl.global(2, 200), 1700);
        assert_eq!(tl.durations_ms().collect::<Vec<_>>(), [1000, 500, 2000]);
    }

    #[test]
    fn numeric_sort() {
        let mut p: Vec<PathBuf> = [
            "L (10).mp3",
            "L (2).mp3",
            "L (1).mp3",
            "L (36).mp3",
            "L (3).mp3",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        sort_numeric(&mut p);
        let names: Vec<_> = p.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "L (1).mp3",
                "L (2).mp3",
                "L (3).mp3",
                "L (10).mp3",
                "L (36).mp3"
            ]
        );
    }

    #[test]
    fn probes_embedded_chapters() {
        let dir = std::env::temp_dir().join(format!("earmark-chapters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (meta, path) = (dir.join("meta.txt"), dir.join("book.m4b"));
        std::fs::write(
            &meta,
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=100\ntitle=Opening\n\
             [CHAPTER]\nTIMEBASE=1/1000\nSTART=100\nEND=200\ntitle=Rats | mice\\\nand men\n\
             [CHAPTER]\nTIMEBASE=1/1000\nSTART=200\nEND=300\n",
        )
        .unwrap();
        let ok = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=8000:cl=mono",
            ])
            .arg("-i")
            .arg(&meta)
            .args(["-map_metadata", "1", "-map_chapters", "1", "-t", "0.3"])
            .args(["-f", "mp4"])
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        assert_eq!(
            probe_chapters(&path).unwrap(),
            [
                (0, "Opening".into()),
                (100, "Rats | mice and men".into()),
                (200, String::new())
            ]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn probes_tags_of_tagged_silence() {
        let path = std::env::temp_dir().join(format!("earmark-tags-{}.m4a", std::process::id()));
        let ok = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=8000:cl=mono",
            ])
            .args(["-t", "0.2", "-metadata", "album=Unruly", "-metadata"])
            .arg("album_artist=David Mitchell")
            .args(["-metadata", "description=One.\n\nTwo."])
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let tags = probe_tags(&path).unwrap();
        assert_eq!(tags.get("album").map(String::as_str), Some("Unruly"));
        assert_eq!(
            tags.get("album_artist").map(String::as_str),
            Some("David Mitchell")
        );
        assert_eq!(
            tags.get("description").map(String::as_str),
            Some("One.\n\nTwo.")
        );
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn kills_a_run_past_its_limit() {
        let start = Instant::now();
        let err = output(Command::new("sleep").arg("10"), Duration::from_millis(100));
        assert!(err.unwrap_err().to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(5));
        let ok = output(Command::new("echo").arg("hi"), LIMIT).unwrap();
        assert_eq!(ok.stdout, b"hi\n");
    }

    #[test]
    fn finds_embedded_art() {
        let dir = std::env::temp_dir().join(format!("earmark-art-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (bare, art) = (dir.join("bare.m4a"), dir.join("art.m4a"));
        let silence = ["-f", "lavfi", "-t", "0.2", "-i", "anullsrc=r=8000:cl=mono"];
        ffmpeg(|c| c.args(silence).arg("-y").arg(&bare)).unwrap();
        ffmpeg(|c| {
            c.args(silence)
                .args(["-f", "lavfi", "-i", "color=c=blue:s=8x8", "-frames:v", "1"])
                .args([
                    "-map",
                    "0",
                    "-map",
                    "1",
                    "-c:v",
                    "png",
                    "-disposition:v",
                    "attached_pic",
                ])
                .arg("-y")
                .arg(&art)
        })
        .unwrap();
        // A plain video stream, like an M4B's chapter images, isn't the cover.
        let video = dir.join("video.mp4");
        ffmpeg(|c| {
            c.args([
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=8x8",
                "-frames:v",
                "1",
                "-y",
            ])
            .arg(&video)
        })
        .unwrap();
        assert_eq!(art_stream(&bare).unwrap(), None);
        assert_eq!(art_stream(&video).unwrap(), None);
        // The muxer puts the picture first.
        assert_eq!(art_stream(&art).unwrap(), Some(0));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn voiced_detects_tone_between_silence() {
        let mut s = vec![0.0f32; 16_000];
        for (i, x) in s[4000..12000].iter_mut().enumerate() {
            *x = (i as f32 * 0.1).sin() * 0.5;
        }
        let v = voiced_frames(&s);
        assert!(!v[0] && !v[49]);
        assert!(v[13..37].iter().all(|&x| x));
    }
}
