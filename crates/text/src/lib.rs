//! EPUB 2/3 → blocks (≈ one paragraph or heading each) with stable ids, plus the
//! normalization used to match speech transcripts against them.

use anyhow::{Context, Result, ensure};
use scraper::{Html, Node};
use serde::Serialize;
use std::fmt;
use std::io::{Read, Seek};
use std::path::Path;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Stable address of a block: spine index, element path, and its char range within the
/// spine item's text (all text nodes in document order). Independent of rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlockId {
    pub spine: u32,
    pub path: String,
    pub start: u32,
    pub end: u32,
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}-{}",
            self.spine, self.path, self.start, self.end
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum Kind {
    Text,
    /// An `h1`–`h6`; matched like text.
    Heading,
    /// `href` is the image's path inside the EPUB; `text` holds its alt text. Image blocks
    /// have empty `norm`, so they're never matched but still get a time from neighbours.
    Image {
        href: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub id: BlockId,
    pub kind: Kind,
    /// Display text, whitespace collapsed (alt text for images).
    pub text: String,
    /// Normalized text for matching, and for each of its chars the byte offset in `text`.
    #[serde(skip)]
    pub norm: String,
    #[serde(skip)]
    pub norm_map: Vec<u32>,
    /// A link that is the whole block (a contents entry): from `blocks_from_xhtml`, its
    /// href; from `read_epub`, the id of the block it goes to, or `None` outside the book.
    pub link: Option<String>,
    /// The ids of the block's elements, for links to a `#fragment`.
    #[serde(skip)]
    pub ids: Vec<String>,
    /// For a note (from `read_epub`): where the narrator reads it, at its reference. The
    /// block that refers to it, and the char of that block's `norm` where the reference is.
    #[serde(skip)]
    pub read_at: Option<(usize, u32)>,
    /// The block's note references: (href, char of `norm` where each sits).
    #[serde(skip)]
    noterefs: Vec<(String, u32)>,
    /// The id of the `footnote` this paragraph is part of. Endnotes stay where printed: an
    /// audiobook may read them as a section of their own.
    #[serde(skip)]
    note: Option<String>,
}

pub struct Book {
    pub spine: Vec<String>,
    pub blocks: Vec<Block>,
    /// The book's own table of contents, in its order: entries that reach a block.
    pub toc: Vec<TocEntry>,
    language: String,
}

/// An entry of the EPUB's navigation document (`nav.xhtml`, else `toc.ncx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    /// Whitespace collapsed.
    pub title: String,
    /// 0 for a top-level entry, 1 for one inside it, and so on.
    pub depth: u32,
    /// The index in `Book::blocks` of the block it goes to.
    pub block: usize,
}

impl Book {
    /// ISO 639-1 code of the book's language: the primary subtag of the OPF's
    /// `dc:language` (`en-GB` → `en`), or `en` when it has none.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }
}

type Zip = zip::ZipArchive<std::fs::File>;

/// Opens the EPUB and reads its package document: (archive, OPF path, OPF text).
fn open_opf(path: &Path) -> Result<(Zip, String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let container = read_entry(&mut zip, "META-INF/container.xml")?;
    let doc = roxmltree::Document::parse(&container)?;
    let opf_path = doc
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .context("container.xml has no rootfile")?
        .to_string();
    let opf = read_entry(&mut zip, &opf_path)?;
    Ok((zip, opf_path, opf))
}

fn language_of(opf: &roxmltree::Document) -> String {
    opf.descendants()
        .find(|n| n.tag_name().name() == "language")
        .and_then(|n| n.text())
        .and_then(|t| t.trim().split(['-', '_']).next())
        .filter(|l| !l.is_empty())
        .map_or_else(|| "en".into(), str::to_lowercase)
}

/// The book's language (see [`Book::language`]) without reading its text.
pub fn read_language(path: &Path) -> Result<String> {
    let (_, _, opf) = open_opf(path)?;
    Ok(language_of(&roxmltree::Document::parse(&opf)?))
}

/// What the OPF says about the book, for the library: the first `dc:title`, every
/// `dc:creator` but narrators and every `dc:identifier`, trimmed, empty ones left out, and
/// the first `dc:description` as written (often HTML: see [`plain_text`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub identifiers: Vec<String>,
    /// The first author as the book sorts them ("Le Guin, Ursula K."): its `opf:file-as`
    /// (EPUB 2) or `file-as` refinement (EPUB 3).
    pub author_sort: Option<String>,
    pub description: Option<String>,
    /// The series: an EPUB 3 `belongs-to-collection` of `collection-type` `series`, else
    /// Calibre's `calibre:series`.
    pub series: Option<String>,
    /// Its number in the series as written ("2", "1.0"): the collection's
    /// `group-position`, else `calibre:series_index`.
    pub series_number: Option<String>,
    /// The `dc:creator`s with role `nrt`, joined by ", ".
    pub narrator: Option<String>,
}

/// The book's [`Metadata`] without reading its text.
///
/// # Errors
///
/// When the file isn't an EPUB or its OPF can't be parsed.
pub fn read_metadata(path: &Path) -> Result<Metadata> {
    let (_, _, opf) = open_opf(path)?;
    Ok(metadata_of(&roxmltree::Document::parse(&opf)?))
}

