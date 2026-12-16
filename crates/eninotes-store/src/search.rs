//! Full-text search over titles and bodies (FR-SR-01 to 03).

use sqlx::Row;
use uuid::Uuid;

use super::{Result, Store, parse_id};

const MAX_HITS: i64 = 100;
/// What `highlight` and `snippet` are told to wrap each match in.
const MATCH_START: char = '\x02';
const MATCH_END: char = '\x03';

/// A piece of a result text; the matched pieces are highlighted.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    pub text: String,
    pub matched: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub note_id: Uuid,
    pub notebook_id: Uuid,
    pub notebook_name: String,
    pub title: Vec<Fragment>,
    pub snippet: Vec<Fragment>,
}

impl Store {
    /// The best matches for every word of `query`, in all notebooks or one.
    pub fn search(&self, query: &str, notebook: Option<Uuid>) -> Result<Vec<SearchHit>> {
        let Some(query) = match_expression(query) else {
            return Ok(Vec::new());
        };
        let notebook = notebook.map(|id| id.to_string());
        self.run(async {
            let rows = sqlx::query(
                "SELECT n.id, n.notebook_id, b.name,
                        highlight(notes_fts, 0, char(2), char(3)) AS title,
                        snippet(notes_fts, 1, char(2), char(3), '…', 12) AS snippet
                 FROM notes_fts
                 JOIN notes n ON n.seq = notes_fts.rowid
                 JOIN notebooks b ON b.id = n.notebook_id
                 WHERE notes_fts MATCH ?1 AND n.deleted_at IS NULL
                   AND (?2 IS NULL OR n.notebook_id = ?2)
                 ORDER BY rank LIMIT ?3",
            )
            .bind(query)
            .bind(notebook)
            .bind(MAX_HITS)
            .fetch_all(&self.pool)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok(SearchHit {
                        note_id: parse_id(row.try_get("id")?)?,
                        notebook_id: parse_id(row.try_get("notebook_id")?)?,
                        notebook_name: row.try_get("name")?,
                        title: fragments(row.try_get("title")?),
                        snippet: fragments(row.try_get("snippet")?),
                    })
                })
                .collect()
        })
    }
}

/// Quotes every word, so nothing the user types is read as FTS5 syntax, and
/// matches it as a prefix. `None` if there is no word to look for.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Splits a text at the match markers.
fn fragments(text: &str) -> Vec<Fragment> {
    let fragment = |text: &str, matched| Fragment {
        text: text.to_owned(),
        matched,
    };
    let mut parts = text.split(MATCH_START);
    let mut out = vec![fragment(parts.next().unwrap_or_default(), false)];
    for part in parts {
        match part.split_once(MATCH_END) {
            Some((hit, rest)) => out.extend([fragment(hit, true), fragment(rest, false)]),
            None => out.push(fragment(part, false)),
        }
    }
    out.retain(|f| !f.text.is_empty());
    out
}
