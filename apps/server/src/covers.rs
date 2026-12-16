//! Covers from the files: the EPUB's declared cover, else the audiobook's embedded art,
//! resized for the library, the book page and the player, with the tint taken from the
//! same image. Looked for after the scan matches books, once per book and again only when
//! its files change; the images live under `DATA_DIR/covers/<book id>/`.

use std::{
    collections::HashSet,
    f32::consts::PI,
    path::Path,
    sync::{PoisonError, atomic::Ordering},
};

use anyhow::{Result, ensure};
use axum::{
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use library::Book;
use types::{CoverSize, Tint};

use crate::{ApiError, Shared, db, tagged};

/// Each size and its largest width; the height is capped at twice that. Smaller covers
/// aren't enlarged.
const SIZES: [(CoverSize, u32); 3] = [
    (CoverSize::Grid, 320),
    (CoverSize::Page, 600),
    (CoverSize::Player, 1000),
];

/// The image file of a size, in the book's folder.
const fn file_of(size: CoverSize) -> &'static str {
    match size {
        CoverSize::Grid => "grid.jpg",
        CoverSize::Page => "page.jpg",
        CoverSize::Player => "player.jpg",
    }
}

/// The version clients put in a cover's URL: changes with the files it came from. A hash
/// that stays the same across Rust releases, so a toolchain bump doesn't change every URL.
pub fn version(sig: &str) -> String {
    format!("{:08x}", crc32fast::hash(sig.as_bytes()))
}

/// Renders a file's cover into a folder; `None` when it has none.
type Render = fn(&Path, &Path) -> Result<Option<Tint>>;

/// The tint is taken from the cover scaled down to this many pixels square.
const TINT_PX: u32 = 32;

/// The largest picture ffmpeg decodes (a 30k-pixel-square PNG would take gigabytes).
const MAX_PIXELS: &str = "50000000";

/// Looks for the cover of each book last matched (`AppState::matched`) whose files changed
/// since it was last looked for, or whose images are gone, then deletes the covers of books
/// that are gone. A file with no cover, or a broken one (logged), isn't looked in again
/// until it changes, so it isn't redone every scan. An I/O error or a timeout (a share that
/// dropped, a full disk) keeps the old cover and is tried again next time. Nothing here
/// fails the scan.
pub fn update(state: &Shared) {
    // A pass that panicked leaves nothing the next one doesn't redo.
    let _one_at_a_time = state
        .covering
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    state.cover_waiting.store(false, Ordering::SeqCst);
    // Taken after the lock: an update that waited sees the books a review matched since.
    let books = state.matched();
    let seen = match db::cover_sigs(&state.db()) {
        Ok(s) => s,
        Err(e) => return eprintln!("cover: {e:#}"),
    };
    for (id, b) in books.iter() {
        let (sig, dir) = (sig(b), state.covers.join(id.to_string()));
        if seen.get(id).is_some_and(|(seen, has)| {
            *seen == sig && (!has || SIZES.iter().all(|(s, _)| dir.join(file_of(*s)).is_file()))
        }) {
            continue;
        }
        let tint = match extract(b, &dir) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cover: {:?}: {e:#}; trying again next time", b.title);
                continue;
            }
        };
        if let Err(e) = db::save_cover(&state.db(), *id, &sig, tint) {
            eprintln!("cover: {:?}: {e:#}", b.title);
        }
    }
    // The books stored now: `books` may be stale if a review matched again meanwhile.
    match db::book_ids(&state.db()) {
        Ok(ids) => sweep(&state.covers, &ids),
        Err(e) => eprintln!("cover: {e:#}"),
    }
}