fn metadata_of(doc: &roxmltree::Document) -> Metadata {
    fn text<'a>(n: roxmltree::Node<'a, '_>) -> Option<&'a str> {
        n.text().map(str::trim).filter(|t| !t.is_empty())
    }
    let named = |name: &'static str| {
        doc.descendants()
            .filter(move |n| n.tag_name().name() == name)
    };
    let all = |name| {
        named(name)
            .filter_map(text)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    // An EPUB 2 attribute (`opf:file-as`), else the EPUB 3 `<meta refines>` of that property.
    let property = |n: roxmltree::Node<'_, '_>, property: &str| {
        let refined = || {
            let id = format!("#{}", n.attribute("id")?);
            named("meta")
                .find(|m| {
                    m.attribute("refines") == Some(&id) && m.attribute("property") == Some(property)
                })
                .and_then(text)
        };
        n.attributes()
            .find(|a| a.name() == property)
            .map(|a| a.value().trim())
            .filter(|v| !v.is_empty())
            .or_else(refined)
            .map(String::from)
    };
    // Every role a creator has: EPUB 2's `opf:role`, EPUB 3's `role` refinements (an author
    // who reads their own book has two).
    let roles = |c: roxmltree::Node<'_, '_>| -> Vec<String> {
        let id = c.attribute("id").map(|i| format!("#{i}"));
        c.attributes()
            .filter(|a| a.name() == "role")
            .map(|a| a.value().trim().to_owned())
            .chain(
                named("meta")
                    .filter(|m| {
                        id.is_some()
                            && m.attribute("refines") == id.as_deref()
                            && m.attribute("property") == Some("role")
                    })
                    .filter_map(text)
                    .map(String::from),
            )
            .collect()
    };
    // A creator with no role is an author; one with only `nrt` isn't.
    let (mut narrators, mut creators) = (Vec::new(), Vec::new());
    for c in named("creator").filter(|c| text(*c).is_some()) {
        let roles = roles(c);
        if roles.iter().any(|r| r == "nrt") {
            narrators.push(c);
        }
        if roles.iter().any(|r| r != "nrt") || roles.is_empty() {
            creators.push(c);
        }
    }
    let author_sort = creators
        .first()
        .and_then(|c| property(*c, "file-as"))
        // Calibre's placeholder for an author it doesn't know.
        .filter(|s| !s.eq_ignore_ascii_case("unknown"));
    let calibre = |name: &str| {
        named("meta")
            .find(|m| m.attribute("name") == Some(name))
            .and_then(|m| m.attribute("content"))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    let collection = named("meta").find(|m| {
        m.attribute("property") == Some("belongs-to-collection")
            && text(*m).is_some()
            && property(*m, "collection-type").as_deref() == Some("series")
    });
    let (series, series_number) = match collection {
        Some(c) => (text(c).map(String::from), property(c, "group-position")),
        None => (calibre("calibre:series"), calibre("calibre:series_index")),
    };
    let names = |nodes: Vec<roxmltree::Node<'_, '_>>| -> Vec<String> {
        nodes
            .into_iter()
            .filter_map(text)
            // A trailing separator, as in "Randall Munroe;", isn't part of the name.
            .map(|a| a.trim_end_matches([',', ';', ' ']).to_owned())
            .filter(|a| !a.is_empty())
            .collect()
    };
    Metadata {
        title: all("title").into_iter().next(),
        authors: names(creators),
        identifiers: all("identifier"),
        author_sort,
        description: all("description").into_iter().next(),
        series,
        series_number,
        narrator: Some(names(narrators).join(", ")).filter(|n| !n.is_empty()),
    }
}

/// A description (an OPF's `dc:description`, an audio tag) as plain text, a blank line
/// between paragraphs. HTML: its blocks and `<br><br>` split paragraphs, a single `<br>`
/// is a line break, scripts and styles are dropped. Plain text (no tags): its blank lines
/// split paragraphs. `None` when there's no text.
#[must_use]
pub fn plain_text(s: &str) -> Option<String> {
    let (text, line) = if looks_like_html(s) {
        let mut out = String::new();
        let doc = Html::parse_fragment(s);
        html_text(*doc.root_element(), &mut out);
        (out, "\n")
    } else {
        (s.to_owned(), " ")
    };
    let lines: Vec<&str> = text.lines().collect();
    let paras: Vec<String> = lines
        .split(|l| l.trim().is_empty())
        .map(|p| p.iter().map(|l| collapse(l)).collect::<Vec<_>>().join(line))
        .filter(|p| !p.is_empty())
        .collect();
    Some(paras.join("\n\n")).filter(|t| !t.is_empty())
}

/// Whether `s` has a tag: `<` then a letter, `/` or `!`, closed by `>` before another `<`.
/// "Rated <18" and "x<y" aren't, so they aren't parsed (and cut) as HTML.
fn looks_like_html(s: &str) -> bool {
    s.match_indices('<').any(|(i, _)| {
        let rest = &s[i + 1..];
        rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
            && rest.find('>').is_some_and(|end| !rest[..end].contains('<'))
    })
}

/// The text under `node`: its own line breaks as spaces, `<br>` as a line break, and a
/// blank line around each block.
fn html_text(node: NodeRef, out: &mut String) {
    for c in node.children() {
        match c.value() {
            Node::Text(t) => out.push_str(&t.replace(char::is_whitespace, " ")),
            Node::Element(e) => match e.name() {
                "script" | "style" => {}
                "br" => out.push('\n'),
                name => {
                    let block = BLOCK_TAGS.contains(&name);
                    if block {
                        out.push_str("\n\n");
                    }
                    html_text(c, out);
                    if block {
                        out.push_str("\n\n");
                    }
                }
            },
            _ => {}
        }
    }
}

/// The bytes of the EPUB's declared cover image: the manifest item EPUB 3 marks
/// `properties="cover-image"`, else the one EPUB 2's `<meta name="cover">` names. `None`
/// when it declares none.
///
/// # Errors
///
/// When the file isn't an EPUB, its OPF can't be parsed, or the cover it names is missing.
pub fn read_cover(path: &Path) -> Result<Option<Vec<u8>>> {
    let (mut zip, opf_path, opf) = open_opf(path)?;
    let doc = roxmltree::Document::parse(&opf)?;
    let epub3 = item_with_property(&doc, "cover-image");
    let epub2 = || {
        let id = doc
            .descendants()
            .find(|n| n.tag_name().name() == "meta" && n.attribute("name") == Some("cover"))?
            .attribute("content")?;
        manifest_href(&doc, id)
    };
    let Some(href) = epub3.or_else(epub2) else {
        return Ok(None);
    };
    read_bytes(&mut zip, &resolve_href(dir_of(&opf_path), href)).map(Some)
}

pub fn read_epub(path: &Path) -> Result<Book> {
    let (mut zip, opf_path, opf) = open_opf(path)?;
    let doc = roxmltree::Document::parse(&opf)?;
    let opf_dir = dir_of(&opf_path);
    let spine: Vec<String> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "itemref")
        .filter_map(|n| manifest_href(&doc, n.attribute("idref")?))
        .map(|href| resolve_href(opf_dir, href))
        .collect();
    let language = language_of(&doc);
    let mut blocks = Vec::new();
    for (i, href) in spine.iter().enumerate() {
        let html = read_entry(&mut zip, href)?;
        let dir = dir_of(href);
        blocks.extend(blocks_from_xhtml(i as u32, &html).into_iter().map(|mut b| {
            if let Kind::Image { href } = &mut b.kind {
                // Not a file in the EPUB (data:, http:): left empty; the reader skips it.
                *href = if href.contains(":") {
                    String::new()
                } else {
                    resolve_href(dir, href)
                };
            }
            b
        }));
    }
    let links: Vec<Option<String>> = blocks
        .iter()
        .map(|b| link_target(&spine, &blocks, b))
        .collect();
    for (b, link) in blocks.iter_mut().zip(links) {
        b.link = link;
    }
    for r in 0..blocks.len() {
        let here = &spine[blocks[r].id.spine as usize];
        for (href, at) in std::mem::take(&mut blocks[r].noterefs) {
            let Some((note, true)) = target(&spine, &blocks, here, &href).filter(|t| t.0 != r)
            else {
                continue;
            };
            let Some(id) = blocks[note].note.clone() else {
                continue;
            };
            for b in blocks[note..]
                .iter_mut()
                .take_while(|b| b.note.as_ref() == Some(&id))
            {
                b.read_at.get_or_insert((r, at));
            }
        }
    }
    // A table of contents that can't be read is left out: the client names chapters by
    // their headings instead.
    let toc = read_toc(&mut zip, &doc, opf_dir, &spine, &blocks);
    Ok(Book {
        spine,
        blocks,
        toc,
        language,
    })
}

/// The href of the manifest item whose `properties` include `property`.
fn item_with_property<'a>(opf: &'a roxmltree::Document<'a>, property: &str) -> Option<&'a str> {
    opf.descendants()
        .find(|n| {
            n.tag_name().name() == "item"
                && n.attribute("properties")
                    .is_some_and(|p| p.split_whitespace().any(|p| p == property))
        })
        .and_then(|n| n.attribute("href"))
}

