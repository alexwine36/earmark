use super::*;
use types::{Action, ReviewAction};

/// (path, size) of the files on disk.
type Files<'a> = &'a [(&'a str, u64)];
/// (key, title, authors separated by `;`) of the copies that have metadata.
type Metas<'a> = &'a [(&'a str, &'a str, &'a str)];
/// (name, files, metadata, decisions, the books it makes as `summary` shows them)
type Case<'a> = (&'a str, Files<'a>, Metas<'a>, Vec<Decision>, Vec<String>);

fn scan(files: Files, metas: Metas) -> Vec<Item> {
    let files = files
        .iter()
        .map(|&(path, size)| File {
            path: path.into(),
            size,
            mtime: 0,
            links: Vec::new(),
        })
        .collect();
    let mut items = items(files);
    for &(key, title, authors) in metas {
        let item = items
            .iter_mut()
            .find(|i| i.key == key)
            .unwrap_or_else(|| panic!("no copy {key}"));
        item.meta.title = Some(title.into());
        item.meta.authors = authors
            .split(';')
            .filter(|a| !a.is_empty())
            .map(String::from)
            .collect();
    }
    items
}

/// `title | author | e:<ebook in use> | a:<audiobook in use> | reasons | +unused copies`
fn summary(b: &Book) -> String {
    let used = |f| {
        b.matched
            .sources
            .iter()
            .find(|s| s.in_use && s.format == f)
            .map_or("-", |s| s.key.as_str())
    };
    let unused: Vec<&str> = b
        .matched
        .sources
        .iter()
        .filter(|s| !s.in_use)
        .map(|s| s.key.as_str())
        .collect();
    assert_eq!(
        b.matched.state == MatchState::NeedsReview,
        !b.matched.reasons.is_empty()
    );
    let mut s = format!(
        "{} | {} | e:{} | a:{} | {}",
        b.title,
        b.author,
        used(Format::Ebook),
        used(Format::Audiobook),
        b.matched.reasons.join("; ")
    );
    if !unused.is_empty() {
        s += &format!(" | +{}", unused.join(" +"));
    }
    s
}

const FORSYTH_AUDIO: &str =
    "/b/audiobooks/Mark Forsyth/Mark Forsyth/The Etymologicon/Mark Forsyth - The Etymologicon.m4b";
const FORSYTH_EBOOK: &str = "/b/ebooks/Mark Forsyth/Mark Forsyth/The Elements of Eloquence How to Turn the Perfect English Phrase/Mark Forsyth - The Elements of Eloquence How to Turn the Perfect English Phrase.epub";
const FRANKLIN_LOOSE: &str =
    "/b/audiobooks/Walter Isaacson/Benjamin Franklin_ An American Life.m4b";
const FRANKLIN_NESTED: &str = "/b/audiobooks/Walter Isaacson/Walter Isaacson/Benjamin Franklin An American Life/Walter Isaacson - Benjamin Franklin An American Life.m4b";
const FRANKLIN_EBOOK: &str = "/b/ebooks/Walter Isaacson/Benjamin Franklin_ An American Life.epub";
const LEONARDO_AUDIO: &str = "/b/audiobooks/Walter Isaacson/Walter Isaacson/Leonardo da Vinci";
const LEONARDO_EBOOK: &str = "/b/ebooks/Walter Isaacson/Walter Isaacson/Leonardo da Vinci/Walter Isaacson - Leonardo da Vinci.epub";

/// The user's NAS as Shelfmark lays it out: doubled author folders, loose files beside
/// folders, `_` for `:`, a duplicate audiobook, and two books by one author.
const NAS: Files = &[
    (FORSYTH_AUDIO, 100),
    (FRANKLIN_LOOSE, 200),
    (FRANKLIN_NESTED, 300),
    (
        "/b/audiobooks/Walter Isaacson/Walter Isaacson/Leonardo da Vinci/Walter Isaacson - Leonardo da Vinci (1).mp3",
        10,
    ),
    (
        "/b/audiobooks/Walter Isaacson/Walter Isaacson/Leonardo da Vinci/Walter Isaacson - Leonardo da Vinci (2).mp3",
        10,
    ),
    (
        "/b/audiobooks/Walter Isaacson/Walter Isaacson/Leonardo da Vinci/cover.jpg",
        1,
    ),
    (FORSYTH_EBOOK, 1),
    (FRANKLIN_EBOOK, 1),
    (LEONARDO_EBOOK, 1),
];

const UNRULY: Files = &[
    ("/s/unruly/David-Mitchell-Unruly.epub", 1),
    ("/s/unruly/David Mitchell - Unruly.mp3", 1),
];
const UNRULY_META: Metas = &[
    (
        "/s/unruly/David-Mitchell-Unruly.epub",
        "Unruly",
        "David Mitchell",
    ),
    (
        "/s/unruly",
        "Unruly꞉ The Ridiculous History of England's Kings and Queens",
        "David Mitchell",
    ),
];

const SUPER_EBOOK: &str = "/b/ebooks/Philip E. Tetlock/Superforecasting.epub";
const SUPER_AUDIO: &str =
    "/b/audiobooks/Philip E. Tetlock/Superforecasting_ The Art and Science of Prediction.m4b";
const SUPER: Files = &[(SUPER_EBOOK, 1), (SUPER_AUDIO, 1)];
const SUPER_TITLE: &str = "Superforecasting: The Art and Science of Prediction (Unabridged)";

const CODE_BREAKER: Files = &[("/e/code.epub", 1), ("/a/codebreakers.m4b", 1)];
const CODE_BREAKER_META: Metas = &[
    ("/e/code.epub", "The Code Breaker", "Walter Isaacson"),
    ("/a/codebreakers.m4b", "The Codebreakers", "Walter Isaacson"),
];

fn split(a: &str, b: &str) -> Decision {
    Decision::Split {
        a: a.into(),
        b: b.into(),
    }
}

fn pair(e: &str, a: &str) -> Decision {
    Decision::Pair {
        ebook: e.into(),
        audiobook: a.into(),
    }
}

fn join(a: &str, b: &str) -> Decision {
    Decision::Join {
        a: a.into(),
        b: b.into(),
    }
}

fn keep(k: &str, over: &[&str]) -> Decision {
    Decision::Keep {
        keep: k.into(),
        over: over.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn matches_every_case() {
    let cases: Vec<Case> = vec![
        (
            "the NAS, names only: duplicates grouped, Etymologicon and Eloquence kept apart",
            NAS,
            &[],
            vec![],
            vec![
                format!(
                    "Benjamin Franklin: An American Life | Walter Isaacson | e:{FRANKLIN_EBOOK} | a:{FRANKLIN_NESTED} | 2 copies of the audiobook | +{FRANKLIN_LOOSE}"
                ),
                format!(
                    "Leonardo da Vinci | Walter Isaacson | e:{LEONARDO_EBOOK} | a:{LEONARDO_AUDIO} | "
                ),
                format!(
                    "The Elements of Eloquence How to Turn the Perfect English Phrase | Mark Forsyth | e:{FORSYTH_EBOOK} | a:- | "
                ),
                format!("The Etymologicon | Mark Forsyth | e:- | a:{FORSYTH_AUDIO} | "),
            ],
        ),
        (
            "the NAS with tags: an M4B beats a bigger MP3 copy, then size",
            &[
                (FRANKLIN_LOOSE, 200),
                (FRANKLIN_NESTED, 300),
                ("/b/audiobooks/Franklin/part 1.mp3", 900),
                (FRANKLIN_EBOOK, 1),
            ],
            &[
                (FRANKLIN_EBOOK, "Benjamin Franklin: An American Life", "Walter Isaacson"),
                (FRANKLIN_LOOSE, "Benjamin Franklin (Unabridged)", "Walter Isaacson"),
                (FRANKLIN_NESTED, "Benjamin Franklin: An American Life", "Isaacson, Walter"),
                ("/b/audiobooks/Franklin", "Benjamin Franklin: An American Life (2003)", "Walter Isaacson"),
            ],
            vec![],
            vec![format!(
                "Benjamin Franklin: An American Life | Walter Isaacson | e:{FRANKLIN_EBOOK} | a:{FRANKLIN_NESTED} | 3 copies of the audiobook | +{FRANKLIN_LOOSE} +/b/audiobooks/Franklin"
            )],
        ),
        (
            "Shelfmark without the doubled author folder, parts named by number",
            &[
                ("/b/ebooks/Neil Gaiman/Norse Mythology/Neil Gaiman - Norse Mythology.epub", 1),
                ("/b/audiobooks/Neil Gaiman/Norse Mythology/01.mp3", 1),
                ("/b/audiobooks/Neil Gaiman/Norse Mythology/02.mp3", 1),
            ],
            &[],
            vec![],
            vec![
                "Norse Mythology | Neil Gaiman | e:/b/ebooks/Neil Gaiman/Norse Mythology/Neil Gaiman - Norse Mythology.epub | a:/b/audiobooks/Neil Gaiman/Norse Mythology | ".into(),
            ],
        ),
        (
            "Shelfmark, an audiobook ripped disc by disc: one copy",
            &[
                ("/b/ebooks/Neil Gaiman/Neil Gaiman/Norse Mythology/Neil Gaiman - Norse Mythology.epub", 1),
                ("/b/audiobooks/Neil Gaiman/Neil Gaiman/Norse Mythology/CD1/01.mp3", 1),
                ("/b/audiobooks/Neil Gaiman/Neil Gaiman/Norse Mythology/CD2/01.mp3", 1),
            ],
            &[],
            vec![],
            vec![
                "Norse Mythology | Neil Gaiman | e:/b/ebooks/Neil Gaiman/Neil Gaiman/Norse Mythology/Neil Gaiman - Norse Mythology.epub | a:/b/audiobooks/Neil Gaiman/Neil Gaiman/Norse Mythology | ".into(),
            ],
        ),
        (
            "ebook and audio alone in one folder, subtitle only on the audio",
            UNRULY,
            UNRULY_META,
            vec![],
            vec!["Unruly | David Mitchell | e:/s/unruly/David-Mitchell-Unruly.epub | a:/s/unruly | ".into()],
        ),
        (
            "a subtitle run on in a folder name pairs with the OPF's colon",
            &[
                ("/b/e/eloquence.epub", 1),
                ("/b/a/Mark Forsyth/The Elements of Eloquence How to Turn the Perfect English Phrase/01.mp3", 1),
                ("/b/a/Mark Forsyth/The Elements of Eloquence How to Turn the Perfect English Phrase/02.mp3", 1),
            ],
            &[(
                "/b/e/eloquence.epub",
                "The Elements of Eloquence: How to Turn the Perfect English Phrase",
                "Mark Forsyth",
            )],
            vec![],
            vec![
                "The Elements of Eloquence: How to Turn the Perfect English Phrase | Mark Forsyth | e:/b/e/eloquence.epub | a:/b/a/Mark Forsyth/The Elements of Eloquence How to Turn the Perfect English Phrase | ".into(),
            ],
        ),
        (
            "an OPF without the subtitle only makes a candidate",
            &[("/b/e/1.epub", 1), ("/b/a/2.m4b", 1)],
            &[
                ("/b/e/1.epub", "The Elements of Eloquence", "Mark Forsyth"),
                (
                    "/b/a/2.m4b",
                    "The Elements of Eloquence How to Turn the Perfect English Phrase",
                    "Mark Forsyth",
                ),
            ],
            vec![],
            vec![
                "The Elements of Eloquence | Mark Forsyth | e:/b/e/1.epub | a:/b/a/2.m4b | titles differ: “The Elements of Eloquence” and “The Elements of Eloquence How to Turn the Perfect English Phrase”".into(),
            ],
        ),
        (
            "close titles need review",
            CODE_BREAKER,
            CODE_BREAKER_META,
            vec![],
            vec![
                "The Code Breaker | Walter Isaacson | e:/e/code.epub | a:/a/codebreakers.m4b | titles differ: “The Code Breaker” and “The Codebreakers”".into(),
            ],
        ),
        (
            "close titles alone in one folder pair",
            &[("/x/code.epub", 1), ("/x/codebreakers.m4b", 1)],
            &[
                ("/x/code.epub", "The Code Breaker", "Walter Isaacson"),
                ("/x/codebreakers.m4b", "The Codebreakers", "Walter Isaacson"),
            ],
            vec![],
            vec!["The Code Breaker | Walter Isaacson | e:/x/code.epub | a:/x/codebreakers.m4b | ".into()],
        ),
        (
            "different subtitles need review",
            &[("/e/brief.epub", 1), ("/a/graphic.m4b", 1)],
            &[
                ("/e/brief.epub", "Sapiens: A Brief History of Humankind", "Yuval Noah Harari"),
                ("/a/graphic.m4b", "Sapiens: A Graphic History", "Yuval Noah Harari"),
            ],
            vec![],
            vec![
                "Sapiens: A Brief History of Humankind | Yuval Noah Harari | e:/e/brief.epub | a:/a/graphic.m4b | titles differ: “Sapiens: A Brief History of Humankind” and “Sapiens: A Graphic History”".into(),
            ],
        ),
        (
            "same title, different authors: two books",
            &[("/e/3.epub", 1), ("/a/4.m4b", 1)],
            &[("/e/3.epub", "Mythos", "Stephen Fry"), ("/a/4.m4b", "Mythos", "Someone Else")],
            vec![],
            vec![
                "Mythos | Stephen Fry | e:/e/3.epub | a:- | ".into(),
                "Mythos | Someone Else | e:- | a:/a/4.m4b | ".into(),
            ],
        ),
        (
            "an unknown author only makes a candidate",
            &[("/lib/Mythos.epub", 1), ("/a/4.m4b", 1)],
            &[("/a/4.m4b", "Mythos (Unabridged)", "Stephen Fry")],
            vec![],
            vec![
                "Mythos | lib | e:/lib/Mythos.epub | a:/a/4.m4b | authors unclear: “lib” and “Stephen Fry”".into(),
            ],
        ),
        (
            "author order and initials, articles, (Unabridged), years and series",
            &[("/e/1.epub", 1), ("/a/2.m4b", 1)],
            &[
                ("/e/1.epub", "The Hobbit", "Tolkien, J. R. R."),
                ("/a/2.m4b", "Hobbit (Middle-earth #1) [2012], Book 1", "J.R.R. Tolkien"),
            ],
            vec![],
            vec!["The Hobbit | Tolkien, J. R. R. | e:/e/1.epub | a:/a/2.m4b | ".into()],
        ),
        (
            "a split wins over a sure pairing",
            UNRULY,
            UNRULY_META,
            vec![split("/s/unruly/David-Mitchell-Unruly.epub", "/s/unruly")],
            vec![
                "Unruly | David Mitchell | e:/s/unruly/David-Mitchell-Unruly.epub | a:- | ".into(),
                "Unruly: The Ridiculous History of England's Kings and Queens | David Mitchell | e:- | a:/s/unruly | ".into(),
            ],
        ),
        (
            "a pairing wins over no match",
            NAS,
            &[],
            vec![pair(FORSYTH_EBOOK, FORSYTH_AUDIO)],
            vec![
                format!(
                    "Benjamin Franklin: An American Life | Walter Isaacson | e:{FRANKLIN_EBOOK} | a:{FRANKLIN_NESTED} | 2 copies of the audiobook | +{FRANKLIN_LOOSE}"
                ),
                format!(
                    "Leonardo da Vinci | Walter Isaacson | e:{LEONARDO_EBOOK} | a:{LEONARDO_AUDIO} | "
                ),
                format!(
                    "The Elements of Eloquence How to Turn the Perfect English Phrase | Mark Forsyth | e:{FORSYTH_EBOOK} | a:{FORSYTH_AUDIO} | "
                ),
            ],
        ),
        (
            "a confirmed candidate is sure",
            CODE_BREAKER,
            CODE_BREAKER_META,
            vec![pair("/e/code.epub", "/a/codebreakers.m4b")],
            vec!["The Code Breaker | Walter Isaacson | e:/e/code.epub | a:/a/codebreakers.m4b | ".into()],
        ),
        (
            "the newest decision about two copies wins",
            CODE_BREAKER,
            CODE_BREAKER_META,
            vec![
                pair("/e/code.epub", "/a/codebreakers.m4b"),
                split("/a/codebreakers.m4b", "/e/code.epub"),
            ],
            vec![
                "The Code Breaker | Walter Isaacson | e:/e/code.epub | a:- | ".into(),
                "The Codebreakers | Walter Isaacson | e:- | a:/a/codebreakers.m4b | ".into(),
            ],
        ),
        (
            "the chosen copy is used and settles the duplicates",
            &[(FRANKLIN_LOOSE, 200), (FRANKLIN_NESTED, 300)],
            &[],
            vec![keep(FRANKLIN_LOOSE, &[FRANKLIN_NESTED])],
            vec![format!(
                "Benjamin Franklin: An American Life | Walter Isaacson | e:- | a:{FRANKLIN_LOOSE} |  | +{FRANKLIN_NESTED}"
            )],
        ),
        (
            "a copy the user didn't see makes it need review again",
            &[(FRANKLIN_LOOSE, 200), (FRANKLIN_NESTED, 300), ("/b/Walter Isaacson - Benjamin Franklin An American Life.m4b", 1)],
            &[],
            vec![keep(FRANKLIN_LOOSE, &[FRANKLIN_NESTED])],
            vec![format!(
                "Benjamin Franklin: An American Life | Walter Isaacson | e:- | a:{FRANKLIN_LOOSE} | 3 copies of the audiobook | +{FRANKLIN_NESTED} +/b/Walter Isaacson - Benjamin Franklin An American Life.m4b"
            )],
        ),
        (
            "a copy split off is its own book",
            &[(FRANKLIN_LOOSE, 200), (FRANKLIN_NESTED, 300)],
            &[],
            vec![split(FRANKLIN_NESTED, FRANKLIN_LOOSE)],
            vec![
                format!("Benjamin Franklin An American Life | Walter Isaacson | e:- | a:{FRANKLIN_NESTED} | "),
                format!("Benjamin Franklin: An American Life | Walter Isaacson | e:- | a:{FRANKLIN_LOOSE} | "),
            ],
        ),
        (
            "Superforecasting: (Unabridged), \"Last, First\", two authors as two names vs one tag",
            SUPER,
            &[
                (SUPER_EBOOK, "Superforecasting", "Tetlock, Philip E.;Gardner, Dan"),
                (SUPER_AUDIO, SUPER_TITLE, "Dan Gardner, Philip Tetlock"),
            ],
            vec![],
            vec![format!(
                "Superforecasting | Tetlock, Philip E., Gardner, Dan | e:{SUPER_EBOOK} | a:{SUPER_AUDIO} | "
            )],
        ),
        (
            "same short title, different authors: the right author's audiobook wins, the other stays apart",
            &[(SUPER_EBOOK, 1), (SUPER_AUDIO, 1), ("/b/audiobooks/Other/Superforecasting.m4b", 1)],
            &[
                (SUPER_EBOOK, "Superforecasting", "Philip E. Tetlock"),
                (SUPER_AUDIO, SUPER_TITLE, "Philip E. Tetlock"),
                ("/b/audiobooks/Other/Superforecasting.m4b", "Superforecasting: A Novel", "Jane Doe"),
            ],
            vec![],
            vec![
                format!("Superforecasting | Philip E. Tetlock | e:{SUPER_EBOOK} | a:{SUPER_AUDIO} | "),
                "Superforecasting: A Novel | Jane Doe | e:- | a:/b/audiobooks/Other/Superforecasting.m4b | ".into(),
            ],
        ),
        (
            "same short title, different authors, titles not the same: never paired",
            &[("/e/1.epub", 1), ("/a/2.m4b", 1)],
            &[
                ("/e/1.epub", "Wonder", "R. J. Palacio"),
                ("/a/2.m4b", "Wonderland", "Jane Doe"),
            ],
            vec![],
            vec![
                "Wonder | R. J. Palacio | e:/e/1.epub | a:- | ".into(),
                "Wonderland | Jane Doe | e:- | a:/a/2.m4b | ".into(),
            ],
        ),
        (
            "joined: two ebooks the matcher keeps apart are one book, until a copy is chosen",
            &[("/e/1.epub", 1), ("/e/2.epub", 1)],
            &[
                ("/e/1.epub", "Wonder", "R. J. Palacio"),
                ("/e/2.epub", "Wonderland", "Jane Doe"),
            ],
            vec![join("/e/2.epub", "/e/1.epub")],
            vec!["Wonder | R. J. Palacio | e:/e/1.epub | a:- | 2 copies of the ebook | +/e/2.epub".into()],
        ),
        (
            "joined, with a copy chosen",
            &[("/e/1.epub", 1), ("/e/2.epub", 1)],
            &[
                ("/e/1.epub", "Wonder", "R. J. Palacio"),
                ("/e/2.epub", "Wonderland", "Jane Doe"),
            ],
            vec![join("/e/1.epub", "/e/2.epub"), keep("/e/2.epub", &["/e/1.epub"])],
            vec!["Wonderland | Jane Doe | e:/e/2.epub | a:- |  | +/e/1.epub".into()],
        ),
        (
            "joins chain: a copy joined to two others makes one book, whatever the scan order",
            &[("/e/1.epub", 1), ("/e/2.epub", 1), ("/e/3.epub", 1)],
            &[
                ("/e/1.epub", "Wonder", "R. J. Palacio"),
                ("/e/2.epub", "Wonderland", "Jane Doe"),
                ("/e/3.epub", "Dune", "Frank Herbert"),
            ],
            vec![join("/e/1.epub", "/e/3.epub"), join("/e/2.epub", "/e/3.epub")],
            vec!["Wonder | R. J. Palacio | e:/e/1.epub | a:- | 3 copies of the ebook | +/e/2.epub +/e/3.epub".into()],
        ),
        (
            "joined, then split: the newer decision wins",
            &[("/e/1.epub", 1), ("/e/2.epub", 1)],
            &[
                ("/e/1.epub", "Wonder", "R. J. Palacio"),
                ("/e/2.epub", "Wonderland", "Jane Doe"),
            ],
            vec![join("/e/1.epub", "/e/2.epub"), split("/e/2.epub", "/e/1.epub")],
            vec![
                "Wonder | R. J. Palacio | e:/e/1.epub | a:- | ".into(),
                "Wonderland | Jane Doe | e:/e/2.epub | a:- | ".into(),
            ],
        ),
        (
            "decisions about copies that are gone change nothing",
            UNRULY,
            UNRULY_META,
            vec![pair("/gone.epub", "/s/unruly"), split("/s/unruly", "/gone.m4b")],
            vec!["Unruly | David Mitchell | e:/s/unruly/David-Mitchell-Unruly.epub | a:/s/unruly | ".into()],
        ),
    ];
    for (name, files, metas, decisions, want) in cases {
        let got: Vec<String> = match_books(&scan(files, metas), &decisions, &HashSet::new())
            .iter()
            .map(summary)
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn ebooks_sharing_an_identifier_are_copies() {
    let mut found = scan(
        &[("/e/1.epub", 1), ("/e/2.epub", 2)],
        &[
            ("/e/1.epub", "Unruly", "David Mitchell"),
            ("/e/2.epub", "Kings and Queens", "D. Mitchell"),
        ],
    );
    for i in &mut found {
        i.meta.identifiers = vec!["9781405953207".into()];
    }
    let got: Vec<String> = match_books(&found, &[], &HashSet::new())
        .iter()
        .map(summary)
        .collect();
    assert_eq!(
        got,
        ["Kings and Queens | D. Mitchell | e:/e/2.epub | a:- | 2 copies of the ebook | +/e/1.epub"]
    );
    // Calibre numbers books from 1 in every library: a shared number with other authors
    // is two books.
    found[1].meta.authors = vec!["Stephen Fry".into()];
    for i in &mut found {
        i.meta.identifiers = vec!["12".into()];
    }
    assert_eq!(match_books(&found, &[], &HashSet::new()).len(), 2);
}

#[test]
fn books_carry_the_files_in_use_and_every_file_as_keys() {
    let mut found = scan(NAS, &[]);
    let sort = Some("Isaacson, Walter".to_string());
    found
        .iter_mut()
        .find(|i| i.key == FRANKLIN_EBOOK)
        .unwrap()
        .meta
        .author_sort
        .clone_from(&sort);
    let books = match_books(&found, &[], &HashSet::new());
    let franklin = &books[0];
    assert_eq!(franklin.author_sort, sort, "the paired ebook's");
    assert_eq!(franklin.ebook[0].path, FRANKLIN_EBOOK);
    assert_eq!(franklin.audiobook[0].path, FRANKLIN_NESTED);
    assert_eq!(franklin.keys.len(), 3, "the unused copy's file too");
    assert_eq!(franklin.description, None);
    let about = |found: &mut [Item], path: &str, d: &str| {
        let i = found.iter_mut().find(|i| i.files[0].path == path).unwrap();
        i.meta.description = Some(d.into());
    };
    about(&mut found, FRANKLIN_NESTED, "Told aloud.");
    let described = |found: &[Item]| {
        match_books(found, &[], &HashSet::new())
            .remove(0)
            .description
    };
    assert_eq!(
        described(&found).as_deref(),
        Some("Told aloud."),
        "the audiobook's, alone"
    );
    about(&mut found, FRANKLIN_EBOOK, "Written.");
    assert_eq!(
        described(&found).as_deref(),
        Some("Written."),
        "the ebook's first"
    );
    let parts: Vec<&str> = books[1].audiobook.iter().map(|f| f.path.as_str()).collect();
    assert!(parts[0].ends_with("(1).mp3") && parts[1].ends_with("(2).mp3"));
}

#[test]
fn items_group_audio_folders_in_play_order() {
    let found = scan(
        &[
            ("/a/b (10).mp3", 1),
            ("/a/b (2).MP3", 1),
            ("/a/x.m4b", 1),
            ("/a/y.m4b", 1),
            ("/a/c.epub", 1),
            ("/a/notes.txt", 1),
        ],
        &[],
    );
    let got: Vec<(&str, Format, usize)> = found
        .iter()
        .map(|i| (i.key.as_str(), i.format, i.files.len()))
        .collect();
    assert_eq!(
        got,
        [
            ("/a", Format::Audiobook, 2),
            ("/a/c.epub", Format::Ebook, 1),
            ("/a/x.m4b", Format::Audiobook, 1),
            ("/a/y.m4b", Format::Audiobook, 1),
        ]
    );
    assert_eq!(found[0].files[0].path, "/a/b (2).MP3");
}

#[test]
fn items_join_disc_folders_in_disc_order() {
    let found = scan(
        &[
            ("/t/Title/CD2/01.mp3", 1),
            ("/t/Title/CD10/01.mp3", 1),
            ("/t/Title/CD1/02.mp3", 1),
            ("/t/Title/CD1/01.mp3", 1),
            ("/t/Two/Disc 1/01.mp3", 1),
            ("/t/Two/Part_2/01.mp3", 1),
            ("/t/Author/Book A/01.mp3", 1),
            ("/t/Author/Book B/01.mp3", 1),
            // A disc folder beside a book's own audio stays apart.
            ("/t/Own/01.mp3", 1),
            ("/t/Own/CD1/01.mp3", 1),
        ],
        &[],
    );
    let got: Vec<(&str, Vec<&str>)> = found
        .iter()
        .map(|i| {
            (
                i.key.as_str(),
                i.files.iter().map(|f| f.path.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("/t/Author/Book A", vec!["/t/Author/Book A/01.mp3"]),
            ("/t/Author/Book B", vec!["/t/Author/Book B/01.mp3"]),
            ("/t/Own", vec!["/t/Own/01.mp3"]),
            ("/t/Own/CD1", vec!["/t/Own/CD1/01.mp3"]),
            (
                "/t/Title",
                vec![
                    "/t/Title/CD1/01.mp3",
                    "/t/Title/CD1/02.mp3",
                    "/t/Title/CD2/01.mp3",
                    "/t/Title/CD10/01.mp3",
                ]
            ),
            (
                "/t/Two",
                vec!["/t/Two/Disc 1/01.mp3", "/t/Two/Part_2/01.mp3"]
            ),
        ]
    );
}

#[test]
fn decisions_about_a_disc_follow_it_into_its_book() {
    let (e, cd1, cd2) = ("/e/Title.epub", "/a/Title/CD1", "/a/Title/CD2");
    let items = scan(
        &[
            (e, 1),
            ("/a/Title/CD1/01.mp3", 1),
            ("/a/Title/CD2/01.mp3", 1),
        ],
        &[],
    );
    let mut decisions = vec![split(e, cd1), split(cd1, cd2), keep(cd1, &[cd2])];
    assert!(fold_decisions(&mut decisions, &items));
    assert_eq!(decisions, [split(e, "/a/Title")]);
    assert!(!fold_decisions(&mut decisions, &items), "settled");
    // The split still keeps the ebook and the audiobook apart.
    let books = match_books(&items, &decisions, &HashSet::new());
    assert_eq!(books.len(), 2, "{books:?}");
}

#[test]
fn decisions_about_a_hardlink_follow_the_path_kept() {
    let (e, kept, twin) = ("/e/Title.epub", "/a/Title.m4b", "/z/Title.m4b");
    let (dir, dir_twin) = ("/a/Parts", "/z/Parts");
    // The scan kept one path of each file, the other as a link.
    let mut items = scan(&[(e, 1), (kept, 1), ("/a/Parts/01.mp3", 1)], &[]);
    for (key, link) in [(dir, "/z/Parts/01.mp3"), (kept, twin)] {
        let item = items.iter_mut().find(|i| i.key == key).unwrap();
        item.files[0].links = vec![link.into()];
    }
    let mut decisions = vec![pair(e, twin), keep(twin, &[kept]), split(e, dir_twin)];
    assert!(fold_decisions(&mut decisions, &items));
    assert_eq!(decisions, [pair(e, kept), split(e, dir)]);
    assert!(!fold_decisions(&mut decisions, &items), "settled");
    // The links are the book's keys too, so it keeps its id if the path kept goes.
    let books = match_books(&items, &decisions, &HashSet::new());
    assert!(books.iter().any(|b| b.keys.contains(&twin.to_string())));
}

#[test]
fn normalizes_titles() {
    let authors = vec![words("Mark Forsyth")];
    let cases = [
        ("Mark Forsyth - The Etymologicon", "etymologicon", None),
        ("Forsyth Mark - The Etymologicon", "etymologicon", None),
        (
            "Benjamin Franklin_ An American Life",
            "benjamin franklin an american life",
            Some("benjamin franklin"),
        ),
        ("snake_case_name", "snake case name", None),
        ("Unruly꞉ A History", "unruly a history", Some("unruly")),
        ("A Short History (Unabridged) [2017]", "short history", None),
        ("Dune, Book 1", "dune", None),
        ("Don't Panic (Series #3)", "dont panic", None),
    ];
    for (raw, full, short) in cases {
        let f = Forms::of(raw, &authors);
        assert_eq!(
            (f.full.as_str(), f.short.as_deref()),
            (full, short),
            "{raw}"
        );
    }
}

#[test]
fn authors_agree_across_order_and_initials() {
    let agree = |a: &str, b: &str| same_author(&words(a), &words(b));
    assert!(agree("Isaacson, Walter", "Walter Isaacson"));
    assert!(agree("J.R.R. Tolkien", "John Ronald Reuel Tolkien"));
    assert!(agree("Tolkien, J. R. R.", "J.R.R. Tolkien"));
    assert!(agree("David Mitchell", "D. Mitchell"));
    assert!(!agree("Stephen Fry", "Stephen King"));
    assert!(!agree("J. Smith", "K. Smith"));
    assert!(agree("Tetlock, Philip E.", "Philip Tetlock"));
    assert!(agree("Philip E. Tetlock", "Philip E. Tetlock, Dan Gardner"));
    assert!(agree("Philip E. Tetlock", "Philip Tetlock"));
}

#[test]
fn reads_tags() {
    let tags = |kv: &[(&str, &str)]| {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>()
    };
    let m = Meta::from_tags(
        &tags(&[
            ("title", "Chapter 1"),
            ("album", "Good Omens"),
            ("artist", "Terry Pratchett & Neil Gaiman"),
        ]),
        true,
    );
    assert_eq!(m.title.as_deref(), Some("Good Omens"));
    assert_eq!(m.authors, ["Terry Pratchett", "Neil Gaiman"]);
    assert_eq!(m.description, None);
    let about = tags(&[
        ("comment", "Read by the author."),
        ("description", "A story."),
    ]);
    assert_eq!(
        Meta::from_tags(&about, false).description.as_deref(),
        Some("A story.")
    );
    // iTunes: the description cut at 255 characters, the whole of it as the synopsis.
    let itunes = tags(&[("description", "A sto"), ("synopsis", "A story, whole.")]);
    assert_eq!(
        Meta::from_tags(&itunes, false).description.as_deref(),
        Some("A story, whole.")
    );
    let comment = tags(&[("comment", "Read by the author."), ("description", "")]);
    assert_eq!(
        Meta::from_tags(&comment, false).description.as_deref(),
        Some("Read by the author.")
    );
    let unruly = tags(&[("title", "Unruly"), ("album", "")]);
    let m = Meta::from_tags(&unruly, false);
    assert_eq!((m.title.as_deref(), m.authors.len()), (Some("Unruly"), 0));
    // A book in parts: the title tag names a chapter, so the folder's name stands in.
    assert_eq!(Meta::from_tags(&unruly, true).title, None);
    let names = |artist: &str| Meta::from_tags(&tags(&[("artist", artist)]), false).authors;
    assert_eq!(
        names("Philip Tetlock and Dan Gardner"),
        ["Philip Tetlock", "Dan Gardner"]
    );
    assert_eq!(names("Simon and Garfunkel"), ["Simon and Garfunkel"]);
    // Superforecasting's M4B: two names in one tag, split by a comma.
    let m = Meta::from_tags(
        &tags(&[
            ("artist", "Philip Tetlock, Dan Gardner"),
            ("asin", "B00RKO6MS8"),
            ("isbn", ""),
        ]),
        false,
    );
    assert_eq!(m.authors, ["Philip Tetlock", "Dan Gardner"]);
    assert_eq!(m.identifiers, ["B00RKO6MS8"]);
    let m = Meta::from_tags(&tags(&[("artist", "Tetlock, Philip E.")]), false);
    assert_eq!(m.authors, ["Tetlock, Philip E."]);
    let series = |kv: &[(&str, &str)]| {
        let m = Meta::from_tags(&tags(kv), false);
        (m.series, m.series_number, m.narrator)
    };
    let s = |x: &str| Some(x.to_string());
    assert_eq!(
        series(&[
            ("show", "Show"),
            ("series", "Dune"),
            ("part", "9"),
            ("series-part", "2"),
            ("composer", "Scott Brick"),
        ]),
        (s("Dune"), s("2"), s("Scott Brick"))
    );
    assert_eq!(
        series(&[
            ("mvnm", "Dune"),
            ("mvin", "3"),
            ("narrator", "Simon Vance"),
            ("composer", "X")
        ]),
        (s("Dune"), s("3"), s("Simon Vance"))
    );
    assert_eq!(
        series(&[("grouping", "Dune Chronicles #4")]),
        (s("Dune Chronicles"), s("4"), None)
    );
    assert_eq!(series(&[("grouping", "Audiobooks")]), (None, None, None));
    // A rip with the author as composer: no narrator.
    assert_eq!(
        series(&[("artist", "Frank Herbert"), ("composer", "Herbert, Frank")]),
        (None, None, None)
    );
}

#[test]
fn says_why_an_ebook_and_audiobook_are_one_book() {
    let by = |found: &[Item], decisions: &[Decision]| {
        match_books(found, decisions, &HashSet::new())
            .iter()
            .map(|b| b.matched.by)
            .collect::<Vec<_>>()
    };
    let (e, a) = ("/e/1.epub", "/a/2.m4b");
    let mut found = scan(
        &[(e, 1), (a, 1)],
        &[
            (e, "Superforecasting", "Philip E. Tetlock"),
            (a, "Untitled", "Philip E. Tetlock"),
        ],
    );
    assert_eq!(
        by(&found, &[]),
        [None, None],
        "titles differ, no identifier"
    );
    assert_eq!(by(&found, &[pair(e, a)]), [Some(PairedBy::Manual)]);
    // `found` is in key order: the audiobook first.
    found[0].meta.identifiers = vec!["ISBN 978-0-8041-3669-3".into()];
    found[1].meta.identifiers = vec!["urn:isbn:9780804136693".into()];
    assert_eq!(by(&found, &[]), [Some(PairedBy::Identifier)]);
    // An identifier with an unknown author still needs review.
    found[0].meta.authors.clear();
    let books = match_books(&found, &[], &HashSet::new());
    assert_eq!(books.len(), 1);
    assert_eq!(
        books[0].matched.reasons,
        ["authors unclear: “Philip E. Tetlock” and “a”"]
    );
    found[0].meta.authors = vec!["Philip E. Tetlock".into()];
    found[0].meta.title = Some(SUPER_TITLE.into());
    found[0].meta.identifiers.clear();
    assert_eq!(by(&found, &[]), [Some(PairedBy::TitleAndAuthor)]);
    // Confirming a sure pair (which stores a pairing) keeps its reason.
    assert_eq!(by(&found, &[pair(e, a)]), [Some(PairedBy::TitleAndAuthor)]);
}

#[test]
fn keeps_only_isbns_and_asins() {
    assert_eq!(norm_id("ISBN 0-8041-3669-6").as_deref(), Some("0804136696"));
    assert_eq!(
        norm_id("urn:isbn:978-0-8041-3670-9").as_deref(),
        Some("9780804136709")
    );
    assert_eq!(norm_id("B00RKO6MS8").as_deref(), Some("b00rko6ms8"));
    for junk in [
        "0",
        "N/A",
        "12",
        "urn:uuid:2b1a3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
    ] {
        assert_eq!(norm_id(junk), None, "{junk}");
    }
}

/// Superforecasting as its files are tagged, read through `from_tags`: a subtitle, a middle
/// initial and a second author on the audiobook's side only.
#[test]
fn superforecasting_pairs_from_its_tags() {
    let mut found = scan(
        SUPER,
        &[(SUPER_EBOOK, "Superforecasting", "Philip E. Tetlock")],
    );
    let tags: HashMap<String, String> = [
        (
            "title",
            "Superforecasting: The Art and Science of Prediction",
        ),
        (
            "album",
            "Superforecasting: The Art and Science of Prediction",
        ),
        ("artist", "Philip Tetlock, Dan Gardner"),
        ("album_artist", "Philip Tetlock, Dan Gardner"),
        ("composer", "Joel Richards"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    found[0].meta = Meta::from_tags(&tags, false);
    let got: Vec<String> = match_books(&found, &[], &HashSet::new())
        .iter()
        .map(summary)
        .collect();
    assert_eq!(
        got,
        [format!(
            "Superforecasting | Philip E. Tetlock | e:{SUPER_EBOOK} | a:{SUPER_AUDIO} | "
        )]
    );
}

fn source(key: &str, format: Format, in_use: bool) -> Source {
    Source {
        key: key.into(),
        format,
        title: String::new(),
        author: String::new(),
        in_use,
    }
}

#[test]
fn review_actions_become_decisions() {
    let (e, a, dup) = ("/e.epub", "/a.m4b", "/dup.m4b");
    let m = Match {
        state: MatchState::NeedsReview,
        reasons: vec![],
        sources: vec![
            source(e, Format::Ebook, true),
            source(a, Format::Audiobook, true),
            source(dup, Format::Audiobook, false),
        ],
        by: None,
    };
    assert_eq!(Decision::confirm(&m), [pair(e, a), keep(a, &[dup])]);
    // A copy with others of its format leaves them, and the book stays paired.
    assert_eq!(Decision::split(&m, a, &[]), [split(dup, a), pair(e, dup)]);
    assert_eq!(Decision::split(&m, e, &[]), [split(a, e)]);
    assert_eq!(Decision::split(&m, dup, &[]), [split(a, dup), pair(e, a)]);
    assert_eq!(Decision::split(&m, "/nope", &[]), []);
    assert_eq!(Decision::choose(&m, dup), Some(keep(dup, &[a])));
    assert_eq!(Decision::choose(&m, e), None, "no other ebook copy");

    let single = |s| Match {
        sources: vec![s],
        ..Match::default()
    };
    let (eb, au) = (
        single(source(e, Format::Ebook, true)),
        single(source(a, Format::Audiobook, true)),
    );
    assert_eq!(Decision::pair(&au, &eb), Some(pair(e, a)));
    assert_eq!(Decision::pair(&eb, &eb), None);
    assert_eq!(Decision::pair(&m, &eb), None, "already has both formats");
    assert_eq!(Decision::split(&eb, e, &[]), []);

    // Joining: every copy of a format both have is joined, the first book's copies are
    // kept in use, and its ebook and audiobook paired.
    let e2 = single(source("/e2.epub", Format::Ebook, true));
    assert_eq!(Decision::join(&eb, &au), [pair(e, a)]);
    assert_eq!(
        Decision::join(&m, &e2),
        [join(e, "/e2.epub"), keep(e, &["/e2.epub"]), pair(e, a)]
    );
    assert_eq!(
        Decision::join(&e2, &m),
        [
            join("/e2.epub", e),
            keep("/e2.epub", &[e]),
            pair("/e2.epub", a)
        ],
        "the audiobook pairs with the ebook kept"
    );
    let both = Match {
        sources: vec![
            source("/e2.epub", Format::Ebook, true),
            source("/a2.m4b", Format::Audiobook, true),
        ],
        ..Match::default()
    };
    assert_eq!(
        Decision::join(&m, &both),
        [
            join(e, "/e2.epub"),
            keep(e, &["/e2.epub"]),
            join(a, "/a2.m4b"),
            join(dup, "/a2.m4b"),
            keep(a, &[dup, "/a2.m4b"]),
            pair(e, a),
        ]
    );
}

/// Three copies joined into one, the last chosen: taking out the middle one takes out
/// that one, whatever order the paths sort in.
#[test]
fn a_joined_copy_split_off_leaves_alone() {
    let (a, b, c) = ("/e/1.epub", "/e/2.epub", "/e/3.epub");
    let found = scan(
        &[(a, 1), (b, 1), (c, 1)],
        &[
            (a, "Wonder", "R. J. Palacio"),
            (b, "Wonderland", "Jane Doe"),
            (c, "Dune", "Frank Herbert"),
        ],
    );
    let mut decisions = vec![join(a, b), join(a, c), keep(c, &[a, b])];
    let m = match_books(&found, &decisions, &HashSet::new())[0]
        .matched
        .clone();
    let split = Decision::split(&m, b, &decisions);
    record(&mut decisions, split);
    let got: Vec<String> = match_books(&found, &decisions, &HashSet::new())
        .iter()
        .map(summary)
        .collect();
    assert_eq!(
        got,
        [
            format!("Dune | Frank Herbert | e:{c} | a:- |  | +{a}"),
            format!("Wonderland | Jane Doe | e:{b} | a:- | "),
        ]
    );
}

/// `Action::record` on a flat list of decisions.
fn record(decisions: &mut Vec<Decision>, new: Vec<Decision>) {
    let action = |decisions| Action {
        kind: ReviewAction::Join,
        decisions,
    };
    let mut actions = vec![action(std::mem::take(decisions))];
    Action::record(&mut actions, action(new));
    *decisions = Action::decisions(&actions);
}

/// A join, then "Not this book" on the joined copy, then that undone: the split replaced
/// the join, so the two copies are two books again, not joined.
#[test]
fn undoing_a_split_doesnt_bring_back_the_join_it_replaced() {
    let [a, b, ..] = FOUR.map(|(k, ..)| k);
    let found = scan(&[(a, 1), (b, 1)], &FOUR[..2]);
    let mut actions = Vec::new();
    let act = |actions: &mut Vec<Action>, kind, decisions| {
        Action::record(actions, Action { kind, decisions });
    };
    let flat = Action::decisions;
    let join = Decision::join(&match_of(&found, &[], a), &match_of(&found, &[], b));
    act(&mut actions, ReviewAction::Join, join);
    assert_eq!(books_of(&found, &flat(&actions)).len(), 1);
    let split = Decision::split(&match_of(&found, &flat(&actions), b), b, &flat(&actions));
    act(&mut actions, ReviewAction::Split, split);
    actions.pop();
    assert_eq!(books_of(&found, &flat(&actions)).len(), 2);
}

/// The copy in use taken out of a book with another copy of its format: that copy takes
/// over, still paired.
#[test]
fn the_copy_in_use_split_off_leaves_the_book_paired() {
    let (x1, x2, a) = ("/e/1.epub", "/e/2.epub", "/a/wonder.m4b");
    let found = scan(
        &[(x1, 1), (x2, 1), (a, 1)],
        &[
            (x1, "Wonder", "R. J. Palacio"),
            (x2, "Dune", "Frank Herbert"),
            (a, "Wonder", "R. J. Palacio"),
        ],
    );
    let mut decisions = vec![join(x1, x2), keep(x1, &[x2])];
    assert_eq!(books_of(&found, &decisions), [vec![x1, x2, a]]);
    let split = Decision::split(&match_of(&found, &decisions, x1), x1, &decisions);
    record(&mut decisions, split);
    let mut got = books_of(&found, &decisions);
    got.sort();
    assert_eq!(got, [vec![x1], vec![x2, a]]);
}

/// Where each copy ends up: per book, its keys in order.
fn books_of(found: &[Item], decisions: &[Decision]) -> Vec<Vec<String>> {
    match_books(found, decisions, &HashSet::new())
        .iter()
        .map(|b| b.matched.sources.iter().map(|s| s.key.clone()).collect())
        .collect()
}

/// The match of the book holding copy `key`.
fn match_of(found: &[Item], decisions: &[Decision], key: &str) -> Match {
    match_books(found, decisions, &HashSet::new())
        .into_iter()
        .find(|b| b.matched.sources.iter().any(|s| s.key == key))
        .unwrap()
        .matched
}

const FOUR: [(&str, &str, &str); 4] = [
    ("/e/a.epub", "Wonder", "R. J. Palacio"),
    ("/e/b.epub", "Wonderland", "Jane Doe"),
    ("/e/c.epub", "Dune", "Frank Herbert"),
    ("/e/d.epub", "Emma", "Jane Austen"),
];

fn four() -> Vec<Item> {
    let files: Vec<_> = FOUR.iter().map(|(k, ..)| (*k, 1)).collect();
    scan(&files, &FOUR)
}

/// Two joined books merged, then a copy that held the chain together taken out: the
/// copies it held in stay.
#[test]
fn a_copy_split_out_of_a_join_chain_leaves_the_rest_joined() {
    let [a, b, c, d] = FOUR.map(|(k, ..)| k);
    let found = four();
    let mut decisions = vec![join(a, b), join(c, d), join(a, c), keep(a, &[b, c, d])];
    let split = Decision::split(&match_of(&found, &decisions, c), c, &decisions);
    record(&mut decisions, split);
    let mut got = books_of(&found, &decisions);
    got.sort();
    assert_eq!(got, [vec![a, b, d], vec![c]]);
}

/// A book joined into one whose copy the user split from it before: the join wins.
#[test]
fn joining_overrides_an_older_split() {
    let [a, b, c, _] = FOUR.map(|(k, ..)| k);
    let found = scan(&[(a, 1), (b, 1), (c, 1)], &FOUR[..3]);
    let mut decisions = vec![split(a, b)];
    let join_ac = Decision::join(
        &match_of(&found, &decisions, c),
        &match_of(&found, &decisions, a),
    );
    record(&mut decisions, join_ac);
    let join_b = Decision::join(
        &match_of(&found, &decisions, c),
        &match_of(&found, &decisions, b),
    );
    record(&mut decisions, join_b);
    assert_eq!(books_of(&found, &decisions), [vec![c, a, b]]);
}

/// A copy of the same book follows its copy into a join, however the paths sort.
#[test]
fn a_same_book_copy_follows_a_join_in_any_order() {
    for (first, second) in [("/e/2.epub", "/e/3.epub"), ("/e/3.epub", "/e/2.epub")] {
        let dune = "/e/1.epub";
        let found = scan(
            &[(dune, 1), (first, 1), (second, 1)],
            &[
                (dune, "Dune", "Frank Herbert"),
                (first, "Wonder", "R. J. Palacio"),
                (second, "Wonder", "R. J. Palacio"),
            ],
        );
        assert_eq!(books_of(&found, &[join(dune, second)]).len(), 1, "{first}");
    }
}

/// A join into a book the scan paired keeps it paired, though the copy kept in use isn't
/// the one the scan paired.
#[test]
fn joining_into_a_paired_book_keeps_its_pairing() {
    let (e, a, x) = ("/e/wonder.epub", "/a/wonder.m4b", "/e/x.epub");
    let found = scan(
        &[(e, 1), (a, 1), (x, 1)],
        &[
            (e, "Wonder", "R. J. Palacio"),
            (a, "Wonder", "R. J. Palacio"),
            (x, "Dune", "Frank Herbert"),
        ],
    );
    let mut decisions = Vec::new();
    let joined = Decision::join(
        &match_of(&found, &decisions, x),
        &match_of(&found, &decisions, e),
    );
    record(&mut decisions, joined);
    assert_eq!(books_of(&found, &decisions), [vec![x, e, a]]);
}

#[test]
fn decisions_replace_older_ones_about_the_same_copies() {
    assert!(split("/a", "/e").replaces(&pair("/e", "/a")));
    assert!(!split("/a", "/x").replaces(&pair("/e", "/a")));
    assert!(keep("/a", &["/b"]).replaces(&keep("/b", &["/a"])));
    assert!(!keep("/a", &["/b"]).replaces(&pair("/e", "/a")));
    assert!(split("/a", "/b").replaces(&join("/b", "/a")));
    assert!(join("/a", "/b").replaces(&split("/a", "/b")));
    assert!(!keep("/a", &["/b"]).replaces(&join("/a", "/b")));
}

#[test]
fn the_copy_in_use_stays_in_use_over_a_newer_one() {
    let found = scan(&[(FRANKLIN_LOOSE, 300), (FRANKLIN_NESTED, 300)], &[]);
    let used = |in_use: &[&str]| {
        let in_use = in_use.iter().map(|s| s.to_string()).collect();
        match_books(&found, &[], &in_use)[0].audiobook[0]
            .path
            .clone()
    };
    // Same size: the first path wins the tie, unless the other was already in use.
    assert_eq!(used(&[]), FRANKLIN_LOOSE);
    assert_eq!(used(&[FRANKLIN_NESTED]), FRANKLIN_NESTED);
}

#[test]
fn splits_author_names() {
    assert_eq!(names("Randall Munroe;"), ["Randall Munroe"]);
    assert_eq!(names(" Randall Munroe , "), ["Randall Munroe"]);
    assert_eq!(names("Plato,"), ["Plato"]);
}

const WHAT_IF: &str = "/b/ebooks/Randall Munroe/What If_ Serious Scientific Answers to Absurd Hypothetical Questions.epub";
const WHAT_IF_2: &str = "/b/ebooks/Randall Munroe/What If_ 2_ Additional Serious Scientific Answers to Absurd Hypothetical Questions.epub";
const WHAT_IF_MP3: &str = "/b/audiobooks/Randall Munroe";
const WHAT_IF_2_M4B: &str = "/b/audiobooks/Randall Munroe/What If_ 2_ Additional Serious Scientific Answers to Absurd Hypothetical Questions.m4b";

/// What If? and What If? 2 as found on the NAS: the files named with `_` for `?` and `:`,
/// the sequel's EPUB creator "Randall Munroe;", the first book's MP3s and the sequel's M4B
/// in one folder, read through `from_tags` and `names`.
#[test]
fn a_sequel_is_another_book() {
    let mp3 = |n: u32| {
        format!(
            "{WHAT_IF_MP3}/What If_ Serious Scientific Answers to Absurd Hypothetical Questions-{n:02}.mp3"
        )
    };
    let (one, two) = (mp3(1), mp3(2));
    let sequel =
        "What If? 2: Additional Serious Scientific Answers to Absurd Hypothetical Questions";
    let mut found = scan(
        &[
            (WHAT_IF, 29),
            (WHAT_IF_2, 81),
            (WHAT_IF_2_M4B, 359),
            (&one, 2),
            (&two, 3),
        ],
        &[
            (WHAT_IF, "What If?", "Randall Munroe"),
            (WHAT_IF_2, sequel, ""),
        ],
    );
    let tags = |kv: &[(&str, &str)]| -> HashMap<String, String> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let item = |found: &[Item], key: &str| found.iter().position(|i| i.key == key).unwrap();
    let e2 = item(&found, WHAT_IF_2);
    found[e2].meta.authors = vec!["Randall Munroe".into()];
    let m4b = item(&found, WHAT_IF_2_M4B);
    found[m4b].meta = Meta::from_tags(
        &tags(&[
            ("title", sequel),
            ("album", sequel),
            ("artist", "Randall Munroe"),
        ]),
        false,
    );
    let mp3s = item(&found, WHAT_IF_MP3);
    found[mp3s].meta = Meta::from_tags(
        &tags(&[
            (
                "title",
                "What If?: Serious Scientific Answers to Absurd Hypothetical Questions (Unabridged)",
            ),
            ("album", "What If? (Unabridged)"),
            ("artist", "Randall Munroe"),
            ("track", "1"),
        ]),
        true,
    );
    let got: Vec<String> = match_books(&found, &[], &HashSet::new())
        .iter()
        .map(summary)
        .collect();
    assert_eq!(
        got,
        [
            format!("What If? | Randall Munroe | e:{WHAT_IF} | a:{WHAT_IF_MP3} | "),
            format!("{sequel} | Randall Munroe | e:{WHAT_IF_2} | a:{WHAT_IF_2_M4B} | "),
        ]
    );
}

#[test]
fn titles_differing_by_a_number_are_different_books() {
    let score = |a: &str, b: &str| Forms::of(a, &[]).similarity(&Forms::of(b, &[]));
    for (a, b) in [
        ("What If?", "What If? 2"),
        (
            "What If_ Serious Answers",
            "What If_ 2_ Additional Serious Answers",
        ),
        ("Book 1", "Book 2"),
        ("Dune, Book 1", "Dune, Book 2"),
        ("Rocky", "Rocky II"),
        ("Foundation, Volume I", "Foundation, Volume 2"),
        // A number before a " - " subtitle, and spelled-out ones.
        (
            "What If?",
            "What If 2 - Additional Serious Scientific Answers",
        ),
        ("Shogun, Part One", "Shogun, Part Two"),
        ("Mistborn: Book One", "Mistborn: Book Two"),
        // Numbered volumes: a zero-padded number, a track or a year on both sides counts.
        ("Wheel of Time 01", "Wheel of Time 02"),
        ("Wheel of Time - 01", "Wheel of Time - 02"),
        // A series number after a word that isn't one.
        ("Book of the New Sun Vol 1", "Book of the New Sun Vol 2"),
        (
            "Best American Science Writing 2019",
            "Best American Science Writing 2020",
        ),
    ] {
        assert_eq!(score(a, b), 0.0, "{a} / {b}");
    }
    // The same number however written, a series number on one side only, or numbers in
    // a subtitle.
    for (a, b) in [
        ("Rocky II", "Rocky 2"),
        ("What If? 2", "What If_ 2_ Additional Serious Answers"),
        ("The Hobbit", "Hobbit, Book 1"),
        ("I, Robot", "I, Robot"),
        ("Dune", "Dune Part 1"),
        // A subtitle's numbers aren't a sequel's.
        (
            "Unbroken",
            "Unbroken: A World War II Story of Survival, Resilience, and Redemption",
        ),
        (
            "The Boys in the Boat",
            "The Boys in the Boat: Nine Americans and Their Epic Quest for Gold at the 1936 Berlin Olympics",
        ),
        ("Leviathan Wakes", "Leviathan Wakes: The Expanse 1"),
        // A number that's the title's own, not a sequel's.
        ("Apollo 13", "Apollo 13: Lost Moon"),
    ] {
        assert!(score(a, b) >= CANDIDATE, "{a} / {b}");
    }
    // No numbers: as before.
    assert!(score("Dune", "Dune Messiah") < CANDIDATE);
    // A year on one side only, or a track after " - ", is no sequel's: the titles are
    // compared as words.
    for (a, b) in [
        ("The Martian", "The Martian 2015"),
        ("Project Hail Mary", "Project Hail Mary - 01"),
        ("1984", "1984 - 01"),
    ] {
        assert!(score(a, b) >= CONFIDENT, "{a} / {b}");
    }
    // Nor is a lone number or an author's numeral before " - ".
    assert!(score("Dune Messiah", "2 - Dune Messiah") >= CANDIDATE);
    assert!(
        score(
            "The Fellowship of the Ring",
            "1 - The Fellowship of the Ring"
        ) >= CANDIDATE
    );
    let mueller = [words("Robert S. Mueller III")];
    assert_eq!(
        Forms::of("Robert S. Mueller III - The Mueller Report", &mueller).numbers,
        [] as [u32; 0]
    );
    // One number written two ways.
    assert!(score("Dune, Book 1", "Dune, Book I") >= CONFIDENT);
}

#[test]
fn reads_series_from_names() {
    let s = |x: &str, n: &str| Some((x.to_string(), n.to_string()));
    for (raw, want) in [
        (
            "Don't Panic (Hitchhiker's Guide #3)",
            s("Hitchhiker's Guide", "3"),
        ),
        (
            "The Way of Kings [Stormlight Archive, Book 1]",
            s("Stormlight Archive", "1"),
        ),
        (
            "Leviathan Wakes (Unabridged) (The Expanse #1.5)",
            s("The Expanse", "1.5"),
        ),
        ("Dune, Book Two", s("Dune", "2")),
        ("Shogun Part IV: The Return", s("Shogun", "4")),
        ("2 - Dune Messiah", None),
        ("The Martian (2015)", None),
        ("Book 1", None),
    ] {
        assert_eq!(series_in(raw), want, "{raw}");
    }
    assert_eq!(index("1.0").as_deref(), Some("1"));
    assert_eq!(index("2/7").as_deref(), Some("2"));
    assert_eq!(index("II").as_deref(), Some("2"));
    assert_eq!(index("n/a"), None);
}

/// Sets a copy's series, number and narrator.
fn tag(items: &mut [Item], key: &str, series: Option<(&str, &str)>, narrator: Option<&str>) {
    let m = &mut items.iter_mut().find(|i| i.key == key).unwrap().meta;
    m.series = series.map(|s| s.0.into());
    m.series_number = series.map(|s| s.1.into());
    m.narrator = narrator.map(Into::into);
}

/// The books `found` makes, as `summary` shows them, and why each pair is one.
fn matched(found: &[Item], decisions: &[Decision]) -> Vec<(String, Option<PairedBy>)> {
    match_books(found, decisions, &HashSet::new())
        .iter()
        .map(|b| (summary(b), b.matched.by))
        .collect()
}

#[test]
fn series_numbers_confirm_a_pair_but_never_make_one() {
    let sanderson = "Brandon Sanderson";
    // File names that don't match each other, so the tags decide.
    let (e1, e2, a1, a2) = ("/e/e1.epub", "/e/e2.epub", "/a/a1.m4b", "/a/a2.m4b");
    let mut found = scan(
        &[(e1, 1), (e2, 1), (a1, 1), (a2, 1)],
        &[
            (e1, "Mistborn: The Final Empire", sanderson),
            (e2, "Mistborn: The Well of Ascension", sanderson),
            (a1, "Mistborn: Final Empire", "Sanderson, Brandon"),
            (a2, "Mistborn: Secret History", sanderson),
        ],
    );
    tag(&mut found, e1, Some(("Mistborn", "1.0")), None);
    tag(&mut found, e2, Some(("Mistborn", "2")), None);
    tag(&mut found, a1, Some(("Mistborn", "1")), None);
    tag(&mut found, a2, Some(("Mistborn", "3.5")), None);
    // A candidate (equal main titles, different subtitles) made sure by the series; a
    // candidate whose series numbers differ kept apart.
    assert_eq!(
        matched(&found, &[]),
        [
            (
                format!("Mistborn: The Final Empire | {sanderson} | e:{e1} | a:{a1} | "),
                Some(PairedBy::Series)
            ),
            (
                format!("Mistborn: The Well of Ascension | {sanderson} | e:{e2} | a:- | "),
                None
            ),
            (
                format!("Mistborn: Secret History | {sanderson} | e:- | a:{a2} | "),
                None
            ),
        ]
    );
    let b = &match_books(&found, &[], &HashSet::new())[0];
    assert_eq!(
        (b.series.as_deref(), b.series_number.as_deref()),
        (Some("Mistborn"), Some("1"))
    );
    // Both with ISBNs, and different ones: the series doesn't make it sure.
    for (key, isbn) in [(e1, "9780765311788"), (a1, "9781427205735")] {
        found
            .iter_mut()
            .find(|i| i.key == key)
            .unwrap()
            .meta
            .identifiers = vec![isbn.into()];
    }
    assert_eq!(
        matched(&found, &[])[0].0,
        format!(
            "Mistborn: The Final Empire | {sanderson} | e:{e1} | a:{a1} | titles differ: “Mistborn: The Final Empire” and “Mistborn: Final Empire”"
        )
    );

    // Different books both numbered 1 (a prequel, or Calibre's 1 for an unnumbered series)
    // are neither copies nor a pair.
    let jordan = "Robert Jordan";
    let (spring, eye, gardens, deadhouse) = (
        "/e/spring.epub",
        "/e/eye.epub",
        "/e/gardens.epub",
        "/a/deadhouse.m4b",
    );
    let mut found = scan(
        &[(spring, 1), (eye, 1), (gardens, 1), (deadhouse, 1)],
        &[
            (spring, "New Spring", jordan),
            (eye, "The Eye of the World", jordan),
            (gardens, "Gardens of the Moon", "Steven Erikson"),
            (deadhouse, "Deadhouse Gates", "Steven Erikson"),
        ],
    );
    for (key, series) in [
        (spring, "The Wheel of Time"),
        (eye, "The Wheel of Time"),
        (gardens, "Malazan Book of the Fallen"),
        (deadhouse, "Malazan Book of the Fallen"),
    ] {
        tag(&mut found, key, Some((series, "1.0")), None);
    }
    assert_eq!(match_books(&found, &[], &HashSet::new()).len(), 4);

    // Narnia, numbered by publication in the ebooks and by story in the audiobook: the
    // titles pair The Magician's Nephew; The Lion… stays apart.
    let lewis = "C. S. Lewis";
    let (lion, nephew, nephew_audio) = ("/e/lion.epub", "/e/nephew.epub", "/a/nephew.m4b");
    let mut found = scan(
        &[(lion, 1), (nephew, 1), (nephew_audio, 1)],
        &[
            (lion, "The Lion, the Witch and the Wardrobe", lewis),
            (nephew, "The Magician's Nephew", lewis),
            (nephew_audio, "The Magician's Nephew", lewis),
        ],
    );
    tag(
        &mut found,
        lion,
        Some(("The Chronicles of Narnia", "1")),
        None,
    );
    tag(
        &mut found,
        nephew,
        Some(("The Chronicles of Narnia", "6")),
        None,
    );
    tag(
        &mut found,
        nephew_audio,
        Some(("The Chronicles of Narnia", "1")),
        None,
    );
    assert_eq!(
        matched(&found, &[]),
        [
            (
                format!("The Lion, the Witch and the Wardrobe | {lewis} | e:{lion} | a:- | "),
                None
            ),
            (
                format!("The Magician's Nephew | {lewis} | e:{nephew} | a:{nephew_audio} | "),
                Some(PairedBy::TitleAndAuthor)
            ),
        ]
    );

    // A main title that is the other's main title only: their numbers still keep them
    // apart, as copies or as a pair.
    let (one, two, two_audio, gun, tower) = (
        "/e/x1.epub",
        "/e/x2.epub",
        "/a/x2.m4b",
        "/e/gunslinger.epub",
        "/a/tower.m4b",
    );
    let mut found = scan(
        &[(one, 1), (two, 1), (two_audio, 1), (gun, 1), (tower, 1)],
        &[
            (one, "Mistborn", sanderson),
            (two, "Mistborn: The Well of Ascension", sanderson),
            (two_audio, "Mistborn: The Well of Ascension", sanderson),
            (gun, "The Dark Tower: The Gunslinger", "Stephen King"),
            (tower, "The Dark Tower", "Stephen King"),
        ],
    );
    for (key, series, n) in [
        (one, "Mistborn", "1"),
        (two, "Mistborn", "2"),
        (two_audio, "Mistborn", "2"),
        (gun, "The Dark Tower", "1"),
        (tower, "The Dark Tower", "7"),
    ] {
        tag(&mut found, key, Some((series, n)), None);
    }
    assert_eq!(
        matched(&found, &[])
            .into_iter()
            .map(|b| b.0)
            .collect::<Vec<_>>(),
        [
            format!("Mistborn | {sanderson} | e:{one} | a:- | "),
            format!("Mistborn: The Well of Ascension | {sanderson} | e:{two} | a:{two_audio} | "),
            format!("The Dark Tower: The Gunslinger | Stephen King | e:{gun} | a:- | "),
            format!("The Dark Tower | Stephen King | e:- | a:{tower} | "),
        ]
    );

    // From the name alone.
    let found = scan(&[("/e/Dune (Dune Chronicles #2).epub", 1)], &[]);
    let b = &match_books(&found, &[], &HashSet::new())[0];
    assert_eq!(
        (b.series.as_deref(), b.series_number.as_deref()),
        (Some("Dune Chronicles"), Some("2"))
    );
}

#[test]
fn narrators_editions_are_not_copies() {
    let (e, brick, vance) = ("/e/dune.epub", "/a/brick/Dune.m4b", "/a/vance/Dune.m4b");
    let editions = |b: &str, v: &str| {
        let mut found = scan(
            &[(e, 1), (brick, 2), (vance, 1)],
            &[
                (e, "Dune", "Frank Herbert"),
                (brick, "Dune", "Frank Herbert"),
                (vance, "Dune", "Frank Herbert"),
            ],
        );
        tag(&mut found, brick, None, Some(b));
        tag(&mut found, vance, None, Some(v));
        match_books(&found, &[], &HashSet::new())
            .iter()
            .map(summary)
            .collect::<Vec<_>>()
    };
    // Two editions: the ebook goes to review with one, the other stays its own book.
    assert_eq!(
        editions("Scott Brick", "Simon Vance"),
        [
            format!(
                "Dune | Frank Herbert | e:{e} | a:{brick} | narrators differ: “Scott Brick” and “Simon Vance”"
            ),
            format!("Dune | Frank Herbert | e:- | a:{vance} | "),
        ]
    );
    // Messy tags naming one narrator: copies, as before.
    for (b, v) in [
        ("Scott Brick", "Scott Brick, Narrator"),
        ("Scott Brick & Simon Vance", "Simon Vance"),
    ] {
        assert_eq!(
            editions(b, v),
            [format!(
                "Dune | Frank Herbert | e:{e} | a:{brick} | 2 copies of the audiobook | +{vance}"
            )],
            "{b} / {v}"
        );
    }
}

#[test]
fn narrator_editions_and_the_users_choices() {
    let herbert = "Frank Herbert";
    let e = "/e/dune.epub";
    // A copy without a narrator joins Brick's, but that group never takes Vance's, and the
    // ebook goes to review whichever copy names Brick's group.
    let mut found = Vec::new();
    for (brick, plain) in [
        ("/a/1/Dune.m4b", "/a/2/Dune.m4b"),
        ("/a/2/Dune.m4b", "/a/1/Dune.m4b"),
    ] {
        let vance = "/a/3/Dune.m4b";
        found = scan(
            // The untagged copy is the one in use.
            &[(e, 1), (brick, 2), (plain, 3), (vance, 1)],
            &[
                (e, "Dune", herbert),
                (brick, "Dune", herbert),
                (plain, "Dune", herbert),
                (vance, "Dune", herbert),
            ],
        );
        tag(&mut found, brick, None, Some("Read by Scott Brick"));
        tag(&mut found, vance, None, Some("Simon Vance (Narrator)"));
        assert_eq!(
            matched(&found, &[])
                .into_iter()
                .map(|b| b.0)
                .collect::<Vec<_>>(),
            [
                format!(
                    "Dune | {herbert} | e:{e} | a:{plain} | narrators differ: “Scott Brick” and “Simon Vance”; 2 copies of the audiobook | +{brick}"
                ),
                format!("Dune | {herbert} | e:- | a:{vance} | "),
            ],
            "{brick} {plain}"
        );
    }
    let (brick, plain, vance) = ("/a/2/Dune.m4b", "/a/1/Dune.m4b", "/a/3/Dune.m4b");
    let b = &match_books(&found, &[], &HashSet::new())[0];
    assert_eq!(b.narrator.as_deref(), Some("Scott Brick"));
    // Chosen before narrators were read: Vance's stays the copy in use, paired.
    let keep = Decision::Keep {
        keep: vance.into(),
        over: vec![brick.into(), plain.into()],
    };
    assert_eq!(
        matched(&found, &[keep])
            .into_iter()
            .map(|b| b.0)
            .collect::<Vec<_>>(),
        [format!(
            "Dune | {herbert} | e:{e} | a:{vance} |  | +{plain} +{brick}"
        )]
    );

    // Another book's edition that's only a candidate for this ebook is no rival.
    let king = "Stephen King";
    let (gun, guidall, drawing) = ("/e/gun.epub", "/a/gun.m4b", "/a/drawing.m4b");
    let mut found = scan(
        &[(gun, 1), (guidall, 1), (drawing, 1)],
        &[
            (gun, "The Dark Tower: The Gunslinger", king),
            (guidall, "The Dark Tower: The Gunslinger", king),
            (drawing, "The Dark Tower: The Drawing of the Three", king),
        ],
    );
    tag(&mut found, guidall, None, Some("George Guidall"));
    tag(&mut found, drawing, None, Some("Frank Muller"));
    assert_eq!(
        matched(&found, &[])[0].0,
        format!("The Dark Tower: The Gunslinger | {king} | e:{gun} | a:{guidall} | ")
    );
}

/// The site's "Supported files" list: the backticked `.ext`s of each `- **Label:**` line.
#[test]
fn site_lists_the_supported_extensions() {
    let page = include_str!("../../../apps/site/src/content/docs/docs/library.md");
    let section = page
        .split("### Supported files")
        .nth(1)
        .and_then(|s| s.split("\n#").next())
        .expect("a Supported files section");
    let listed: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("- **"))
        .map(|l| {
            l.split('`')
                .skip(1)
                .step_by(2)
                .filter_map(|c| c.strip_prefix('.'))
                .collect()
        })
        .collect();
    assert_eq!(listed, [vec![EBOOK], vec![M4B], AUDIO.to_vec()]);
}
