//! The library in SQLite: paired books and their (mapped) file paths.

use std::{collections::HashSet, path::Path};

use rusqlite::{Connection, params};
use types::{LibraryBook, LibraryStatus};

/// A paired book as sync stores it.
pub struct Book {
    pub id: String,
    pub title: String,
    pub author: String,
    pub ebook_files: Vec<String>,
    pub audiobook_files: Vec<String>,
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS books (
           id TEXT PRIMARY KEY,
           title TEXT NOT NULL,
           author TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS files (
           book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
           media_type TEXT NOT NULL CHECK (media_type IN ('ebook', 'audiobook')),
           path TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS files_by_book ON files (book_id, media_type);",
    )?;
    Ok(conn)
}

/// Makes the library match `books`: upserts them and deletes books that are gone.
pub fn replace_library(conn: &mut Connection, books: &[Book]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let keep: HashSet<&str> = books.iter().map(|b| b.id.as_str()).collect();
    let existing: Vec<String> = tx
        .prepare("SELECT id FROM books")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    // Files are derived from Chaptarr on every sync, so they're simply rewritten.
    tx.execute("DELETE FROM files", [])?;
    {
        let mut delete = tx.prepare("DELETE FROM books WHERE id = ?1")?;
        for id in existing.iter().filter(|id| !keep.contains(id.as_str())) {
            delete.execute([id])?;
        }
        let mut upsert = tx.prepare(
            "INSERT INTO books (id, title, author) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET title = excluded.title, author = excluded.author",
        )?;
        let mut file =
            tx.prepare("INSERT INTO files (book_id, media_type, path) VALUES (?1, ?2, ?3)")?;
        for b in books {
            upsert.execute(params![b.id, b.title, b.author])?;
            for (media_type, paths) in
                [("ebook", &b.ebook_files), ("audiobook", &b.audiobook_files)]
            {
                for path in paths {
                    file.execute(params![b.id, media_type, path])?;
                }
            }
        }
    }
    tx.commit()
}

/// The library, books with more files first, then by title.
pub fn library(conn: &Connection) -> rusqlite::Result<Vec<LibraryBook>> {
    conn.prepare(
        "SELECT id, title, author,
           EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'ebook') AS e,
           EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'audiobook') AS a
         FROM books ORDER BY e + a DESC, title COLLATE NOCASE",
    )?
    .query_map([], |r| {
        Ok(LibraryBook {
            id: r.get(0)?,
            title: r.get(1)?,
            author: r.get(2)?,
            progress: 0,
            status: LibraryStatus::from_files(r.get(3)?, r.get(4)?),
            chapters: Vec::new(),
        })
    })?
    .collect()
}

#[cfg(test)]
pub fn book(id: &str, ebook: &[&str], audiobook: &[&str]) -> Book {
    let paths = |p: &[&str]| p.iter().map(|s| s.to_string()).collect();
    Book {
        id: id.into(),
        title: id.to_uppercase(),
        author: "Author".into(),
        ebook_files: paths(ebook),
        audiobook_files: paths(audiobook),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(conn: &Connection) -> Vec<(String, String, LibraryStatus)> {
        library(conn)
            .unwrap()
            .into_iter()
            .map(|b| (b.id, b.title, b.status))
            .collect()
    }

    #[test]
    fn upserts_and_deletes() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                book("a", &["/a.epub"], &["/a1.mp3", "/a2.mp3"]),
                book("b", &[], &[]),
            ],
        )
        .unwrap();
        assert_eq!(
            summary(&conn),
            [
                ("a".into(), "A".into(), LibraryStatus::Imported),
                ("b".into(), "B".into(), LibraryStatus::Wanted),
            ]
        );

        let mut a = book("a", &["/a.epub"], &[]);
        a.title = "A renamed".into();
        replace_library(&mut conn, &[a, book("c", &[], &["/c.m4b"])]).unwrap();
        assert_eq!(
            summary(&conn),
            [
                (
                    "a".into(),
                    "A renamed".into(),
                    LibraryStatus::AudiobookMissing
                ),
                ("c".into(), "C".into(), LibraryStatus::EbookMissing),
            ]
        );
        let files: i64 = conn
            .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(files, 2);
    }
}