/// The navigation document's titled entries that reach a block, in order: EPUB 3's
/// `nav.xhtml`, else EPUB 2's `toc.ncx` when that's missing or lists nothing; empty when
/// neither does. An entry whose `#fragment` isn't in its file is left out, not put at the
/// file's start; entries in a row that start at one block are one, their titles joined.
fn read_toc<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    opf: &roxmltree::Document,
    opf_dir: &str,
    spine: &[String],
    blocks: &[Block],
) -> Vec<TocEntry> {
    let ncx = || {
        let id = opf
            .descendants()
            .find(|n| n.tag_name().name() == "spine")?
            .attribute("toc")?;
        manifest_href(opf, id)
    };
    let mut read = |href: Option<&str>, parse: fn(&str) -> Vec<(String, u32, String)>| {
        let path = resolve_href(opf_dir, href?);
        let entries = parse(&read_entry(zip, &path).ok()?);
        (!entries.is_empty()).then_some((path, entries))
    };
    let Some((path, entries)) =
        read(item_with_property(opf, "nav"), nav_xhtml).or_else(|| read(ncx(), ncx_entries))
    else {
        return Vec::new();
    };
    let mut out: Vec<TocEntry> = Vec::new();
    // The entries the next one may be inside: its depth in the file, and its depth as listed
    // (`None`: left out, so what's inside it is top-level).
    let mut open: Vec<(u32, Option<u32>)> = Vec::new();
    for (title, raw, href) in entries {
        while open.last().is_some_and(|&(d, _)| d >= raw) {
            open.pop();
        }
        let depth = match open.last() {
            Some(&(_, Some(d))) => d + 1,
            _ => 0,
        };
        let block = match target(spine, blocks, &path, &href) {
            Some((block, true)) if !title.is_empty() => block,
            _ => {
                open.push((raw, None));
                continue;
            }
        };
        match out.last_mut() {
            // Entries that start at one block (a part and its first chapter) are one.
            Some(last) if last.block == block => {
                last.title = format!("{}: {title}", last.title);
                open.push((raw, Some(last.depth)));
            }
            _ => {
                out.push(TocEntry {
                    title,
                    depth,
                    block,
                });
                open.push((raw, Some(depth)));
            }
        }
    }
    out
}

/// (title, depth, href) of each entry of a `nav.xhtml`'s contents (`epub:type="toc"` or
/// `role="doc-toc"`, never its landmarks or page list); an entry without a link (a `<span>`
/// heading) has an empty href.
fn nav_xhtml(html: &str) -> Vec<(String, u32, String)> {
    let doc = Html::parse_document(html);
    let navs: Vec<NodeRef> = doc
        .tree
        .nodes()
        .filter(|n| n.value().as_element().is_some_and(|e| e.name() == "nav"))
        .collect();
    let is_toc = |n: &NodeRef| n.value().as_element().is_some_and(|e| is_a(e, "toc"));
    let Some(nav) = navs.iter().find(|n| is_toc(n)) else {
        return Vec::new();
    };
    let is = |n: NodeRef, name: &str| n.value().as_element().is_some_and(|e| e.name() == name);
    nav.descendants()
        .filter(|n| is(*n, "li"))
        .filter_map(|li| {
            let label = li.children().find(|c| is(*c, "a") || is(*c, "span"))?;
            let href = label.value().as_element()?.attr("href").unwrap_or_default();
            let mut text = String::new();
            spoken_text(label, &mut text, &mut Vec::new());
            let lis = li.ancestors().take_while(|n| n.id() != nav.id());
            let depth = u32::try_from(lis.filter(|n| is(*n, "li")).count()).ok()?;
            Some((collapse(&text), depth, href.to_string()))
        })
        .collect()
}

/// (title, depth, href) of each `navPoint` of a `toc.ncx`.
fn ncx_entries(xml: &str) -> Vec<(String, u32, String)> {
    // roxmltree refuses a DOCTYPE unless DTDs are allowed, and a DTD's entities can expand to
    // gigabytes of text. The NCX's only names its public DTD, so it's cut; what's left of
    // one with its own entities doesn't parse.
    let doc = match xml
        .find("<!DOCTYPE")
        .and_then(|i| Some((i, i + xml[i..].find('>')?)))
    {
        Some((i, end)) => format!("{}{}", &xml[..i], &xml[end + 1..]),
        None => xml.to_string(),
    };
    let Ok(doc) = roxmltree::Document::parse(&doc) else {
        return Vec::new();
    };
    let named = |n: &roxmltree::Node, name: &str| n.tag_name().name() == name;
    doc.descendants()
        .filter(|n| named(n, "navPoint"))
        .filter_map(|p| {
            let child = |name| p.children().find(|c| named(c, name));
            let label = child("navLabel")?
                .descendants()
                .find(|n| named(n, "text"))?;
            let title = collapse(label.text().unwrap_or_default());
            let href = child("content")?.attribute("src")?.to_string();
            let depth = p
                .ancestors()
                .skip(1)
                .filter(|n| named(n, "navPoint"))
                .count();
            Some((title, u32::try_from(depth).ok()?, href))
        })
        .collect()
}

/// The id of the block `b`'s link goes to (see [`target`]).
fn link_target(spine: &[String], blocks: &[Block], b: &Block) -> Option<String> {
    let here = spine.get(b.id.spine as usize)?;
    let (i, _) = target(spine, blocks, here, b.link.as_deref()?)?;
    Some(blocks[i].id.to_string())
}

/// The index of the block `href`, in the file at `base`, goes to: the one holding its
/// `#fragment`, else its file's first; and whether that's where it goes (it has no fragment,
/// or the fragment was found). `None` for a link out of the book (`http:`, `mailto:`) or to a
/// file not in the spine.
fn target(spine: &[String], blocks: &[Block], base: &str, href: &str) -> Option<(usize, bool)> {
    if href.contains(':') {
        return None;
    }
    let (file, fragment) = href.split_once('#').unwrap_or((href, ""));
    let fragment = percent_decode(fragment);
    let file = file.split('?').next().unwrap_or(file);
    let file = if file.is_empty() {
        base.to_string()
    } else {
        resolve_href(dir_of(base), file)
    };
    let to = u32::try_from(spine.iter().position(|p| *p == file)?).ok()?;
    let mut there = blocks.iter().enumerate().filter(|(_, t)| t.id.spine == to);
    let first = there.clone().next()?;
    if fragment.is_empty() {
        return Some((first.0, true));
    }
    let held = there.find(|(_, t)| t.ids.contains(&fragment));
    Some(held.map_or((first.0, false), |(i, _)| (i, true)))
}

/// An open EPUB, kept to read files from it (images) without reopening it each time.
pub struct Archive(zip::ZipArchive<std::io::BufReader<std::fs::File>>);

impl Archive {
    /// # Errors
    ///
    /// When the file can't be opened or isn't a zip.
    pub fn open(path: &Path) -> Result<Self> {
        let f = std::io::BufReader::new(std::fs::File::open(path)?);
        Ok(Self(zip::ZipArchive::new(f)?))
    }

    /// The bytes of one file inside the EPUB, e.g. an image block's `href`.
    ///
    /// # Errors
    ///
    /// When there's no such file or it can't be decompressed.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        read_bytes(&mut self.0, name)
    }
}

fn read_bytes<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>> {
    let mut f = zip
        .by_name(name)
        .with_context(|| format!("missing {name} in EPUB"))?;
    // Not with_capacity(f.size()): the zip's declared size isn't to be trusted. Capped, so a
    // file that inflates to gigabytes fails instead of taking the server down.
    let mut out = Vec::new();
    f.by_ref().take(MAX_ENTRY + 1).read_to_end(&mut out)?;
    ensure!(
        out.len() as u64 <= MAX_ENTRY,
        "{name} in EPUB is over {} MB",
        MAX_ENTRY >> 20
    );
    Ok(out)
}

