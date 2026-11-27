//! Synchronizacja postępu: miejsce i zakładki audiobooków, miejsce w e-bookach i notatki.
//! Plik `progress.json` obok `library.json`; dla każdego wpisu wygrywa nowsza wersja (`updatedAt`).

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::infrastructure::annotations::{self, Annotation};
use crate::infrastructure::archive::{metadata_backup, AudiobookRow, EbookPositionRow};
use crate::infrastructure::audio::AudioFile;
use crate::infrastructure::db::map_sql;
use crate::infrastructure::files::{safe_relative, write_atomic};
use crate::infrastructure::store::AUDIO_DIR;

pub const FILE_NAME: &str = "progress.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSnapshot {
    #[serde(default)]
    pub audiobooks: Vec<AudiobookRow>,
    #[serde(default)]
    pub ebook_positions: Vec<EbookPositionRow>,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
}

pub fn local(conn: &Connection) -> Result<ProgressSnapshot, String> {
    let backup = metadata_backup(conn)?;
    Ok(ProgressSnapshot { audiobooks: backup.audiobooks, ebook_positions: backup.ebook_positions, annotations: annotations::all(conn)? })
}

/// Katalog audiobooka z innego komputera w postaci kanonicznej `Audiobooki/Autor/Tytuł` (ukośniki `/`),
/// albo `None`, gdy ścieżka jest niebezpieczna albo płytsza niż katalog tytułu.
fn normalized_audio_dir(dir: &str) -> Option<String> {
    let rel = safe_relative(dir)?;
    let parts: Vec<String> = rel.components().map(|part| part.as_os_str().to_string_lossy().to_string()).collect();
    if parts.len() < 3 || !parts[0].eq_ignore_ascii_case(AUDIO_DIR) {
        return None;
    }
    // Zapisy, które Windows sprowadza do innej nazwy: kropka/spacja na końcu, krótkie nazwy 8.3 (`~`).
    if parts.iter().any(|part| part.ends_with('.') || part.ends_with(' ') || part.contains('~')) {
        return None;
    }
    Some(parts.join("/"))
}

