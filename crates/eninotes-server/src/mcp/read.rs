//! Listing, searching and reading notes with the key (SRS 8.2).

use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use eninotes_proto::{McpNote, McpNoteSummary, McpNotebook, McpTool};
use serde::Deserialize;
use utoipa::IntoParams;

use super::{access, key::McpClient};
use crate::{
    AppState,
    error::{ApiError, BadRequest, Forbidden, NotFound, Unauthorized},
};

const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 50;
const MAX_QUERY_CHARS: usize = 200;
const MAX_WORDS: usize = 10;
const SNIPPET_CHARS: usize = 200;
const SNIPPET_LEAD: usize = 60;
/// How many characters of each note's body are examined to place a snippet.
const SNIPPET_SCAN_CHARS: usize = 65_536;

/// The notebooks the key can read, in the sidebar's order.
#[utoipa::path(
    get,
    path = "/v1/notebooks",
    summary = "List the notebooks",
    security(("api_key" = [])),
    responses((status = 200, description = "The notebooks", body = Vec<McpNotebook>), Unauthorized, Forbidden),
)]
pub(super) async fn notebooks(
    client: McpClient,
    State(state): State<AppState>,
) -> Result<Json<Vec<McpNotebook>>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::ListNotebooks).await?;
    let rows: Vec<(String, String, bool, i64)> = sqlx::query_as(
        "SELECT b.id, b.name, b.is_default, COUNT(n.id)
         FROM notebooks b
         LEFT JOIN notes n ON n.notebook_id = b.id AND n.deleted_at IS NULL
         WHERE b.user_id = ? AND b.deleted_at IS NULL
         GROUP BY b.id, b.name, b.is_default, b.position
         ORDER BY b.position, b.id",
    )
    .bind(&client.user)
    .fetch_all(&mut *connection)
    .await?;
    let notebooks = rows
        .into_iter()
        .filter(|(id, ..)| access::can_read(&settings, id))
        .map(|(id, name, is_default, note_count)| McpNotebook {
            writable: access::can_write(&settings, &id),
            id,
            name,
            is_default,
            note_count,
        })
        .collect();
    Ok(Json(notebooks))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct Search {
    /// Only notes of this notebook.
    notebook: Option<String>,
    /// Words that must all appear in the title or the body.
    #[serde(default)]
    q: String,
    /// At most this many notes, from 1 to 50 (default 20).
    limit: Option<i64>,
}

/// A `LIKE` pattern that matches `word` literally.
fn pattern(word: &str) -> String {
    let escaped = word
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Emits `c` without its case and accents.
///
/// The table approximates `utf8mb4_0900_ai_ci` for the Latin alphabet; it only places the
/// snippet, which notes match is still decided by `LIKE`.
fn fold(c: char, mut emit: impl FnMut(char)) {
    for l in c.to_lowercase() {
        let plain = match l {
            '\u{0300}'..='\u{036F}' => continue,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ĥ' | 'ħ' => 'h',
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ĵ' => 'j',
            'ķ' => 'k',
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' => 's',
            'ţ' | 'ť' | 'ŧ' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ŵ' => 'w',
            'ý' | 'ÿ' | 'ŷ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            'ß' => {
                emit('s');
                emit('s');
                continue;
            }
            'æ' => {
                emit('a');
                emit('e');
                continue;
            }
            'œ' => {
                emit('o');
                emit('e');
                continue;
            }
            'þ' => {
                emit('t');
                emit('h');
                continue;
            }
            other => other,
        };
        emit(plain);
    }
}

/// The part of `body` that starts shortly before the first appearance of `word`.
fn snippet(body: &str, word: &str) -> String {
    let mut needle = String::new();
    for c in word.chars() {
        fold(c, |f| needle.push(f));
    }
    let mut folded = String::new();
    for c in body.chars().take(SNIPPET_SCAN_CHARS) {
        fold(c, |f| folded.push(f));
    }
    let start = match folded.find(needle.as_str()) {
        Some(at) if !needle.is_empty() => {
            // The character of `body` whose folding covers byte `at` of `folded`.
            let mut end = 0;
            body.chars()
                .take(SNIPPET_SCAN_CHARS)
                .position(|c| {
                    fold(c, |f| end += f.len_utf8());
                    end > at
                })
                .map_or(0, |index| index.saturating_sub(SNIPPET_LEAD))
        }
        _ => 0,
    };
    body.chars().skip(start).take(SNIPPET_CHARS).collect()
}