/// The most one file inside an EPUB may hold when read.
const MAX_ENTRY: u64 = 50 << 20;

fn read_entry<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<String> {
    Ok(String::from_utf8(read_bytes(zip, name)?)?)
}

/// The href of the OPF manifest's item `id`.
fn manifest_href<'a>(opf: &'a roxmltree::Document<'a>, id: &str) -> Option<&'a str> {
    opf.descendants()
        .find(|n| n.tag_name().name() == "item" && n.attribute("id") == Some(id))
        .and_then(|n| n.attribute("href"))
}

/// The folder part of a path inside the EPUB (`OEBPS/text/a.xhtml` → `OEBPS/text`).
fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Join an OPF-relative, percent-encoded href onto the OPF's directory; one starting with `/`
/// is from the EPUB's root. Its `#fragment` and `?query` are dropped.
fn resolve_href(dir: &str, href: &str) -> String {
    let href = href.split(['#', '?']).next().unwrap_or(href);
    let dir = if href.starts_with('/') { "" } else { dir };
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in href.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    percent_decode(&parts.join("/"))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const BLOCK_TAGS: &[&str] = &[
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "blockquote",
    "div",
    "td",
    "th",
    "dt",
    "dd",
    "pre",
    "figcaption",
    "caption",
    "section",
    "article",
    "aside",
    "header",
    "footer",
    "figure",
    "address",
    "center",
];
// Not narrated: `sup` is almost always a footnote marker.
const SKIP_TAGS: &[&str] = &["head", "script", "style", "sup"];

type NodeRef<'a> = ego_tree::NodeRef<'a, Node>;

/// Leaf block elements (block tags with no block tags inside) become blocks.
/// shortcut: loose text sitting directly in a container next to block children is dropped;
/// rare in EPUBs, revisit if a book shows gaps.
pub fn blocks_from_xhtml(spine: u32, html: &str) -> Vec<Block> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    let mut pos = 0u32;
    walk(
        doc.tree.root(),
        "",
        spine,
        &mut pos,
        &mut out,
        &mut Vec::new(),
    );
    out
}

/// `pending`: element ids not yet on a block (a wrapper `<div id>`, an empty `<a id>`), given
/// to the next block, which is where a link to them lands.
fn walk(
    node: NodeRef,
    path: &str,
    spine: u32,
    pos: &mut u32,
    out: &mut Vec<Block>,
    pending: &mut Vec<String>,
) {
    let mut seen: Vec<(&str, u32)> = Vec::new();
    for child in node.children() {
        match child.value() {
            Node::Text(t) => *pos += t.chars().count() as u32,
            Node::Element(e) => {
                let name = e.name();
                let k = match seen.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, k)) => {
                        *k += 1;
                        *k
                    }
                    None => {
                        seen.push((name, 1));
                        1
                    }
                };
                let child_path = format!("{path}/{name}[{k}]");
                let is_leaf_block = BLOCK_TAGS.contains(&name)
                    && !child.descendants().skip(1).any(|d| {
                        d.value()
                            .as_element()
                            .is_some_and(|e| BLOCK_TAGS.contains(&e.name()))
                    });
                pending.extend(e.id().map(String::from));
                if is_img(name) {
                    push(out, pending, image_block(child, child_path, spine, *pos));
                } else if is_leaf_block {
                    let start = *pos;
                    *pos += child
                        .descendants()
                        .filter_map(|d| d.value().as_text())
                        .map(|t| t.chars().count() as u32)
                        .sum::<u32>();
                    let (mut raw, mut refs) = (String::new(), Vec::new());
                    spoken_text(child, &mut raw, &mut refs);
                    let text = collapse(&raw);
                    let (norm, norm_map) = normalize(&text);
                    let noterefs = refs
                        .into_iter()
                        .map(|(href, len)| {
                            let before = normalize(&collapse(&raw[..len])).0;
                            (href, before.chars().count() as u32)
                        })
                        .collect();
                    let heading = matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
                    // shortcut: only a paragraph that is one link (contents pages); links inside
                    // prose stay text until a book needs them. Not a heading, whose link is
                    // usually back to the contents.
                    let mut links = child.descendants().filter_map(|d| {
                        let e = d.value().as_element().filter(|e| e.name() == "a")?;
                        Some((d, e.attr("href")?))
                    });
                    let link = match (links.next(), links.next()) {
                        (Some((a, href)), None) if !heading => {
                            let mut said = String::new();
                            spoken_text(a, &mut said, &mut Vec::new());
                            (collapse(&said) == text).then(|| href.to_string())
                        }
                        _ => None,
                    };
                    pending.extend(
                        child
                            .descendants()
                            .skip(1)
                            .filter_map(|d| d.value().as_element()?.id())
                            .map(String::from),
                    );
                    if !norm.trim().is_empty() {
                        let block = Block {
                            id: BlockId {
                                spine,
                                path: child_path.clone(),
                                start,
                                end: *pos,
                            },
                            kind: if heading { Kind::Heading } else { Kind::Text },
                            text,
                            norm,
                            norm_map,
                            link,
                            ids: Vec::new(),
                            read_at: None,
                            noterefs,
                            note: child.ancestors().find_map(|a| {
                                let e = a.value().as_element()?;
                                e.id().filter(|_| is_a(e, "footnote")).map(String::from)
                            }),
                        };
                        push(out, pending, block);
                    }
                    // Images inside a text block (often the only content of a <p>).
                    for (k, img) in child
                        .descendants()
                        .filter(|d| d.value().as_element().is_some_and(|e| is_img(e.name())))
                        .enumerate()
                    {
                        let path = format!("{child_path}//img[{}]", k + 1);
                        push(out, pending, image_block(img, path, spine, *pos));
                    }
                } else {
                    walk(child, &child_path, spine, pos, out, pending);
                }
            }
            _ => {}
        }
    }
}

/// Zero-length block at char position `pos`: `<img src alt>` or SVG `<image xlink:href>`.
fn image_block(node: NodeRef, path: String, spine: u32, pos: u32) -> Block {
    let e = node.value().as_element().expect("image node is an element");
    // By local name: `attr()` only matches attributes without a namespace, which misses
    // SVG's `xlink:href` (calibre's cover pages).
    let href = e
        .attrs()
        .find(|(k, _)| matches!(*k, "src" | "href"))
        .map(|(_, v)| v)
        .unwrap_or_default();
    Block {
        id: BlockId {
            spine,
            path,
            start: pos,
            end: pos,
        },
        kind: Kind::Image {
            href: href.to_string(),
        },
        text: e.attr("alt").unwrap_or_default().to_string(),
        norm: String::new(),
        norm_map: Vec::new(),
        link: None,
        ids: Vec::new(),
        read_at: None,
        noterefs: Vec::new(),
        note: None,
    }
}

/// Adds `block`, with the ids waiting for one.
fn push(out: &mut Vec<Block>, pending: &mut Vec<String>, mut block: Block) {
    block.ids.append(pending);
    out.push(block);
}

/// Whitespace collapsed to single spaces, trimmed.
fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the element is a `kind` (`toc`, `noteref`) by its `epub:type` or ARIA `role`.
fn is_a(e: &scraper::node::Element, kind: &str) -> bool {
    e.attrs().any(|(k, v)| {
        (k == "epub:type" && v.split_whitespace().any(|t| t == kind))
            || (k == "role" && v.strip_prefix("doc-") == Some(kind))
    })
}