/// Czy dwa katalogi to ten sam katalog albo jeden leży w drugim (bez względu na wielkość liter i ukośniki).
fn overlapping(left: &str, right: &str) -> bool {
    let (a, b) = (left.to_lowercase(), right.to_lowercase());
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// Zakładki z innego komputera: lista, nie większa niż przy zwykłym zapisie.
fn valid_bookmarks(json: &str) -> bool {
    json.len() <= 500_000 && serde_json::from_str::<serde_json::Value>(json).is_ok_and(|value| value.is_array())
}

/// Lista plików audiobooka z innego komputera: każda ścieżka musi zostać w katalogu audiobooka.
fn valid_files(json: &str) -> bool {
    json.len() <= 5_000_000
        && serde_json::from_str::<Vec<AudioFile>>(json).is_ok_and(|files| files.iter().all(|file| safe_relative(&file.path).is_some()))
}

/// Przyjmuje nowsze wpisy z `remote`. Zwraca liczbę zmienionych.
pub fn apply(conn: &Connection, remote: &ProgressSnapshot) -> Result<usize, String> {
    let mut changed = 0;
    for row in &remote.audiobooks {
        let local: Option<(String, String)> = conn
            .query_row("SELECT id, updated_at FROM audiobooks WHERE book_id=?1", params![row.book_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(map_sql)?;
        match local {
            // Ten sam audiobook (także dodany osobno na każdym komputerze): przenosimy tylko postęp.
            Some((id, updated_at)) if row.updated_at > updated_at => {
                if !valid_bookmarks(&row.bookmarks_json) {
                    continue;
                }
                changed += conn
                    .execute(
                        "UPDATE audiobooks SET position_file=?1, position_ms=?2, speed=?3, bookmarks_json=?4, listened_ms=?5, finished_at=?6, last_played_at=?7, updated_at=?8 WHERE id=?9",
                        params![row.position_file, row.position_ms, row.speed, row.bookmarks_json, row.listened_ms, row.finished_at, row.last_played_at, row.updated_at, id],
                    )
                    .map_err(map_sql)?;
            }
            Some(_) => {}
            None => {
                let Some(dir_path) = normalized_audio_dir(&row.dir_path) else { continue };
                if !valid_files(&row.files_json) || !valid_bookmarks(&row.bookmarks_json) {
                    continue;
                }
                // Katalog zajęty przez audiobook innej książki (ten sam, nadrzędny albo podrzędny) — inaczej
                // „Usuń z plikami” skasowałby cudze pliki. Porównanie po normalizacji ścieżek.
                let existing: Vec<(String, String)> = {
                    let mut stmt = conn.prepare("SELECT book_id, dir_path FROM audiobooks").map_err(map_sql)?;
                    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(map_sql)?;
                    rows.filter_map(Result::ok).collect()
                };
                let taken = existing.iter().any(|(book_id, other)| {
                    book_id != &row.book_id
                        // Lokalny wpis, którego nie da się znormalizować, traktujemy jako zajęty.
                        && safe_relative(other).map(|rel| rel.to_string_lossy().replace('\\', "/")).map_or(true, |other| overlapping(&other, &dir_path))
                });
                if taken {
                    continue;
                }
                let book_exists: i64 = conn
                    .query_row("SELECT COUNT(*) FROM books WHERE id=?1 AND deleted_at IS NULL", params![row.book_id], |r| r.get(0))
                    .map_err(map_sql)?;
                if book_exists == 0 {
                    continue;
                }
                changed += conn
                    .execute(
                        "INSERT OR IGNORE INTO audiobooks (id, book_id, dir_path, files_json, total_ms, narrator, position_file, position_ms, speed, bookmarks_json, listened_ms, finished_at, last_played_at, created_at, updated_at)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                        params![row.id, row.book_id, dir_path, row.files_json, row.total_ms, row.narrator, row.position_file, row.position_ms, row.speed, row.bookmarks_json, row.listened_ms, row.finished_at, row.last_played_at, row.created_at, row.updated_at],
                    )
                    .map_err(map_sql)?;
            }
        }
    }
    for row in &remote.ebook_positions {
        let known: i64 = conn
            .query_row("SELECT COUNT(*) FROM digital_copies WHERE id=?1", params![row.digital_id], |r| r.get(0))
            .map_err(map_sql)?;
        if known == 0 {
            continue;
        }
        changed += conn
            .execute(
                "INSERT INTO ebook_positions (digital_id, location, fraction, updated_at) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(digital_id) DO UPDATE SET location=excluded.location, fraction=excluded.fraction, updated_at=excluded.updated_at
                 WHERE excluded.updated_at > ebook_positions.updated_at",
                params![row.digital_id, row.location, row.fraction.map(|f| f.clamp(0.0, 1.0)), row.updated_at],
            )
            .map_err(map_sql)?;
    }
    for row in &remote.annotations {
        if annotations::merge(conn, row)? {
            changed += 1;
        }
    }
    Ok(changed)
}

/// Suma obu stron: dla każdego klucza nowsza wersja (wpisy, których tu nie ma, też zostają w pliku).
pub fn merged(local: ProgressSnapshot, remote: ProgressSnapshot) -> ProgressSnapshot {
    let mut audio: HashMap<String, AudiobookRow> = HashMap::new();
    for row in remote.audiobooks.into_iter().chain(local.audiobooks) {
        match audio.get(&row.book_id) {
            Some(existing) if existing.updated_at >= row.updated_at => {}
            _ => {
                audio.insert(row.book_id.clone(), row);
            }
        }
    }
    let mut positions: HashMap<String, EbookPositionRow> = HashMap::new();
    for row in remote.ebook_positions.into_iter().chain(local.ebook_positions) {
        match positions.get(&row.digital_id) {
            Some(existing) if existing.updated_at >= row.updated_at => {}
            _ => {
                positions.insert(row.digital_id.clone(), row);
            }
        }
    }
    let mut notes: HashMap<String, Annotation> = HashMap::new();
    for row in remote.annotations.into_iter().chain(local.annotations) {
        match notes.get(&row.id) {
            Some(existing) if existing.updated_at >= row.updated_at => {}
            _ => {
                notes.insert(row.id.clone(), row);
            }
        }
    }
    let mut out = ProgressSnapshot {
        audiobooks: audio.into_values().collect(),
        ebook_positions: positions.into_values().collect(),
        annotations: notes.into_values().collect(),
    };
    out.audiobooks.sort_by(|a, b| a.book_id.cmp(&b.book_id));
    out.ebook_positions.sort_by(|a, b| a.digital_id.cmp(&b.digital_id));
    out.annotations.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Brak pliku to brak postępu. Uszkodzony plik to błąd — inaczej nadpisalibyśmy cudzy postęp.
pub fn read(folder: &Path) -> Result<ProgressSnapshot, String> {
    let path = folder.join(FILE_NAME);
    if !path.exists() {
        return Ok(ProgressSnapshot::default());
    }
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("Nie można odczytać progress.json z folderu synchronizacji: {e}"))
}

/// Cały krok synchronizacji postępu z folderem. Zwraca liczbę zmian przyjętych lokalnie.
pub fn sync(conn: &Connection, folder: &Path) -> Result<usize, String> {
    let remote = read(folder)?;
    let changed = apply(conn, &remote)?;
    let union = merged(local(conn)?, remote);
    write_atomic(&folder.join(FILE_NAME), &serde_json::to_vec_pretty(&union).map_err(|e| e.to_string())?)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_dirs_are_normalized_and_overlaps_detected() {
        assert_eq!(normalized_audio_dir("Audiobooki\\Lem\\Solaris").as_deref(), Some("Audiobooki/Lem/Solaris"));
        assert_eq!(normalized_audio_dir("Audiobooki/Lem"), None, "katalog autora jest za płytki");
        assert_eq!(normalized_audio_dir("../Audiobooki/Lem/Solaris"), None);
        assert_eq!(normalized_audio_dir("Ebooki/Lem/Solaris"), None);
        assert_eq!(normalized_audio_dir("Audiobooki/Lem/Solaris."), None);
        assert_eq!(normalized_audio_dir("Audiobooki/LEMSTA~1/Solaris"), None);
        assert!(overlapping("Audiobooki/Lem/Solaris", "audiobooki/lem/solaris"));
        assert!(overlapping("Audiobooki/Lem/Solaris", "Audiobooki/Lem/Solaris/CD1"));
        assert!(!overlapping("Audiobooki/Lem/Solaris", "Audiobooki/Lem/Solaris 2"));
    }
}