/// The most recently changed notes the key can read, narrowed by the search.
#[utoipa::path(
    get,
    path = "/v1/notes",
    summary = "List or search notes",
    security(("api_key" = [])),
    params(Search),
    responses((status = 200, description = "The notes", body = Vec<McpNoteSummary>), BadRequest, Unauthorized, Forbidden),
)]
pub(super) async fn notes(
    client: McpClient,
    State(state): State<AppState>,
    search: Result<Query<Search>, QueryRejection>,
) -> Result<Json<Vec<McpNoteSummary>>, ApiError> {
    let bad = |detail: String| ApiError::new(StatusCode::BAD_REQUEST, detail);
    let Query(search) = search.map_err(|rejection| bad(rejection.body_text()))?;
    if search.q.chars().count() > MAX_QUERY_CHARS {
        return Err(bad("`q` is longer than 200 characters".to_owned()));
    }
    let limit = match search.limit {
        None => DEFAULT_LIMIT,
        Some(limit) if limit >= 1 => limit.min(MAX_LIMIT),
        Some(_) => return Err(bad("`limit` must be at least 1".to_owned())),
    };
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::SearchNotes).await?;
    if let Some(notebook) = &search.notebook {
        access::require_read(&settings, notebook)?;
    }
    let words: Vec<&str> = search.q.split_whitespace().take(MAX_WORDS).collect();

    // `LOCATE` ignores accents of a different byte length before MySQL 9.0 (Bug #113933), so
    // the snippet is placed in Rust; `LIKE` is fine. Only the first `SNIPPET_SCAN_CHARS`
    // characters are examined: a word further on leaves the snippet at the start of the note,
    // while `LIKE` still searches the whole body.
    let length = if words.is_empty() {
        SNIPPET_CHARS
    } else {
        SNIPPET_SCAN_CHARS
    };
    let mut sql = format!(
        "SELECT n.id, n.notebook_id, n.title, SUBSTRING(n.body, 1, {length}), n.updated_at
         FROM notes n
         LEFT JOIN mcp_restrictions r
             ON r.user_id = n.user_id AND r.notebook_id = n.notebook_id
         WHERE n.user_id = ? AND n.deleted_at IS NULL AND COALESCE(r.can_read, TRUE)",
    );
    if search.notebook.is_some() {
        sql.push_str(" AND n.notebook_id = ?");
    }
    for _ in &words {
        sql.push_str(" AND (n.title LIKE ? OR n.body LIKE ?)");
    }
    sql.push_str(" ORDER BY n.updated_at DESC, n.id DESC LIMIT ?");
    // Only fixed text is added to the statement; every value is bound.
    let mut query =
        sqlx::query_as::<_, (String, String, String, String, String)>(sqlx::AssertSqlSafe(sql))
            .bind(&client.user);
    if let Some(notebook) = &search.notebook {
        query = query.bind(notebook);
    }
    for word in &words {
        query = query.bind(pattern(word)).bind(pattern(word));
    }
    let rows = query.bind(limit).fetch_all(&mut *connection).await?;
    let notes = rows
        .into_iter()
        .map(
            |(id, notebook_id, title, text, updated_at)| McpNoteSummary {
                id,
                notebook_id,
                title,
                snippet: match words.first() {
                    Some(word) => snippet(&text, word),
                    None => text,
                },
                updated_at,
            },
        )
        .collect();
    Ok(Json(notes))
}