/// The files a book's cover is looked for in, with their sizes and mtimes. Not
/// `db::files_sig`: that one is every file in use, without mtimes.
fn sig(b: &Book) -> String {
    [b.ebook.first(), b.audiobook.first()]
        .into_iter()
        .flatten()
        .map(|f| format!("{}\t{}\t{}", f.size, f.mtime, f.path))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs `update` on a thread, unless one is already waiting to: it reads the books once it
/// runs, so it covers every review before it.
pub fn update_soon(state: &Shared) {
    if !state.cover_waiting.swap(true, Ordering::SeqCst) {
        let s = state.clone();
        std::thread::spawn(move || update(&s));
    }
}

/// Renders the book's cover into `dir` from the first of its files that has one, and
/// returns its tint; with none, empties `dir`. A broken file is logged and skipped. An I/O
/// error or a timeout is returned, with `dir` left as it was.
fn extract(b: &Book, dir: &Path) -> Result<Option<Tint>> {
    let new = dir.with_extension("new");
    let sources: [(_, Render); 2] = [
        (b.ebook.first(), epub_cover),
        (b.audiobook.first(), audio_art),
    ];
    let mut tint = None;
    for (f, render_from) in sources {
        let Some(f) = f else { continue };
        remove(&new)?;
        std::fs::create_dir_all(&new)?;
        match render_from(Path::new(&f.path), &new) {
            Ok(Some(t)) => {
                tint = Some(t);
                break;
            }
            Ok(None) => {}
            Err(e) if e.chain().any(|c| c.is::<std::io::Error>()) => {
                remove(&new).ok();
                return Err(e.context(f.path.clone()));
            }
            Err(e) => eprintln!("cover: {}: {e:#}", f.path),
        }
    }
    // Swapped in whole, so a request never sees half the sizes written.
    remove(dir)?;
    match tint {
        Some(_) => std::fs::rename(&new, dir)?,
        None => remove(&new)?,
    }
    Ok(tint)
}

/// Removes a folder of covers, if it's there.
fn remove(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Renders the audio file's embedded art into `dir`; `None` when it has none.
fn audio_art(file: &Path, dir: &Path) -> Result<Option<Tint>> {
    let Some(i) = audio::art_stream(file)? else {
        return Ok(None);
    };
    render(file, &format!("0:{i}"), dir).map(Some)
}

/// Renders the EPUB's declared cover into `dir`; `None` when it declares none.
fn epub_cover(file: &Path, dir: &Path) -> Result<Option<Tint>> {
    let Some(bytes) = text::read_cover(file)? else {
        return Ok(None);
    };
    // Only pictures go to ffmpeg, which would read anything it's given (an SVG cover isn't).
    if !is_picture(&bytes) {
        return Ok(None);
    }
    let source = dir.join("source");
    std::fs::write(&source, bytes)?;
    let tint = render(&source, "0:v:0", dir);
    if let Err(e) = std::fs::remove_file(&source) {
        eprintln!("cover: {}: {e:#}", source.display());
    }
    tint.map(Some)
}

/// Whether the bytes start like a JPEG, PNG, GIF or WebP.
fn is_picture(b: &[u8]) -> bool {
    [&b"\xFF\xD8\xFF"[..], b"\x89PNG", b"GIF8"]
        .iter()
        .any(|m| b.starts_with(m))
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
}

/// Scales `input`'s picture `stream` (as `0:v:0`) to every size, as JPEGs in `dir`, in one
/// ffmpeg run, and takes its tint. Transparency is flattened onto white.
fn render(input: &Path, stream: &str, dir: &Path) -> Result<Tint> {
    let n = SIZES.len();
    // Alpha over white: inverted, premultiplied (transparent goes to 0) and inverted back.
    let mut graph = format!(
        "[{stream}]format=rgba,negate,premultiply=inplace=1,negate,format=rgb24,split={}",
        n + 1
    );
    for i in 0..=n {
        graph += &format!("[s{i}]");
    }
    for (i, (_, w)) in SIZES.iter().enumerate() {
        let h = w * 2;
        graph += &format!(
            ";[s{i}]scale='min({w},iw)':'min({h},ih)':force_original_aspect_ratio=decrease[o{i}]"
        );
    }
    graph += &format!(";[s{n}]scale={TINT_PX}:{TINT_PX}[o{n}]");
    let rgb = audio::ffmpeg(|c| {
        c.args(["-max_pixels", MAX_PIXELS])
            .arg("-i")
            .arg(input)
            .args(["-filter_complex", &graph]);
        for (i, (size, _)) in SIZES.iter().enumerate() {
            c.args([
                "-map",
                &format!("[o{i}]"),
                "-frames:v",
                "1",
                "-q:v",
                "3",
                "-y",
            ])
            .arg(dir.join(file_of(*size)));
        }
        c.args(["-map", &format!("[o{n}]"), "-frames:v", "1"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
    })?;
    ensure!(!rgb.is_empty(), "no picture in {}", input.display());
    Ok(tint(&rgb))
}

/// The dominant colour of packed 8-bit sRGB pixels, in OKLCH: the hue where the pixels'
/// chroma piles up most (in 30° bands, each with its neighbours), so a cover of red and
/// blue is red or blue, not a muddy purple; and the mean chroma, so a grey cover with a
/// bright title stays grey.
fn tint(rgb: &[u8]) -> Tint {
    const BANDS: usize = 12;
    // Per band: total chroma and the summed (a, b), whose angle is the band's mean hue.
    let mut bands = [(0f32, 0f32, 0f32); BANDS];
    let (px, _) = rgb.as_chunks::<3>();
    for p in px {
        let (a, b) = oklab_ab(*p);
        let hue = b.atan2(a).rem_euclid(2.0 * PI);
        let i = ((hue / (2.0 * PI) * BANDS as f32) as usize).min(BANDS - 1);
        bands[i].0 += a.hypot(b);
        bands[i].1 += a;
        bands[i].2 += b;
    }
    let around = |i: usize| [BANDS - 1, 0, 1].map(|d| bands[(i + d) % BANDS]);
    let peak = (0..BANDS)
        .max_by(|&x, &y| {
            let sum = |i| around(i).iter().map(|b| b.0).sum::<f32>();
            sum(x).total_cmp(&sum(y))
        })
        .unwrap_or(0);
    let (a, b) = around(peak)
        .iter()
        .fold((0.0, 0.0), |(a, b), x| (a + x.1, b + x.2));
    Tint {
        hue: b.atan2(a).to_degrees().rem_euclid(360.0),
        chroma: bands.iter().map(|b| b.0).sum::<f32>() / px.len().max(1) as f32,
    }
}

/// Oklab's a and b of an 8-bit sRGB colour (Björn Ottosson's matrices).
fn oklab_ab(rgb: [u8; 3]) -> (f32, f32) {
    let [r, g, b] = rgb.map(|c| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// Deletes the covers of books not in `ids` (gone since).
fn sweep(covers: &Path, ids: &HashSet<db::BookId>) {
    let keep: HashSet<String> = ids.iter().map(ToString::to_string).collect();
    let Ok(entries) = std::fs::read_dir(covers) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_name().to_str().is_some_and(|n| keep.contains(n))
            && let Err(err) = remove(&e.path())
        {
            eprintln!("cover: {}: {err:#}", e.path().display());
        }
    }
}

/// `GET /api/books/{id}/cover/{size}`: the cover as a JPEG. Its URL carries the version
/// (`?v=`), so it's cached for good; a changed cover has a new one.
pub async fn cover(
    State(s): State<Shared>,
    UrlPath((id, size)): UrlPath<(db::BookId, CoverSize)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let sig = db::cover(&s.db(), id)
        .map_err(crate::internal)?
        .ok_or_else(crate::not_found)?
        .ok_or((StatusCode::NOT_FOUND, "the book has no cover".into()))?;
    let path = s.covers.join(id.to_string()).join(file_of(size));
    // Missing while a new cover is swapped in, or if it was lost (the next update
    // renders it again).
    let bytes = match tokio::fs::read(path).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err((StatusCode::NOT_FOUND, "the cover isn't ready".into()));
        }
        r => r.map_err(crate::internal)?,
    };
    tagged(
        &headers,
        &format!("\"{}\"", version(&sig)),
        "private, max-age=31536000, immutable",
        "image/jpeg",
        bytes,
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use tower::ServiceExt;
    use types::LibraryBook;

    use super::*;
    use crate::{
        AppState,
        db::test_book,
        tests::{Lock, write_zip},
    };

    fn near(x: f32, want: f32, by: f32) -> bool {
        (x - want).abs() <= by
    }

    #[test]
    fn tint_is_the_dominant_hue_and_the_mean_chroma() {
        // sRGB red is oklch(0.628 0.2577 29.23).
        let red = tint(&[255, 0, 0].repeat(4));
        assert!(
            near(red.hue, 29.23, 0.05) && near(red.chroma, 0.2577, 0.0005),
            "{red:?}"
        );
        // Mostly blue with some red: blue (264.05), not the purple in between.
        let mix = tint(&[[0, 0, 255], [0, 0, 255], [0, 0, 255], [255, 0, 0]].concat());
        assert!(near(mix.hue, 264.05, 0.05), "{mix:?}");
        // A grey cover with a small bright title stays grey.
        let mut grey = [128u8, 128, 128].repeat(99);
        grey.extend([255, 0, 0]);
        assert!(tint(&grey).chroma < 0.005, "{:?}", tint(&grey));
    }

    #[test]
    fn only_pictures_go_to_ffmpeg() {
        for b in [
            &b"\xFF\xD8\xFF\xE0"[..],
            b"\x89PNG\r\n",
            b"GIF89a",
            b"RIFF\0\0\0\0WEBPVP8",
        ] {
            assert!(is_picture(b), "{b:?}");
        }
        for b in [&b"<svg"[..], b"RIFF\0\0\0\0WAVE", b""] {
            assert!(!is_picture(b), "{b:?}");
        }
    }

    #[tokio::test]
    async fn covers_come_from_the_files_once() {
        let dir = std::env::temp_dir().join(format!("earmark-covers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |name: &str| dir.join(name).to_str().unwrap().to_string();
        let image = |name: &str, color: &str| {
            audio::ffmpeg(|c| {
                c.args([
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=c={color}:s=60x90,format=rgba"),
                ])
                .args(["-frames:v", "1", "-y"])
                .arg(p(name))
            })
            .unwrap();
            std::fs::read(p(name)).unwrap()
        };
        let epub = |name: &str, cover: Option<&[u8]>| {
            let meta = if cover.is_some() {
                r#"<meta name="cover" content="c"/>"#
            } else {
                ""
            };
            let opf = format!(
                r#"<package><metadata>{meta}</metadata><manifest><item id="c" href="c.png"/></manifest></package>"#
            );
            let mut files: Vec<(&str, &[u8])> = vec![
                (
                    "META-INF/container.xml",
                    br#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#,
                ),
                ("content.opf", opf.as_bytes()),
            ];
            files.extend(cover.map(|c| ("c.png", c)));
            write_zip(Path::new(&p(name)), &files);
        };
        let red = image("red.png", "red");
        image("blue.png", "blue");
        let clear = image("clear.png", "red@0");
        epub("red.epub", Some(&red));
        epub("clear.epub", Some(&clear));
        epub("bare.epub", None);
        for m4a in ["a.m4a", "b.m4a"] {
            audio::ffmpeg(|c| {
                c.args(["-f", "lavfi", "-t", "0.1", "-i", "anullsrc=r=8000:cl=mono"])
                    .arg("-i")
                    .arg(p("blue.png"))
                    .args(["-map", "0", "-map", "1", "-c:v", "png"])
                    .args(["-disposition:v", "attached_pic", "-y"])
                    .arg(p(m4a))
            })
            .unwrap();
        }
        let mut books = [
            // Both have a cover: the ebook's wins.
            test_book("both", &[&p("red.epub")], &[&p("a.m4a")]),
            // No declared cover: the audiobook's art.
            test_book("art", &[&p("bare.epub")], &[&p("b.m4a")]),
            test_book("none", &[&p("bare.epub2")], &[]),
            // Not an EPUB: not read again until it changes.
            test_book("broken", &[&p("broken.epub")], &[]),
            // Transparent: on white, not black.
            test_book("clear", &[&p("clear.epub")], &[]),
            // The EPUB fails, the audio's art renders.
            test_book("broken art", &[&p("broken2.epub")], &[&p("c.m4a")]),
        ];
        // Each book its own files, as a scan finds them: a book with no file of its own is
        // a new book at every scan.
        std::fs::write(p("broken.epub"), "not a zip").unwrap();
        std::fs::copy(p("broken.epub"), p("broken2.epub")).unwrap();
        std::fs::copy(p("b.m4a"), p("c.m4a")).unwrap();
        std::fs::copy(p("bare.epub"), p("bare.epub2")).unwrap();
        let state = AppState::new(
            db::open(Path::new(":memory:")).unwrap(),
            dir.join("covers"),
            crate::auth::Config::off(),
        );
        // As a scan or review stores what it matched.
        let store = |books: &[Book]| {
            let ids = db::replace_library(&mut state.db(), books).unwrap();
            state.set_matched(ids.clone(), books.to_vec());
            ids
        };
        let ids = store(&books);
        let library = || -> Vec<LibraryBook> {
            let mut l = db::library(&state.db(), db::FIRST_ADMIN).unwrap();
            l.sort_by(|a, b| a.id.cmp(&b.id));
            l
        };
        update(&state);
        let found: Vec<_> = library()
            .into_iter()
            .map(|b| (b.cover.is_some(), b.tint))
            .collect();
        let hue = |i: usize| found[i].1.unwrap().hue;
        assert!(near(hue(0), 29.2, 2.0), "red, from the EPUB: {found:?}");
        assert!(near(hue(1), 264.1, 2.0), "blue, from the M4A: {found:?}");
        assert_eq!(found[2], (false, None));
        assert_eq!(found[3], (false, None));
        assert!(near(hue(5), 264.1, 2.0), "blue, from the M4A: {found:?}");
        let clear = state.covers.join(ids[4].to_string()).join("grid.jpg");
        let px = audio::ffmpeg(|c| {
            c.arg("-i").arg(&clear).args([
                "-vf",
                "scale=1:1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-",
            ])
        })
        .unwrap();
        assert!(px[0] > 240, "white, not {px:?}");
        assert!(found[4].1.unwrap().chroma < 0.01, "{found:?}");

        let grid = state.covers.join(ids[0].to_string()).join("grid.jpg");
        assert!(grid.exists());
        let app = crate::router(state.clone());
        let get = |uri: String| {
            let app = app.clone();
            async move {
                let res = app
                    .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                (
                    res.status(),
                    res.headers().get(header::CONTENT_TYPE).cloned(),
                )
            }
        };
        let (status, mime) = get(format!("/api/books/{}/cover/player", ids[0])).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(mime.unwrap(), "image/jpeg");
        assert_eq!(
            get(format!("/api/books/{}/cover/grid", ids[2])).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            get(format!("/api/books/{}/cover/huge", ids[0])).await.0,
            StatusCode::BAD_REQUEST
        );

        // Unchanged files: not looked at again. A render swaps in a new folder, so a file
        // left in the old one shows it wasn't rendered again.
        let mark = |i: usize| state.covers.join(ids[i].to_string()).join("mark");
        for i in [0, 5] {
            std::fs::write(mark(i), "").unwrap();
        }
        let before = library();
        update(&state);
        assert!(mark(0).exists() && mark(5).exists());
        // An image lost: rendered again, same version.
        std::fs::remove_file(&grid).unwrap();
        update(&state);
        assert!(grid.exists() && !mark(0).exists());
        assert_eq!(library(), before);
        // The EPUB changed but can't be read (a share that dropped): the cover and its version
        // stay, and it's tried again next time.
        books[0].ebook[0].mtime = 2;
        store(&books);
        let lock = Lock::new(Path::new(&p("red.epub")), 0o000);
        if lock.locked() {
            update(&state);
            assert!(grid.exists());
            assert_eq!(library(), before);
            drop(lock);
            update(&state);
            assert_ne!(library()[0].cover, before[0].cover);
        }
        // The EPUB changed: looked at again, with a new version.
        std::fs::remove_file(&grid).unwrap();
        books[0].ebook[0].mtime = 1;
        store(&books);
        update(&state);
        assert!(grid.exists());
        assert_ne!(library()[0].cover, before[0].cover);
        assert_eq!(library()[1], before[1]);
        // A broken file is read again once it changes.
        std::fs::copy(p("red.epub"), p("broken.epub")).unwrap();
        update(&state);
        assert!(library()[3].tint.is_none());
        books[3].ebook[0].mtime = 1;
        store(&books);
        update(&state);
        assert!(library()[3].tint.is_some());

        // A stale list of books (a review matched again meanwhile) deletes nothing.
        state.set_matched(vec![], vec![]);
        update(&state);
        assert!(state.covers.join(ids[1].to_string()).exists());
        // A book that's gone takes its cover with it.
        let ids = store(&books[..1]);
        update(&state);
        assert!(state.covers.join(ids[0].to_string()).exists());
        assert!(!state.covers.join("2").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
