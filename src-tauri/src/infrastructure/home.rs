//! Panel „Kontynuuj”, wykrywanie brakujących plików i kolejny tom serii.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::infrastructure::db::map_sql;
use crate::infrastructure::store::{parse_string_list, resolve_path, StorePaths};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinueItem {
    pub book_id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub cover_file: Option<String>,
    /// "audio" albo "ebook".
    pub kind: String,
    /// Plik e-booka do otwarcia w czytniku.
    pub digital_id: Option<String>,
    /// Postęp 0..1.
    pub progress: f64,
    pub last_at: String,
}

fn cover_file(paths: &StorePaths, cover: Option<String>) -> Option<String> {
    cover
        .filter(|value| !value.is_empty())
        .and_then(|value| resolve_path(paths, &value))
        .filter(|path| path.is_file())
        .map(|path| path.display().to_string())
}

/// Ostatnio słuchane i czytane, nieukończone pozycje (najnowsze najpierw, jedna na książkę).
pub fn continue_items(conn: &Connection, paths: &StorePaths, limit: usize) -> Result<Vec<ContinueItem>, String> {
    let mut items: Vec<ContinueItem> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, b.title, b.authors, b.cover_path, a.last_played_at,
                        CASE WHEN a.total_ms > 0 THEN (a.position_ms + COALESCE((SELECT SUM(json_extract(f.value, '$.durationMs')) FROM json_each(a.files_json) f WHERE f.key < a.position_file), 0)) * 1.0 / a.total_ms ELSE 0 END
                 FROM audiobooks a JOIN books b ON b.id = a.book_id
                 WHERE b.deleted_at IS NULL AND a.finished_at IS NULL AND a.last_played_at IS NOT NULL
                   AND (a.position_ms > 0 OR a.position_file > 0)
                 ORDER BY a.last_played_at DESC LIMIT ?1",
            )
            .map_err(map_sql)?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let title: String = row.get(1)?;
                Ok(ContinueItem {
                    book_id: row.get(0)?,
                    authors: parse_string_list(&row.get::<_, String>(2)?, &title),
                    title,
                    cover_file: row.get::<_, Option<String>>(3)?,
                    kind: "audio".into(),
                    digital_id: None,
                    last_at: row.get(4)?,
                    progress: row.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                })
            })
            .map_err(map_sql)?;
        items.extend(rows.filter_map(Result::ok));
    }
    {
        let mut stmt = conn
            .prepare(
                "SELECT b.id, b.title, b.authors, b.cover_path, p.updated_at, COALESCE(p.fraction, 0), d.id
                 FROM ebook_positions p
                 JOIN digital_copies d ON d.id = p.digital_id
                 JOIN book_editions e ON e.id = d.book_edition_id
                 JOIN books b ON b.id = e.book_id
                 WHERE b.deleted_at IS NULL AND COALESCE(p.fraction, 0) > 0 AND COALESCE(p.fraction, 0) < 0.99
                   AND NOT EXISTS (SELECT 1 FROM reading_progress r WHERE r.book_id = b.id AND r.finished_at IS NOT NULL)
                 ORDER BY p.updated_at DESC LIMIT ?1",
            )
            .map_err(map_sql)?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let title: String = row.get(1)?;
                Ok(ContinueItem {
                    book_id: row.get(0)?,
                    authors: parse_string_list(&row.get::<_, String>(2)?, &title),
                    title,
                    cover_file: row.get::<_, Option<String>>(3)?,
                    kind: "ebook".into(),
                    last_at: row.get(4)?,
                    progress: row.get(5)?,
                    digital_id: Some(row.get(6)?),
                })
            })
            .map_err(map_sql)?;
        items.extend(rows.filter_map(Result::ok));
    }
    items.sort_by(|a, b| b.last_at.cmp(&a.last_at));
    let mut seen = BTreeSet::new();
    items.retain(|item| seen.insert(item.book_id.clone()));
    items.truncate(limit);
    for item in &mut items {
        item.cover_file = cover_file(paths, item.cover_file.take());
        item.progress = item.progress.clamp(0.0, 1.0);
    }
    Ok(items)
}

/// Ścieżki plików e-booków i katalogów audiobooków do sprawdzenia (zbierane pod blokadą bazy,
/// sprawdzane już bez niej — dysk zewnętrzny może odpowiadać wolno).
pub fn file_targets(conn: &Connection, paths: &StorePaths) -> Result<Vec<(String, PathBuf, bool)>, String> {
    let mut out = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT e.book_id, d.file_path FROM digital_copies d
             JOIN book_editions e ON e.id = d.book_edition_id JOIN books b ON b.id = e.book_id
             WHERE b.deleted_at IS NULL",
        )
        .map_err(map_sql)?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).map_err(map_sql)?;
    for (book_id, stored) in rows.filter_map(Result::ok) {
        if let Some(path) = resolve_path(paths, &stored) {
            out.push((book_id, path, false));
        }
    }
    let mut stmt = conn
        .prepare("SELECT a.book_id, a.dir_path FROM audiobooks a JOIN books b ON b.id = a.book_id WHERE b.deleted_at IS NULL")
        .map_err(map_sql)?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).map_err(map_sql)?;
    for (book_id, stored) in rows.filter_map(Result::ok) {
        if let Some(path) = resolve_path(paths, &stored) {
            out.push((book_id, path, true));
        }
    }
    Ok(out)
}