/// The href of a note reference (`epub:type="noteref"`).
fn noteref(n: NodeRef) -> Option<String> {
    let e = n.value().as_element()?;
    e.attr("href")
        .filter(|_| is_a(e, "noteref"))
        .map(String::from)
}

fn is_img(name: &str) -> bool {
    matches!(name, "img" | "image")
}

/// `refs` gets each note reference's href and where it sits in `out`.
fn spoken_text(node: NodeRef, out: &mut String, refs: &mut Vec<(String, usize)>) {
    for c in node.children() {
        match c.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) if SKIP_TAGS.contains(&e.name()) => {
                // Not said, but a reference inside (`<sup><a>`) still places its note.
                let at = out.len();
                refs.extend(c.descendants().filter_map(noteref).map(|h| (h, at)));
            }
            Node::Element(e) => {
                if e.name() == "br" {
                    out.push(' ');
                }
                refs.extend(noteref(c).map(|h| (h, out.len())));
                spoken_text(c, out, refs)
            }
            _ => {}
        }
    }
}

/// Lowercase without accents ("Café" → "cafe"), letters and digits only, single spaces, digits
/// spelled out. Apostrophes are dropped ("don't" → "dont") so contractions stay one word. Returns the normalized text
/// and, for each of its chars, the byte offset of the source char in `s`.
pub fn normalize(s: &str) -> (String, Vec<u32>) {
    let mut out = String::new();
    let mut map = Vec::new();
    let push = |out: &mut String, map: &mut Vec<u32>, c: char, at: usize| {
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            return;
        }
        out.push(c);
        map.push(at as u32);
    };
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c.is_ascii_digit() {
            let mut n: u64 = c.to_digit(10).unwrap() as u64;
            // "1,452" is one number; a comma not followed by a digit ends it.
            while let Some(&(_, d)) = it.peek() {
                if let Some(v) = d.to_digit(10) {
                    n = n.saturating_mul(10).saturating_add(v as u64);
                    it.next();
                } else if d == ',' {
                    let mut look = it.clone();
                    look.next();
                    if look.peek().is_some_and(|&(_, x)| x.is_ascii_digit()) {
                        it.next();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            push(&mut out, &mut map, ' ', i);
            for ch in number_words(n).chars() {
                push(&mut out, &mut map, ch, i);
            }
            push(&mut out, &mut map, ' ', i);
        } else if c.is_alphanumeric() {
            // "İ" lowercases to "i" and a combining dot: the dot is an accent, so it goes.
            for l in c.to_lowercase().filter(|&l| !is_combining_mark(l)) {
                // A letter with marks becomes its base letter ("é" → "e"). One without stays
                // whole: a Korean syllable also breaks into parts, which aren't accents.
                let (mut base, mut marked) = (l, false);
                decompose_canonical(l, |d| {
                    if is_combining_mark(d) {
                        marked = true;
                    } else if !marked {
                        base = d;
                    }
                });
                push(&mut out, &mut map, if marked { base } else { l }, i);
            }
        } else if !is_combining_mark(c) && !matches!(c, '\'' | '’' | '‘') {
            push(&mut out, &mut map, ' ', i);
        }
    }
    if out.ends_with(' ') {
        out.pop();
        map.pop();
    }
    (out, map)
}

fn number_words(n: u64) -> String {
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    match n {
        0..20 => ONES[n as usize].into(),
        20..100 => {
            let t = TENS[(n / 10) as usize];
            if n.is_multiple_of(10) {
                t.into()
            } else {
                format!("{t} {}", ONES[(n % 10) as usize])
            }
        }
        100..1000 => {
            let rest = if n.is_multiple_of(100) {
                String::new()
            } else {
                format!(" {}", number_words(n % 100))
            };
            format!("{} hundred{rest}", ONES[(n / 100) as usize])
        }
        _ => {
            let (div, word) = [
                (1_000_000_000_000, "trillion"),
                (1_000_000_000, "billion"),
                (1_000_000, "million"),
                (1_000, "thousand"),
            ]
            .into_iter()
            .find(|(d, _)| n >= *d)
            .expect("n >= 1000 here");
            let rest = if n.is_multiple_of(div) {
                String::new()
            } else {
                format!(" {}", number_words(n % div))
            };
            format!("{} {word}{rest}", number_words(n / div))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn normalize_basics() {
        let (n, map) = normalize("“Don’t,” she said—at 3:15, in 1,452.");
        assert_eq!(
            n,
            "dont she said at three fifteen in one thousand four hundred fifty two"
        );
        assert_eq!(n.chars().count(), map.len());
        // 's' of "she" maps back to its byte in the original
        let s_idx = n.find("she").unwrap();
        assert_eq!(
            &"“Don’t,” she said—at 3:15, in 1,452."[map[s_idx] as usize..][..3],
            "she"
        );
    }

    #[test]
    fn normalize_drops_accents_precomposed_or_not() {
        let (n, map) = normalize("Café NAÏVE nai\u{308}ve 가 İstanbul");
        assert_eq!(n, "cafe naive naive 가 istanbul");
        assert_eq!(n.chars().count(), map.len());
    }

    #[test]
    fn number_words_cover_years() {
        assert_eq!(number_words(1452), "one thousand four hundred fifty two");
        assert_eq!(number_words(20), "twenty");
        assert_eq!(number_words(1_000_000), "one million");
    }

    #[test]
    fn blocks_have_leaf_elements_and_stable_ids() {
        let html = r#"<html><head><title>T</title></head><body>
            <h1>Chapter 1</h1>
            <div><p>First <i>para</i>.<sup>1</sup></p><p>Second.</p></div>
            <div><img src="x.png" alt="A horse"/></div>
            <figure><img src="y.png"/><figcaption>Fig. 2</figcaption></figure>
            <ul><li>Item</li></ul></body></html>"#;
        let b = blocks_from_xhtml(2, html);
        let texts: Vec<_> = b.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Chapter 1",
                "First para.",
                "Second.",
                "A horse",
                "",
                "Fig. 2",
                "Item"
            ]
        );
        assert_eq!(
            b[3].kind,
            Kind::Image {
                href: "x.png".into()
            }
        );
        assert_eq!(
            b[4].kind,
            Kind::Image {
                href: "y.png".into()
            }
        );
        assert!(b[3].norm.is_empty() && b[3].id.start == b[3].id.end);
        assert_eq!(b[1].id.path, "/html[1]/body[1]/div[1]/p[1]");
        assert_eq!(b[2].id.path, "/html[1]/body[1]/div[1]/p[2]");
        assert_eq!(b[1].id.spine, 2);
        assert!(b[1].id.end > b[1].id.start && b[2].id.start >= b[1].id.end);
        // Same input, same ids.
        let again = blocks_from_xhtml(2, html);
        assert_eq!(
            b.iter().map(|b| &b.id).collect::<Vec<_>>(),
            again.iter().map(|b| &b.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn svg_cover_image_keeps_its_href() {
        let html = r#"<html><body><div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="images/cover.jpg"/></svg></div></body></html>"#;
        let b = blocks_from_xhtml(0, html);
        assert_eq!(
            b[0].kind,
            Kind::Image {
                href: "images/cover.jpg".into()
            }
        );
    }

    #[test]
    fn reads_the_first_authors_sort_key() {
        let sort = |creators: &str| {
            let opf = format!(
                r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:opf="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">{creators}</metadata></package>"#
            );
            metadata_of(&roxmltree::Document::parse(&opf).unwrap()).author_sort
        };
        let epub2 = r#"<dc:creator opf:file-as="Le Guin, Ursula K." opf:role="aut">Ursula K. Le Guin</dc:creator><dc:creator opf:file-as="Other">Other</dc:creator>"#;
        assert_eq!(sort(epub2).as_deref(), Some("Le Guin, Ursula K."));
        let epub3 = r##"<dc:creator id="a"> </dc:creator><dc:creator id="b">Folger Shakespeare Library</dc:creator><meta refines="#a" property="file-as">Empty</meta><meta refines="#b" property="role">aut</meta><meta refines="#b" property="file-as">Folger Shakespeare Library</meta>"##;
        assert_eq!(sort(epub3).as_deref(), Some("Folger Shakespeare Library"));
        assert_eq!(sort("<dc:creator>Plato</dc:creator>"), None);
        let unknown = r#"<dc:creator opf:file-as="Unknown">Unknown</dc:creator>"#;
        assert_eq!(sort(unknown), None);
    }

    #[test]
    fn reads_series_and_narrator() {
        let meta = |m: &str| {
            let opf = format!(
                r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:opf="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">{m}</metadata></package>"#
            );
            let m = metadata_of(&roxmltree::Document::parse(&opf).unwrap());
            (m.series, m.series_number, m.narrator, m.authors)
        };
        let s = |x: &str| Some(x.to_string());
        // EPUB 3 collection wins over Calibre's; a `set` collection isn't a series.
        let epub3 = r##"<dc:creator id="a">Frank Herbert</dc:creator><dc:creator id="n">Scott Brick</dc:creator><meta refines="#n" property="role">nrt</meta><meta property="belongs-to-collection" id="s">Box</meta><meta refines="#s" property="collection-type">set</meta><meta property="belongs-to-collection" id="c">Dune</meta><meta refines="#c" property="collection-type">series</meta><meta refines="#c" property="group-position">2</meta><meta name="calibre:series" content="Other"/>"##;
        assert_eq!(
            meta(epub3),
            (
                s("Dune"),
                s("2"),
                s("Scott Brick"),
                vec!["Frank Herbert".into()]
            )
        );
        let epub2 = r#"<dc:creator opf:role="aut">Howard Zinn</dc:creator><dc:creator opf:role="nrt">Jeff Zinn</dc:creator><dc:creator opf:role="nrt">Matt Damon</dc:creator><meta name="calibre:series" content="People's History"/><meta name="calibre:series_index" content="1.0"/>"#;
        assert_eq!(
            meta(epub2),
            (
                s("People's History"),
                s("1.0"),
                s("Jeff Zinn, Matt Damon"),
                vec!["Howard Zinn".into()]
            )
        );
        // An author who reads their own book: both.
        let both = r##"<dc:creator id="g">Neil Gaiman</dc:creator><meta refines="#g" property="role">aut</meta><meta refines="#g" property="role">nrt</meta>"##;
        assert_eq!(
            meta(both),
            (None, None, s("Neil Gaiman"), vec!["Neil Gaiman".into()])
        );
        assert_eq!(
            meta("<dc:creator>Plato</dc:creator>"),
            (None, None, None, vec!["Plato".into()])
        );
    }

    #[test]
    fn creators_keep_their_names_without_a_trailing_separator() {
        let opf = r#"<package><metadata><dc:creator>Randall Munroe;</dc:creator><dc:creator>Penn &amp; Teller</dc:creator><dc:creator>Pratchett, Terry &amp; Gaiman, Neil,</dc:creator></metadata></package>"#;
        let opf = opf.replace(
            "<package>",
            r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/">"#,
        );
        assert_eq!(
            metadata_of(&roxmltree::Document::parse(&opf).unwrap()).authors,
            [
                "Randall Munroe",
                "Penn & Teller",
                "Pratchett, Terry & Gaiman, Neil"
            ]
        );
    }

    #[test]
    fn descriptions_become_plain_paragraphs() {
        let html = "<div><p>One &amp; <b>two</b>.</p>\n<p>  Three\n four. </p><p><img alt=\"x\" src=\"a.jpg\"/></p></div>";
        assert_eq!(
            plain_text(html).as_deref(),
            Some("One & two.\n\nThree four.")
        );
        let plain = "First line\r\ngoes on.\r\n\r\nSecond & last.";
        assert_eq!(
            plain_text(plain).as_deref(),
            Some("First line goes on.\n\nSecond & last.")
        );
        assert_eq!(plain_text(" <p> </p> "), None);
        let cases = [
            ("Line one.<br>Line two.", "Line one.\nLine two."),
            (
                "<b>Bold</b> intro<br/><br/>Next para",
                "Bold intro\n\nNext para",
            ),
            ("<p>A<br/><br/>B</p>", "A\n\nB"),
            // Loose text keeps its place among the blocks.
            (
                "Intro loose text.<p>Para one.</p>",
                "Intro loose text.\n\nPara one.",
            ),
            (
                "<div><h3>Title</h3>Some loose text</div>",
                "Title\n\nSome loose text",
            ),
            ("<script>alert(1)</script><style>p{}</style>Hello", "Hello"),
            // Not HTML: a stray "<" doesn't cut the text.
            ("Rated <18 and x<y", "Rated <18 and x<y"),
        ];
        for (from, to) in cases {
            assert_eq!(plain_text(from).as_deref(), Some(to), "{from}");
        }
    }

    #[test]
    fn contents_entries_link_to_their_chapters() {
        let dir = std::env::temp_dir().join(format!("earmark-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("links.epub");
        // Shaped like a real contents page: each entry a paragraph that is one link, a
        // chapter number and title split by a <br/>.
        let contents = r#"<html><body><h1 id="t">CONTENTS</h1><p><a href="ch%201.xhtml#w%20rap">Wrapped</a></p><p><a href="ch%201.xhtml#anchor">Anchored</a></p><p class="ct"><a href="ch%201.xhtml"><span class="CN">CHAPTER ONE</span><br/>Openings</a></p><p><a href="ch%201.xhtml#s2">A Second Part</a></p><p><a href="ch%201.xhtml#nowhere">Lost</a></p><p><a href="https://example.com/">Elsewhere</a></p><p>Read <a href="ch%201.xhtml">this</a> first.</p></body></html>"#;
        let files = [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            (
                "OEBPS/content.opf",
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest><item id="t" href="xhtml/toc.xhtml" media-type="application/xhtml+xml"/><item id="c" href="xhtml/ch%201.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="t"/><itemref idref="c"/></spine></package>"#,
            ),
            ("OEBPS/xhtml/toc.xhtml", contents),
            (
                "OEBPS/xhtml/ch 1.xhtml",
                r##"<html><body><h2><a href="toc.xhtml#t">Openings</a></h2><p>One.</p><div><p id="s2">Two.</p></div><div id="w rap"><h3>Three</h3></div><p><a id="anchor"></a></p><p>Four.</p></body></html>"##,
            ),
        ];
        write_zip(&path, files.map(|(n, b)| (n, b.as_bytes())));
        let book = read_epub(&path).unwrap();
        let id = |text: &str| {
            book.blocks
                .iter()
                .find(|b| b.text == text)
                .map(|b| b.id.to_string())
        };
        let link = |text: &str| {
            book.blocks
                .iter()
                .find(|b| b.text == text)
                .and_then(|b| b.link.clone())
        };
        assert_eq!(link("CHAPTER ONE Openings"), id("Openings"));
        assert_eq!(
            link("A Second Part"),
            id("Two."),
            "the block holding the fragment"
        );
        assert_eq!(
            link("Lost"),
            id("Openings"),
            "an unknown fragment: the file's start"
        );
        assert_eq!(link("Elsewhere"), None, "out of the book");
        assert_eq!(
            link("Wrapped"),
            id("Three"),
            "an id on a wrapper (and percent-encoded)"
        );
        assert_eq!(
            link("Anchored"),
            id("Four."),
            "an empty anchor: the next block"
        );
        assert_eq!(
            link("Openings"),
            None,
            "a heading's back-link stays a heading"
        );
        assert_eq!(link("Read this first."), None, "a link inside prose");
        std::fs::remove_dir_all(dir).ok();
    }

    /// EPUB 3's nav and EPUB 2's NCX give the same entries: titles, nesting (the notes'
    /// sections inside Notes) and the block each goes to, by file and fragment.
    #[test]
    fn reads_the_books_own_table_of_contents() {
        let dir = std::env::temp_dir().join(format!("earmark-nav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chapters = r#"<html><body><h1>One</h1><p>Text.</p><h1 id="two">Two</h1><p>More.</p></body></html>"#;
        let notes = r#"<html><body><h1>Notes</h1><h2 id="n1">Chapter 1</h2><p>A note.</p><h2 id="n2">Chapter 2</h2><p>Another.</p></body></html>"#;
        let nav = r##"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
            <nav epub:type="landmarks"><ol><li><a href="text/notes.xhtml">Landmark</a></li></ol></nav>
            <nav epub:type="toc"><ol>
              <li><a href="text/ch.xhtml?v=1">One</a></li>
              <li><a href="/OEBPS/text/ch.xhtml#two"> Two
                </a></li>
              <li><a href="text/ch.xhtml#gone">Lost</a></li>
              <li><a href="text/notes.xhtml">Notes</a></li>
              <li><a href="text/notes.xhtml">Endnotes</a><ol>
                <li><a href="text/notes.xhtml#n1">Chapter 1</a></li>
                <li><span>Unlinked</span><ol><li><a href="text/notes.xhtml#n2">Chapter 2</a></li></ol></li>
              </ol></li>
              <li><a href="https://example.com/">Elsewhere</a></li>
              <li><a href="text/missing.xhtml">Missing</a></li>
            </ol></nav></body></html>"##;
        let ncx = r#"<?xml version="1.0"?><!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd"><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>
            <navPoint id="a"><navLabel><text>One</text></navLabel><content src="text/ch.xhtml"/></navPoint>
            <navPoint id="b"><navLabel><text> Two </text></navLabel><content src="text/ch.xhtml#two"/></navPoint>
            <navPoint id="l"><navLabel><text>Lost</text></navLabel><content src="text/ch.xhtml#gone"/></navPoint>
            <navPoint id="c"><navLabel><text>Notes</text></navLabel><content src="text/notes.xhtml"/></navPoint>
            <navPoint id="c2"><navLabel><text>Endnotes</text></navLabel><content src="text/notes.xhtml"/>
              <navPoint id="d"><navLabel><text>Chapter 1</text></navLabel><content src="text/notes.xhtml#n1"/></navPoint>
              <navPoint id="e"><navLabel><text>Chapter 2</text></navLabel><content src="text/notes.xhtml#n2"/></navPoint>
            </navPoint></navMap></ncx>"#;
        let opf = |nav_item: &str, spine_attr: &str| {
            format!(
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest>{nav_item}<item id="c" href="text/ch.xhtml" media-type="application/xhtml+xml"/><item id="n" href="text/notes.xhtml" media-type="application/xhtml+xml"/></manifest><spine{spine_attr}><itemref idref="c"/><itemref idref="n"/></spine></package>"#
            )
        };
        let epub3 = opf(
            r#"<item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>"#,
            "",
        );
        let ncx_item = r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#;
        let epub2 = opf(ncx_item, r#" toc="ncx""#);
        // A nav without contents (landmarks only) gives way to the NCX.
        let both = opf(
            &format!(
                r#"{ncx_item}<item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>"#
            ),
            r#" toc="ncx""#,
        );
        let landmarks = r#"<html><body><nav epub:type="landmarks"><ol><li><a href="text/notes.xhtml">Notes</a></li></ol></nav></body></html>"#;
        // The nav's unlinked <span> entry is left out, and what's inside it is top-level.
        for (name, opf, nav_text, ncx_text, deepest) in [
            ("nav.epub", &epub3, nav, "", 0),
            ("ncx.epub", &epub2, "", ncx, 1),
            ("both.epub", &both, landmarks, ncx, 1),
        ] {
            let path = dir.join(name);
            let files = [
                ("mimetype", "application/epub+zip"),
                ("META-INF/container.xml", CONTAINER),
                ("OEBPS/content.opf", opf.as_str()),
                ("OEBPS/nav.xhtml", nav_text),
                ("OEBPS/toc.ncx", ncx_text),
                ("OEBPS/text/ch.xhtml", chapters),
                ("OEBPS/text/notes.xhtml", notes),
            ];
            write_zip(&path, files.map(|(n, b)| (n, b.as_bytes())));
            let book = read_epub(&path).unwrap();
            let toc: Vec<_> = book
                .toc
                .iter()
                .map(|e| {
                    (
                        e.title.as_str(),
                        e.depth,
                        book.blocks[e.block].text.as_str(),
                    )
                })
                .collect();
            assert_eq!(
                toc,
                [
                    ("One", 0, "One"),
                    ("Two", 0, "Two"),
                    ("Notes: Endnotes", 0, "Notes"),
                    ("Chapter 1", 1, "Chapter 1"),
                    ("Chapter 2", deepest, "Chapter 2"),
                ],
                "{name}"
            );
        }
        std::fs::remove_dir_all(dir).ok();
        // An NCX declaring its own entities isn't read: they could expand without end.
        let hostile = r#"<?xml version="1.0"?><!DOCTYPE ncx [<!ENTITY a "aaaa">]><ncx><navMap><navPoint><navLabel><text>&a;</text></navLabel><content src="a.xhtml"/></navPoint></navMap></ncx>"#;
        assert_eq!(ncx_entries(hostile), []);
    }

    #[test]
    fn reads_tiny_epub() {
        let dir = std::env::temp_dir().join(format!("earmark-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tiny.epub");
        let files = [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            (
                "OEBPS/content.opf",
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:language>en-GB</dc:language><dc:title> Unruly </dc:title><dc:creator>David Mitchell</dc:creator><dc:identifier>9781405953207</dc:identifier><dc:identifier/><dc:description>&lt;p&gt;Hi.&lt;/p&gt;</dc:description></metadata><manifest><item id="c1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/><item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c2"/><itemref idref="c1"/></spine></package>"#,
            ),
            (
                "OEBPS/text/ch 1.xhtml",
                "<html><body><p>One &amp; only.</p></body></html>",
            ),
            (
                "OEBPS/text/ch2.xhtml",
                r#"<html><body><h2>Two</h2><p>Para.</p><p><img src="../img/a.jpg"/></p></body></html>"#,
            ),
        ];
        write_zip(&path, files.map(|(n, b)| (n, b.as_bytes())));
        let book = read_epub(&path).unwrap();
        assert_eq!(
            book.spine,
            ["OEBPS/text/ch2.xhtml", "OEBPS/text/ch 1.xhtml"]
        );
        let t: Vec<_> = book
            .blocks
            .iter()
            .map(|b| (b.id.spine, b.text.as_str()))
            .collect();
        assert_eq!(t, [(0, "Two"), (0, "Para."), (0, ""), (1, "One & only.")]);
        assert_eq!(book.language(), "en");
        assert!(book.toc.is_empty(), "no navigation document");
        assert_eq!(read_language(&path).unwrap(), "en");
        assert_eq!(
            read_metadata(&path).unwrap(),
            Metadata {
                title: Some("Unruly".into()),
                authors: vec!["David Mitchell".into()],
                identifiers: vec!["9781405953207".into()],
                author_sort: None,
                description: Some("<p>Hi.</p>".into()),
                ..Metadata::default()
            }
        );
        assert_eq!(
            book.blocks[2].kind,
            Kind::Image {
                href: "OEBPS/img/a.jpg".into()
            }
        );
        assert_eq!(
            (&book.blocks[0].kind, &book.blocks[1].kind),
            (&Kind::Heading, &Kind::Text)
        );
        let mut zip = Archive::open(&path).unwrap();
        assert_eq!(
            zip.read("OEBPS/text/ch 1.xhtml").unwrap(),
            b"<html><body><p>One &amp; only.</p></body></html>"
        );
        assert!(zip.read("OEBPS/nope.jpg").is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    /// `META-INF/container.xml` naming `OEBPS/content.opf`.
    const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    fn write_zip<'a>(path: &Path, files: impl IntoIterator<Item = (&'a str, &'a [u8])>) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn reads_the_declared_cover() {
        let dir = std::env::temp_dir().join(format!("earmark-cover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // An EPUB whose OPF has `manifest` and `meta`, holding a cover and another image.
        let epub = |name: &str, manifest: &str, meta: &str| {
            let path = dir.join(name);
            let opf = format!(
                r#"<package version="3.0"><metadata>{meta}</metadata><manifest>{manifest}</manifest></package>"#
            );
            write_zip(
                &path,
                [
                    (
                        "META-INF/container.xml",
                        &br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#[..],
                    ),
                    ("OEBPS/content.opf", opf.as_bytes()),
                    ("OEBPS/img/cover.jpg", b"COVER"),
                    ("OEBPS/img/other.jpg", b"OTHER"),
                ],
            );
            read_cover(&path).unwrap()
        };
        // EPUB 3's property wins over an EPUB 2 meta naming another image.
        let epub3 = epub(
            "3.epub",
            r#"<item id="o" href="img/other.jpg"/><item id="c" href="img/cover.jpg" properties="svg cover-image"/>"#,
            r#"<meta name="cover" content="o"/>"#,
        );
        assert_eq!(epub3.as_deref(), Some(&b"COVER"[..]));
        let epub2 = epub(
            "2.epub",
            r#"<item id="o" href="img/other.jpg"/><item id="cov" href="img/cover.jpg"/>"#,
            r#"<meta name="cover" content="cov"/>"#,
        );
        assert_eq!(epub2.as_deref(), Some(&b"COVER"[..]));
        // Images, but none declared the cover.
        let none = epub(
            "none.epub",
            r#"<item id="c" href="img/cover.jpg"/>"#,
            r#"<meta name="author" content="c"/>"#,
        );
        assert_eq!(none, None);
        // A cover that inflates past the cap is an error, not a gigabyte read.
        let big = vec![0; MAX_ENTRY as usize + 1];
        let path = dir.join("big.epub");
        write_zip(
            &path,
            [
                (
                    "META-INF/container.xml",
                    &br#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#[..],
                ),
                (
                    "c.opf",
                    br#"<package><manifest><item href="c.jpg" properties="cover-image"/></manifest></package>"#,
                ),
                ("c.jpg", &big),
            ],
        );
        assert!(read_cover(&path).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn notes_are_read_at_their_reference() {
        let dir = std::env::temp_dir().join(format!("earmark-notes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.epub");
        let files = [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            (
                "OEBPS/content.opf",
                r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest><item id="c" href="ch.xhtml" media-type="application/xhtml+xml"/><item id="n" href="notes.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c"/><itemref idref="n"/></spine></package>"#,
            ),
            (
                "OEBPS/ch.xhtml",
                r#"<html><body><p>Zeus <a epub:type="noteref" href="notes.xhtml#n1">1</a> ruled. Hera<sup><a epub:type="noteref" href="notes.xhtml#n2">2</a></sup> too. See <a href="notes.xhtml#n3">here</a> and <a epub:type="noteref" href="notes.xhtml#n4">4</a>.</p></body></html>"#,
            ),
            (
                "OEBPS/notes.xhtml",
                r#"<html><body><aside epub:type="footnote" id="n1"><p>One.</p><p>Two.</p><p><a href="ch.xhtml">↩</a></p></aside><aside role="doc-footnote" id="n2"><p>Three.</p></aside><aside epub:type="endnote" id="n4"><p>Four.</p></aside><p id="n3">Not a note.</p></body></html>"#,
            ),
        ];
        write_zip(&path, files.map(|(n, b)| (n, b.as_bytes())));
        let book = read_epub(&path).unwrap();
        let read_at: Vec<_> = book
            .blocks
            .iter()
            .map(|b| (b.text.as_str(), b.read_at))
            .collect();
        // Where each reference sits in the paragraph's norm: after "zeus", after "...hera".
        assert_eq!(
            read_at,
            [
                ("Zeus 1 ruled. Hera too. See here and 4.", None),
                ("One.", Some((0, 4))),
                ("Two.", Some((0, 4))),
                // After a note ending in a back-link only, at its own reference.
                ("Three.", Some((0, 19))),
                // An endnote stays where it's printed.
                ("Four.", None),
                ("Not a note.", None),
            ]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// `EARMARK_SAMPLES=/path/to/samples cargo test -p text real_samples -- --nocapture`
    /// reads every `<dir>/*/*.epub`. Skipped (passes) when unset.
    #[test]
    fn real_samples() {
        let Ok(root) = std::env::var("EARMARK_SAMPLES") else {
            return;
        };
        for dir in std::fs::read_dir(root).unwrap().flatten() {
            for f in std::fs::read_dir(dir.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                if f.path().extension().is_some_and(|e| e == "epub") {
                    let book = read_epub(&f.path()).unwrap();
                    let images = book
                        .blocks
                        .iter()
                        .filter(|b| matches!(b.kind, Kind::Image { .. }))
                        .count();
                    let notes = book.blocks.iter().filter(|b| b.read_at.is_some()).count();
                    println!(
                        "{}: {} spine, {} blocks, {images} images, {notes} read at a reference",
                        f.path().display(),
                        book.spine.len(),
                        book.blocks.len()
                    );
                    assert!(book.blocks.len() > 100);
                }
            }
        }
    }

    #[test]
    fn href_resolution() {
        assert_eq!(
            resolve_href("OEBPS", "../Text/a%20b.html#x"),
            "Text/a b.html"
        );
        assert_eq!(resolve_href("", "a.html"), "a.html");
    }
}
