//! Notes as folders of `.md` files (FR-ST-02, FR-ST-03).
//!
//! Exporting and then importing is not lossless. A title is kept only as the
//! file name: trimmed, at most 100 characters, with `<>:"/\|?*` and control
//! characters turned into `-`, trailing dots and spaces removed, device names
//! prefixed with `_`, and an empty title written as `Sin título`. Notes with
//! the same title come back as `Título (2)`, `Título (3)`. Pinning and board
//! order are not exported: imported notes sit on the board in file name order.

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use eninotes_core::note::{BodySize, MAX_BODY_BYTES, MAX_TITLE_CHARS, body_size};
use uuid::Uuid;

use crate::{
    store::{Result, Store},
    strings,
};

/// Leaves room under the Windows path limit for the folders above.
const MAX_NAME_CHARS: usize = 100;

#[derive(Debug, Default)]
pub struct ImportReport {
    pub imported: usize,
    /// Names of the files that were too large or not UTF-8.
    pub skipped: Vec<String>,
}

/// A title as a file name Windows accepts.
///
/// The only place a title is kept on export: what this changes does not come
/// back on import.
pub fn file_name(title: &str) -> String {
    let forbidden = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    let name: String = title
        .trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .map(|c| if forbidden(c) { '-' } else { c })
        .collect();
    // Windows drops trailing dots and spaces.
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() {
        strings::UNTITLED.to_owned()
    } else if is_device(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// How es-ES orders text: accents only break ties, and "ñ" is a letter of its
/// own between "n" and "o".
fn spanish_key(text: &str) -> (Vec<(u32, u8)>, String) {
    let lower = text.to_lowercase();
    let letters = lower
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => ('a', 0),
            'é' | 'è' | 'ë' | 'ê' => ('e', 0),
            'í' | 'ì' | 'ï' | 'î' => ('i', 0),
            'ó' | 'ò' | 'ö' | 'ô' => ('o', 0),
            'ú' | 'ù' | 'ü' | 'û' => ('u', 0),
            'ñ' => ('n', 1),
            other => (other, 0),
        })
        .map(|(letter, after)| (u32::from(letter), after))
        .collect();
    (letters, lower)
}

/// `CON`, `NUL`, `COM1`... name devices on Windows, whatever the extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && n.chars().all(|c| matches!(c, '1'..='9')))
        })
}

/// Writes one notebook, or all of them, as a folder each under `folder`.
/// Returns how many notes were written. Nothing is overwritten.
/// Only the body goes in each file; pinning and order are not kept.
pub fn export(store: &Store, notebook: Option<Uuid>, folder: &Path) -> Result<usize> {
    let mut written = 0;
    for entry in store.notebooks()? {
        if notebook.is_some_and(|id| id != entry.id) {
            continue;
        }
        let (target, ()) = create_free(folder, &file_name(&entry.name), "", |path| {
            fs::create_dir(path)
        })?;
        for note in store.notes(entry.id)? {
            let (_, mut file) = create_free(&target, &file_name(&note.title), ".md", create_file)?;
            file.write_all(note.body.as_bytes())?;
            written += 1;
        }
    }
    Ok(written)
}

fn create_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Creates `name`, or `name (2)`, `name (3)`..., whichever is not taken.
fn create_free<T>(
    folder: &Path,
    name: &str,
    extension: &str,
    create: impl Fn(&Path) -> std::io::Result<T>,
) -> std::io::Result<(PathBuf, T)> {
    let mut number = 1;
    loop {
        let path = if number == 1 {
            folder.join(format!("{name}{extension}"))
        } else {
            folder.join(format!("{name} ({number}){extension}"))
        };
        match create(&path) {
            Ok(created) => return Ok((path, created)),
            // Only a name already taken is worth another try.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Adds every `.md` file directly in `folder` to a notebook.
///
/// The title is the file name without `.md`, cut to `MAX_TITLE_CHARS`. Files
/// that cannot be read, are too large or are not UTF-8 are skipped and listed.
/// All the notes go in one transaction: if any fails, none is added.
pub fn import(store: &Store, notebook: Uuid, folder: &Path) -> Result<ImportReport> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let markdown = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if markdown && path.is_file() {
            files.push(path);
        }
    }
    // Each note goes on top, so the last name is added first.
    files.sort_by_cached_key(|path| spanish_key(&path.to_string_lossy()));
    let mut skipped = Vec::new();
    // Read one at a time, as the notes are written.
    let notes = files.iter().rev().filter_map(|path| {
        let Some(body) = read_body(path) else {
            let name = path.file_name().unwrap_or_default();
            skipped.push(name.to_string_lossy().into_owned());
            return None;
        };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        Some((stem.chars().take(MAX_TITLE_CHARS).collect(), body))
    });
    let imported = store.create_notes(notebook, notes)?;
    skipped.reverse();
    Ok(ImportReport { imported, skipped })
}

/// The text of a file, if it can be a note.
fn read_body(path: &Path) -> Option<String> {
    // Do not read what cannot fit even once its line endings are shortened.
    if fs::metadata(path).ok()?.len() > 2 * MAX_BODY_BYTES as u64 + 3 {
        return None;
    }
    let text = String::from_utf8(fs::read(path).ok()?).ok()?;
    let body = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n");
    (body_size(&body) != BodySize::TooLarge).then_some(body)
}