/// Książki, których plik (albo katalog audiobooka) nie istnieje. Bez folderu biblioteki — brak danych.
pub fn missing_books(targets: &[(String, PathBuf, bool)]) -> Vec<String> {
    let mut missing = BTreeSet::new();
    for (book_id, path, is_dir) in targets {
        let present = if *is_dir { path.is_dir() } else { path.is_file() };
        if !present {
            missing.insert(book_id.clone());
        }
    }
    missing.into_iter().collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesNext {
    pub book_id: String,
    pub title: String,
    pub series_name: String,
    pub series_number: Option<String>,
    pub has_audio: bool,
    pub has_digital: bool,
}

fn series_value(raw: Option<&str>) -> Option<f64> {
    raw.and_then(|value| value.trim().replace(',', ".").parse::<f64>().ok())
}

/// Kolejny tom tej samej serii (najmniejszy numer większy od bieżącego) — do propozycji po skończeniu.
pub fn next_in_series(conn: &Connection, book_id: &str) -> Result<Option<SeriesNext>, String> {
    let current: Option<(Option<String>, Option<String>)> = conn
        .query_row("SELECT series_name, series_number FROM books WHERE id=?1", params![book_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .map_err(map_sql)?;
    let Some((Some(series), number)) = current else { return Ok(None) };
    if series.trim().is_empty() {
        return Ok(None);
    }
    let Some(position) = series_value(number.as_deref()) else { return Ok(None) };
    let mut stmt = conn
        .prepare(
            "SELECT b.id, b.title, b.series_number,
                    EXISTS(SELECT 1 FROM audiobooks a WHERE a.book_id = b.id),
                    EXISTS(SELECT 1 FROM book_editions e JOIN digital_copies d ON d.book_edition_id = e.id WHERE e.book_id = b.id)
             FROM books b WHERE b.deleted_at IS NULL AND b.id != ?1 AND b.series_name = ?2",
        )
        .map_err(map_sql)?;
    let rows = stmt
        .query_map(params![book_id, series], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?, row.get::<_, i64>(3)? == 1, row.get::<_, i64>(4)? == 1))
        })
        .map_err(map_sql)?;
    let mut best: Option<(f64, SeriesNext)> = None;
    for (id, title, number, has_audio, has_digital) in rows.filter_map(Result::ok) {
        let Some(value) = series_value(number.as_deref()) else { continue };
        if value <= position {
            continue;
        }
        if best.as_ref().map_or(true, |(found, _)| value < *found) {
            best = Some((value, SeriesNext { book_id: id, title, series_name: series.clone(), series_number: number, has_audio, has_digital }));
        }
    }
    Ok(best.map(|(_, next)| next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::BookDraft;
    use crate::infrastructure::db::Database;
    use crate::infrastructure::store::save_book;

    fn draft(title: &str, number: &str) -> BookDraft {
        BookDraft {
            id: None, title: title.into(), original_title: None, subtitle: None, authors: vec!["Sapkowski, Andrzej".into()],
            translators: vec![], publisher: None, publication_year: None, language: None, description: None,
            series_name: Some("Wiedźmin".into()), series_number: Some(number.into()), genres: vec![], tags: vec![], isbn10: None, isbn13: None,
            page_count: None, cover_url: None, metadata_source: Some("manual".into()), external_id: None, edition_id: None,
            average_rating: None, rating_source: None,
        }
    }

    #[test]
    fn next_volume_is_the_smallest_higher_number() {
        let dir = std::env::temp_dir().join(format!("bib-series-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::open(&dir.join("t.sqlite")).unwrap();
        let paths = StorePaths { library: None, covers: dir.clone() };
        db.with(|conn| {
            let first = save_book(conn, draft("Ostatnie życzenie", "1"), &paths, None)?.book_id;
            save_book(conn, draft("Krew elfów", "3"), &paths, None)?;
            let second = save_book(conn, draft("Miecz przeznaczenia", "2"), &paths, None)?.book_id;
            let next = next_in_series(conn, &first)?.expect("jest kolejny tom");
            assert_eq!(next.book_id, second);
            assert_eq!(next_in_series(conn, &second)?.map(|n| n.title), Some("Krew elfów".into()));
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_reports_absent_files_and_dirs() {
        let dir = std::env::temp_dir().join(format!("bib-missing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("audio")).unwrap();
        std::fs::write(dir.join("a.epub"), b"x").unwrap();
        let targets = vec![
            ("ok".to_string(), dir.join("a.epub"), false),
            ("gone".to_string(), dir.join("b.epub"), false),
            ("audio-ok".to_string(), dir.join("audio"), true),
            ("audio-gone".to_string(), dir.join("nie-ma"), true),
        ];
        assert_eq!(missing_books(&targets), vec!["audio-gone".to_string(), "gone".to_string()]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
