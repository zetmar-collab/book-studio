//! Audiobooki: skanowanie katalogu albo pliku, odczyt tagów i długości (lofty), kopiowanie do
//! `Audiobooki/Autor/Tytuł` w folderze biblioteki oraz zapis postępu słuchania.

use std::cmp::Ordering as CmpOrdering;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use lofty::file::AudioFile as _;
use lofty::prelude::{Accessor, ItemKey, TaggedFileExt};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::safe_component;
use crate::infrastructure::db::{map_sql, now};
use crate::infrastructure::files::{book_directory, copy_atomic, up_to_date, CANCELLED};
use crate::infrastructure::store::{
    load_book, rebuild_search, resolve_path, touch_book, write_metadata_file, StorePaths, AUDIO_DIR,
};

pub const AUDIO_EXT: &[&str] = &["mp3", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "wav", "webm", "mp4"];
const MAX_FILES: usize = 2000;
const MAX_DEPTH: usize = 5;
const COVER_LIMIT: u64 = 8_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioFile {
    /// Ścieżka względem katalogu audiobooka, z ukośnikami `/`.
    pub path: String,
    pub title: String,
    pub duration_ms: i64,
    pub size: i64,
    /// Rozdziały wewnątrz pliku (M4B/M4A). `None` — plik jeszcze nie sprawdzony (starsze wpisy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapters: Option<Vec<crate::infrastructure::chapters::Chapter>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookRecord {
    pub id: String,
    pub book_id: String,
    pub dir_path: String,
    /// Pełna ścieżka katalogu (do adresów asset), gdy katalog istnieje.
    pub base_dir: Option<String>,
    pub files: Vec<AudioFile>,
    pub total_ms: i64,
    pub narrator: Option<String>,
    pub position_file: i64,
    pub position_ms: i64,
    pub speed: f64,
    pub bookmarks: Value,
    pub listened_ms: i64,
    pub finished_at: Option<String>,
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioPosition {
    pub id: String,
    pub position_file: i64,
    pub position_ms: i64,
    pub speed: f64,
    /// Ile milisekund słuchania doliczyć do statystyk od ostatniego zapisu.
    #[serde(default)]
    pub listened_delta_ms: i64,
    #[serde(default)]
    pub finished: Option<bool>,
}

/// Wynik skanowania źródła przed skopiowaniem.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioScan {
    pub root: String,
    pub files: Vec<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub narrator: Option<String>,
    pub year: Option<i64>,
    pub description: Option<String>,
    pub total_ms: i64,
    #[serde(skip)]
    pub cover: Option<Vec<u8>>,
    pub has_cover: bool,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .map(|ext| AUDIO_EXT.contains(&ext.to_string_lossy().to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Porównanie „naturalne”: „Rozdział 2” przed „Rozdział 10”, bez względu na wielkość liter.
pub fn natural_cmp(left: &str, right: &str) -> CmpOrdering {
    let (mut a, mut b) = (left.chars().peekable(), right.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return CmpOrdering::Equal,
            (None, Some(_)) => return CmpOrdering::Less,
            (Some(_), None) => return CmpOrdering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    b.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let order = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if order != CmpOrdering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let (lx, ly) = (x.to_lowercase().next().unwrap_or(x), y.to_lowercase().next().unwrap_or(y));
                if lx != ly {
                    return lx.cmp(&ly);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Lista plików audio w źródle (plik albo katalog), w kolejności naturalnej po całej ścieżce.
pub fn collect_files(source: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    if source.is_file() {
        if !is_audio(source) {
            return Err("To nie jest obsługiwany plik audio.".into());
        }
        let root = source.parent().map(Path::to_path_buf).unwrap_or_default();
        return Ok((root, vec![source.to_path_buf()]));
    }
    if !source.is_dir() {
        return Err("Nie ma takiego pliku ani katalogu.".into());
    }
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(source)
        .max_depth(MAX_DEPTH)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && is_audio(entry.path()))
        .map(|entry| entry.into_path())
        .take(MAX_FILES + 1)
        .collect();
    if files.len() > MAX_FILES {
        return Err(format!("W katalogu jest ponad {MAX_FILES} plików audio. Wskaż katalog jednej książki."));
    }
    if files.is_empty() {
        return Err("W tym katalogu nie ma plików audio (mp3, m4a, m4b, flac, ogg, opus, wav).".into());
    }
    files.sort_by(|a, b| {
        let ra = a.strip_prefix(source).unwrap_or(a).to_string_lossy().replace('\\', "/");
        let rb = b.strip_prefix(source).unwrap_or(b).to_string_lossy().replace('\\', "/");
        natural_cmp(&ra, &rb)
    });
    Ok((source.to_path_buf(), files))
}

struct Probe {
    duration_ms: i64,
    title: Option<String>,
    album: Option<String>,
    artist: Option<String>,
    composer: Option<String>,
    year: Option<i64>,
    comment: Option<String>,
    cover: Option<Vec<u8>>,
}

fn probe(path: &Path, want_cover: bool) -> Probe {
    let mut out = Probe { duration_ms: 0, title: None, album: None, artist: None, composer: None, year: None, comment: None, cover: None };
    let Ok(tagged) = lofty::read_from_path(path) else { return out };
    out.duration_ms = tagged.properties().duration().as_millis() as i64;
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        let clean = |value: Option<std::borrow::Cow<'_, str>>| value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        out.title = clean(tag.title());
        out.album = clean(tag.album());
        out.artist = clean(tag.get_string(ItemKey::AlbumArtist).map(std::borrow::Cow::Borrowed)).or_else(|| clean(tag.artist()));
        out.composer = clean(tag.get_string(ItemKey::Composer).map(std::borrow::Cow::Borrowed));
        out.comment = clean(tag.comment());
        out.year = tag.date().map(|d| d.year as i64).filter(|y| (1000..=3000).contains(y));
        if want_cover {
            out.cover = tag.pictures().iter().find(|p| p.data().len() as u64 <= COVER_LIMIT).map(|p| p.data().to_vec());
        }
    }
    out
}

/// „Autor - Tytuł” z nazwy katalogu.
pub fn split_folder_name(name: &str) -> (Option<String>, Option<String>) {
    for separator in [" - ", " – ", " — "] {
        if let Some((author, title)) = name.split_once(separator) {
            let (author, title) = (author.trim(), title.trim());
            if !author.is_empty() && !title.is_empty() {
                return (Some(author.to_string()), Some(title.to_string()));
            }
        }
    }
    let name = name.trim();
    (None, (!name.is_empty()).then(|| name.to_string()))
}

fn folder_cover(root: &Path) -> Option<Vec<u8>> {
    for name in ["cover.jpg", "cover.jpeg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "okladka.jpg"] {
        let path = root.join(name);
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_file() && meta.len() <= COVER_LIMIT {
                if let Ok(bytes) = fs::read(&path) {
                    return Some(bytes);
                }
            }
        }
    }
    None
}

pub fn scan(source: &Path) -> Result<AudioScan, String> {
    let (root, files) = collect_files(source)?;
    let first = probe(&files[0], true);
    let mut total_ms = first.duration_ms;
    for file in files.iter().skip(1) {
        total_ms += probe(file, false).duration_ms;
    }
    let name = if source.is_file() {
        source.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        source.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    };
    let (folder_author, folder_title) = split_folder_name(&name);
    // Pojedynczy plik ma tytuł w tagu tytułu, wiele plików: w tagu albumu.
    let tag_title = if files.len() == 1 { first.album.clone().or(first.title.clone()) } else { first.album.clone() };
    let cover = first.cover.or_else(|| folder_cover(&root));
    Ok(AudioScan {
        root: root.display().to_string(),
        files: files.iter().map(|f| f.display().to_string()).collect(),
        title: folder_author.as_ref().and(folder_title.clone()).or(tag_title).or(folder_title),
        author: folder_author.or(first.artist),
        narrator: first.composer,
        year: first.year,
        description: first.comment.filter(|c| c.chars().count() > 40),
        total_ms,
        has_cover: cover.is_some(),
        cover,
    })
}

/// Kandydaci do dodania wielu audiobooków z jednego katalogu: każdy podkatalog z plikami audio
/// (z podkatalogami CD1/CD2 w środku) i każdy luźny plik audio to osobny audiobook.
pub fn batch_candidates(parent: &Path) -> Result<Vec<String>, String> {
    if !parent.is_dir() {
        return Err("Nie ma takiego katalogu.".into());
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(parent).map_err(|e| format!("Nie można odczytać katalogu: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = path.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true);
        if hidden {
            continue;
        }
        if path.is_dir() {
            let has_audio = walkdir::WalkDir::new(&path)
                .max_depth(MAX_DEPTH)
                .into_iter()
                .filter_map(Result::ok)
                .any(|e| e.file_type().is_file() && is_audio(e.path()));
            if has_audio {
                out.push(path);
            }
        } else if is_audio(&path) {
            out.push(path);
        }
        if out.len() > 500 {
            return Err("W katalogu jest ponad 500 audiobooków. Wybierz mniejszy katalog.".into());
        }
    }
    if out.is_empty() {
        return Err("W tym katalogu nie ma podkatalogów ani plików audio.".into());
    }
    out.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    Ok(out.into_iter().map(|p| p.display().to_string()).collect())
}

/// Bezpieczna ścieżka względna pliku w katalogu audiobooka.
fn safe_relative_parts(relative: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in relative.components() {
        if let Component::Normal(part) = component {
            let text = part.to_string_lossy();
            let ext = Path::new(&*text).extension().map(|e| e.to_string_lossy().to_string());
            let stem = Path::new(&*text).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let clean = safe_component(&stem);
            out.push(match ext {
                Some(ext) if !ext.is_empty() => format!("{clean}.{}", ext.to_ascii_lowercase()),
                _ => clean,
            });
        }
    }
    out
}

pub struct CopyPlan {
    pub target_dir: PathBuf,
    pub dir_relative: String,
}

/// Ustala katalog docelowy audiobooka. Wymaga katalogu biblioteki.
pub fn plan_copy(conn: &Connection, paths: &StorePaths, book_id: &str) -> Result<CopyPlan, String> {
    let library = paths.library.as_ref().ok_or_else(|| "Najpierw wybierz folder biblioteki w ustawieniach.".to_string())?;
    if find_for_book(conn, book_id)?.is_some() {
        return Err("Ta książka ma już audiobook. Usuń go, zanim dodasz inny.".into());
    }
    let book = load_book(conn, book_id)?.ok_or_else(|| "Nie ma takiej książki.".to_string())?;
    let author = book.authors.first().map(String::as_str).unwrap_or("Nieznany autor");
    let target_dir = book_directory(&library.join(AUDIO_DIR), author, &book.title, book_id)?;
    let dir_relative = crate::infrastructure::files::relative_inside(library, &target_dir)
        .ok_or_else(|| "Katalog audiobooka musi leżeć w folderze biblioteki.".to_string())?;
    Ok(CopyPlan { target_dir, dir_relative })
}

/// Kopiuje pliki (bez blokady bazy) i zwraca ich opis z długościami.
pub fn copy_files(
    source: &Path,
    target_dir: &Path,
    progress: &mut dyn FnMut(u64, u64, &str),
    cancel: &AtomicBool,
) -> Result<Vec<AudioFile>, String> {
    let (root, files) = collect_files(source)?;
    fs::create_dir_all(target_dir).map_err(|e| format!("Nie można utworzyć katalogu audiobooka: {e}"))?;
    let total = files.len() as u64;
    let mut out = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let relative = file.strip_prefix(&root).map(Path::to_path_buf).unwrap_or_else(|_| PathBuf::from(file.file_name().unwrap_or_default()));
        let relative = safe_relative_parts(&relative);
        let target = target_dir.join(&relative);
        let label = relative.to_string_lossy().replace('\\', "/");
        if file != &target && !up_to_date(file, &target) {
            copy_atomic(file, &target)?;
        }
        let info = probe(&target, false);
        let size = fs::metadata(&target).map(|m| m.len() as i64).unwrap_or(0);
        let title = info.title.unwrap_or_else(|| target.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let chapters = Some(crate::infrastructure::chapters::read(&target));
        out.push(AudioFile { path: label.clone(), title, duration_ms: info.duration_ms, size, chapters });
        progress(index as u64 + 1, total, &label);
    }
    Ok(out)
}

pub fn insert(conn: &Connection, paths: &StorePaths, book_id: &str, dir_relative: &str, files: &[AudioFile], narrator: Option<&str>) -> Result<String, String> {
    if find_for_book(conn, book_id)?.is_some() {
        return Err("Ta książka ma już audiobook.".into());
    }
    let id = Uuid::new_v4().to_string();
    let total: i64 = files.iter().map(|f| f.duration_ms).sum();
    let stamp = now();
    conn.execute(
        "INSERT INTO audiobooks (id, book_id, dir_path, files_json, total_ms, narrator, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
        params![id, book_id, dir_relative, serde_json::to_string(files).map_err(|e| e.to_string())?, total, narrator, stamp],
    )
    .map_err(map_sql)?;
    touch_book(conn, book_id)?;
    rebuild_search(conn, book_id)?;
    write_metadata_file(conn, paths, book_id)?;
    Ok(id)
}

fn find_for_book(conn: &Connection, book_id: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT id FROM audiobooks WHERE book_id=?1", params![book_id], |row| row.get(0))
        .optional()
        .map_err(map_sql)
}

pub fn get_for_book(conn: &Connection, paths: &StorePaths, book_id: &str) -> Result<Option<AudiobookRecord>, String> {
    let row = conn
        .query_row(
            "SELECT id, book_id, dir_path, files_json, total_ms, narrator, position_file, position_ms, speed, bookmarks_json, listened_ms, finished_at, last_played_at
             FROM audiobooks WHERE book_id=?1",
            params![book_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, f64>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, i64>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, Option<String>>(12)?,
                ))
            },
        )
        .optional()
        .map_err(map_sql)?;
    let Some((id, book_id, dir_path, files_json, total_ms, narrator, position_file, position_ms, speed, bookmarks_json, listened_ms, finished_at, last_played_at)) = row else {
        return Ok(None);
    };
    let mut files: Vec<AudioFile> = serde_json::from_str(&files_json).unwrap_or_default();
    let base_dir = resolve_path(paths, &dir_path).filter(|p| p.is_dir()).map(|p| p.display().to_string());
    // Audiobooki dodane przed obsługą rozdziałów: sprawdzamy pliki raz i zapamiętujemy wynik.
    if let Some(base) = base_dir.as_deref() {
        let mut changed = false;
        for file in files.iter_mut().filter(|file| file.chapters.is_none()) {
            // Ścieżka z bazy (mogła przyjść z synchronizacji) nie może wyjść poza katalog audiobooka.
            let Some(relative) = crate::infrastructure::files::safe_relative(&file.path) else { continue };
            let full = Path::new(base).join(relative);
            if !full.is_file() {
                continue;
            }
            file.chapters = Some(crate::infrastructure::chapters::read(&full));
            changed = true;
        }
        if changed {
            let json = serde_json::to_string(&files).map_err(|e| e.to_string())?;
            conn.execute("UPDATE audiobooks SET files_json=?1 WHERE id=?2", params![json, id]).map_err(map_sql)?;
        }
    }
    Ok(Some(AudiobookRecord {
        id,
        book_id,
        dir_path,
        base_dir,
        files,
        total_ms,
        narrator,
        position_file,
        position_ms,
        speed,
        bookmarks: serde_json::from_str(&bookmarks_json).unwrap_or(Value::Array(vec![])),
        listened_ms,
        finished_at,
        last_played_at,
    }))
}

pub fn save_position(conn: &Connection, position: &AudioPosition) -> Result<(), String> {
    let speed = position.speed.clamp(0.5, 3.0);
    let delta = position.listened_delta_ms.clamp(0, 60 * 60 * 1000);
    let stamp = now();
    let changed = conn
        .execute(
            "UPDATE audiobooks SET position_file=?1, position_ms=?2, speed=?3, listened_ms=listened_ms+?4, last_played_at=?5, updated_at=?5 WHERE id=?6",
            params![position.position_file.max(0), position.position_ms.max(0), speed, delta, stamp, position.id],
        )
        .map_err(map_sql)?;
    if changed == 0 {
        return Err("Nie ma takiego audiobooka.".into());
    }
    if let Some(finished) = position.finished {
        conn.execute(
            "UPDATE audiobooks SET finished_at = CASE WHEN ?1 THEN COALESCE(finished_at, ?2) ELSE NULL END WHERE id=?3",
            params![finished, stamp, position.id],
        )
        .map_err(map_sql)?;
    }
    crate::infrastructure::activity::add_listen(conn, delta)?;
    Ok(())
}

pub fn save_bookmarks(conn: &Connection, id: &str, bookmarks: &Value) -> Result<(), String> {
    if !bookmarks.is_array() {
        return Err("Zakładki muszą być listą.".into());
    }
    let text = bookmarks.to_string();
    if text.len() > 500_000 {
        return Err("Za dużo zakładek.".into());
    }
    conn.execute("UPDATE audiobooks SET bookmarks_json=?1, updated_at=?2 WHERE id=?3", params![text, now(), id]).map_err(map_sql)?;
    Ok(())
}

/// Usuwa audiobook z książki. Pliki kasuje tylko na życzenie i tylko w katalogu biblioteki.
/// Czy katalog audiobooka można skasować w całości: leży w `Audiobooki` co najmniej dwa poziomy niżej
/// (`Audiobooki/Autor/Tytuł`), więc nigdy nie jest to cały katalog autora z innymi audiobookami.
pub fn deletable_audio_dir(library: &Path, dir: &Path) -> bool {
    let audio_root = library.join(AUDIO_DIR);
    if !crate::infrastructure::files::path_within(&audio_root, dir) {
        return false;
    }
    crate::infrastructure::files::relative_inside(&audio_root, dir)
        .map(|rest| rest.split('/').filter(|part| !part.is_empty()).count() >= 2)
        .unwrap_or(false)
}

/// Czy katalog należy (także jako nadrzędny albo podrzędny) do innego audiobooka. Porównuje ścieżki
/// rozwiązane na dysku (`canonicalize`), więc inne zapisy tej samej ścieżki w Windows — wielkość liter,
/// kropki i spacje na końcu, krótkie nazwy 8.3 — nie ominą sprawdzenia. Niejasny przypadek = zajęty.
pub fn shared_with_other(conn: &Connection, paths: &StorePaths, dir: &Path, own_id: &str) -> Result<bool, String> {
    let Ok(target) = fs::canonicalize(dir) else { return Ok(true) };
    let mut stmt = conn.prepare("SELECT dir_path FROM audiobooks WHERE id != ?1").map_err(map_sql)?;
    let others: Vec<String> = stmt.query_map(params![own_id], |row| row.get(0)).map_err(map_sql)?.filter_map(Result::ok).collect();
    for stored in others {
        let Some(path) = resolve_path(paths, &stored) else { return Ok(true) };
        // Nieistniejący katalog nie może być innym zapisem istniejącego.
        let Ok(other) = fs::canonicalize(&path) else { continue };
        if crate::infrastructure::files::path_within(&target, &other) || crate::infrastructure::files::path_within(&other, &target) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Usuwa katalog po przerwanym kopiowaniu i pusty katalog autora nad nim.
pub fn remove_copied_dir(library: &Path, dir: &Path) {
    if deletable_audio_dir(library, dir) && dir.is_dir() && fs::remove_dir_all(dir).is_ok() {
        if let Some(parent) = dir.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
}

pub fn remove(conn: &Connection, paths: &StorePaths, id: &str, delete_files: bool) -> Result<(), String> {
    let (book_id, dir_path): (String, String) = conn
        .query_row("SELECT book_id, dir_path FROM audiobooks WHERE id=?1", params![id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|_| "Nie ma takiego audiobooka.".to_string())?;
    conn.execute("DELETE FROM audiobooks WHERE id=?1", params![id]).map_err(map_sql)?;
    touch_book(conn, &book_id)?;
    if delete_files {
        if let (Some(library), Some(dir)) = (paths.library.as_ref(), resolve_path(paths, &dir_path)) {
            if deletable_audio_dir(library, &dir) && dir.is_dir() && !shared_with_other(conn, paths, &dir, id)? {
                fs::remove_dir_all(&dir).map_err(|e| format!("Nie udało się usunąć plików: {e}"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_with_files_spares_a_directory_another_audiobook_uses() {
        let root = std::env::temp_dir().join(format!("bib-audio-alias-{}", Uuid::new_v4()));
        let library = root.join("biblioteka");
        let shared = library.join(AUDIO_DIR).join("Lem").join("Solaris");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("01.mp3"), b"x").unwrap();
        let db = crate::infrastructure::db::Database::open(&root.join("t.sqlite")).unwrap();
        let paths = StorePaths { library: Some(library.clone()), covers: root.join("covers") };
        db.with(|conn| {
            let mut ids = Vec::new();
            for (title, dir) in [("Solaris", "Audiobooki/Lem/Solaris"), ("Inna", "audiobooki/LEM/solaris")] {
                let draft = crate::domain::BookDraft {
                    id: None, title: title.into(), original_title: None, subtitle: None, authors: vec!["Lem".into()],
                    translators: vec![], publisher: None, publication_year: None, language: None, description: None,
                    series_name: None, series_number: None, genres: vec![], tags: vec![], isbn10: None, isbn13: None,
                    page_count: None, cover_url: None, metadata_source: Some("manual".into()), external_id: None, edition_id: None,
                    average_rating: None, rating_source: None,
                };
                let book = crate::infrastructure::store::save_book(conn, draft, &paths, None)?.book_id;
                let id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO audiobooks (id, book_id, dir_path, files_json, created_at, updated_at) VALUES (?1, ?2, ?3, '[]', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    params![id, book, dir],
                )
                .map_err(map_sql)?;
                ids.push(id);
            }
            // Drugi wpis wskazuje ten sam katalog innym zapisem: jego usunięcie z plikami nie kasuje katalogu.
            remove(conn, &paths, &ids[1], true)?;
            assert!(shared.join("01.mp3").is_file(), "katalog innego audiobooka nie może zniknąć");
            // Właściciel, już bez współdzielenia, może skasować swój katalog.
            remove(conn, &paths, &ids[0], true)?;
            assert!(!shared.exists());
            Ok(())
        })
        .unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn natural_order_handles_numbers_and_case() {
        let mut names = vec!["Rozdział 10.mp3", "rozdział 2.mp3", "Rozdział 1.mp3", "CD2/01.mp3", "CD1/02.mp3", "CD1/10.mp3"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["CD1/02.mp3", "CD1/10.mp3", "CD2/01.mp3", "Rozdział 1.mp3", "rozdział 2.mp3", "Rozdział 10.mp3"]);
    }

    #[test]
    fn folder_name_gives_author_and_title() {
        assert_eq!(split_folder_name("Stanisław Lem - Solaris"), (Some("Stanisław Lem".into()), Some("Solaris".into())));
        assert_eq!(split_folder_name("Solaris"), (None, Some("Solaris".into())));
    }

    #[test]
    fn collect_rejects_empty_folder_and_sorts_files() {
        let dir = std::env::temp_dir().join(format!("bs-audio-{}", Uuid::new_v4()));
        fs::create_dir_all(dir.join("CD2")).unwrap();
        assert!(collect_files(&dir).is_err());
        fs::write(dir.join("10.mp3"), b"x").unwrap();
        fs::write(dir.join("2.mp3"), b"x").unwrap();
        fs::write(dir.join("CD2").join("1.mp3"), b"x").unwrap();
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        let (_, files) = collect_files(&dir).unwrap();
        let names: Vec<String> = files.iter().map(|f| f.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(names, vec!["2.mp3", "10.mp3", "CD2/1.mp3"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn batch_lists_subfolders_and_loose_files() {
        let dir = std::env::temp_dir().join(format!("bs-batch-{}", Uuid::new_v4()));
        fs::create_dir_all(dir.join("Lem - Solaris").join("CD1")).unwrap();
        fs::create_dir_all(dir.join("Puste")).unwrap();
        fs::write(dir.join("Lem - Solaris").join("CD1").join("01.mp3"), b"x").unwrap();
        fs::write(dir.join("Prus - Lalka.m4b"), b"x").unwrap();
        fs::write(dir.join("okladka.jpg"), b"x").unwrap();
        let found: Vec<String> = batch_candidates(&dir).unwrap().iter().map(|p| Path::new(p).file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(found, vec!["Lem - Solaris", "Prus - Lalka.m4b"]);
        assert!(batch_candidates(&dir.join("Puste")).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn safe_parts_strip_dangerous_names() {
        let path = safe_relative_parts(Path::new("CD1/Roz:dział?.MP3"));
        let text = path.to_string_lossy().replace('\\', "/");
        assert!(text.starts_with("CD1/"));
        assert!(text.ends_with(".mp3"));
        assert!(!text.contains(':') && !text.contains('?'));
    }
}