/// The title and body of one note.
#[utoipa::path(
    get,
    path = "/v1/notes/{id}",
    summary = "Read one note",
    security(("api_key" = [])),
    params(("id" = String, Path, description = "The note")),
    responses((status = 200, description = "The note", body = McpNote), Unauthorized, Forbidden, NotFound),
)]
pub(super) async fn note(
    client: McpClient,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<McpNote>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::GetNote).await?;
    let (id, notebook_id, title, body, updated_at): (String, String, String, String, String) =
        sqlx::query_as(
            "SELECT id, notebook_id, title, body, updated_at FROM notes
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&id)
        .bind(&client.user)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such note"))?;
    access::require_read(&settings, &notebook_id)?;
    Ok(Json(McpNote {
        id,
        notebook_id,
        title,
        body,
        updated_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The characters of `body` from `start`, as long as a snippet can be.
    fn from(body: &str, start: usize) -> String {
        body.chars().skip(start).take(SNIPPET_CHARS).collect()
    }

    /// The character index of the first `found` in `body`.
    fn position(body: &str, found: &str) -> usize {
        body[..body.find(found).unwrap()].chars().count()
    }

    fn around(middle: &str) -> String {
        "a ".repeat(200) + middle + &"b ".repeat(200) + "fin de la ruta"
    }

    #[test]
    fn places_the_snippet_ignoring_accents() {
        let body = around("el camión azul ");

        let found = snippet(&body, "camion");

        assert!(found.contains("camión"), "{found}");
        assert!(found.chars().count() <= SNIPPET_CHARS);
        assert_eq!(found, from(&body, position(&body, "camión") - SNIPPET_LEAD));
    }

    #[test]
    fn places_the_snippet_ignoring_case() {
        let body = around("el CAMIÓN azul ");

        let found = snippet(&body, "camion");

        assert_eq!(found, from(&body, position(&body, "CAMIÓN") - SNIPPET_LEAD));
    }

    #[test]
    fn places_the_snippet_in_decomposed_text() {
        let body = around("el camio\u{301}n azul ");

        let found = snippet(&body, "camion");

        let start = position(&body, "camio\u{301}n") - SNIPPET_LEAD;
        assert_eq!(found, from(&body, start));
    }

    #[test]
    fn starts_at_the_beginning_when_the_word_is_absent() {
        let body = around("el camión azul ");

        assert_eq!(snippet(&body, "barco"), from(&body, 0));
    }

    #[test]
    fn starts_at_the_beginning_when_the_match_is_near_it() {
        let body = "el camión azul ".to_owned() + &"b ".repeat(200);

        assert_eq!(snippet(&body, "camion"), from(&body, 0));
    }

    #[test]
    fn counts_characters_of_the_body_after_an_expanded_one() {
        let short = "straße camion";
        let long = "straße ".repeat(40) + "camion " + &"b ".repeat(200);

        assert_eq!(snippet(short, "camion"), short);
        let start = position(&long, "camion") - SNIPPET_LEAD;
        assert_eq!(snippet(&long, "camion"), from(&long, start));
    }

    #[test]
    fn ignores_the_word_beyond_the_scanned_prefix() {
        let body = "a ".repeat(SNIPPET_SCAN_CHARS / 2 + 10) + "camion " + &"b ".repeat(200);

        assert_eq!(snippet(&body, "camion"), from(&body, 0));
    }

    #[test]
    fn finds_the_word_that_ends_at_the_scanned_prefix() {
        let body = "a".repeat(SNIPPET_SCAN_CHARS - 6) + "camion" + &"b".repeat(300);

        let start = SNIPPET_SCAN_CHARS - 6 - SNIPPET_LEAD;
        assert_eq!(snippet(&body, "camion"), from(&body, start));
    }

    #[test]
    fn maps_the_match_back_after_multibyte_folded_text() {
        let body = "日本 ".repeat(100) + "el camión azul " + &"b ".repeat(200);

        let start = position(&body, "camión") - SNIPPET_LEAD;
        assert_eq!(snippet(&body, "camion"), from(&body, start));
    }

    #[test]
    fn places_the_snippet_on_a_match_inside_an_expansion() {
        let body = "a ".repeat(100) + "straße " + &"b ".repeat(200);

        let start = position(&body, "ß") - SNIPPET_LEAD;
        assert_eq!(snippet(&body, "sse"), from(&body, start));
    }
}
