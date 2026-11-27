//! Komendy Book Studio: audiobooki, czytnik e-booków, kopie metadanych i archiwum wieloczęściowe.

use std::fs;
use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::commands::{allow_assets, emit, log_error, paths, run, JobGuard, Res};
use crate::domain::BookDraft;
use crate::infrastructure::{archive, audio, backup, store};
use crate::AppState;

#[tauri::command]
pub fn pick_audio() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("Audio", audio::AUDIO_EXT)
        .pick_file()
        .map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_archive() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("Book Studio", &["001", "zip", "json"])
        .pick_file()
        .map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_folders() -> Vec<String> {
    rfd::FileDialog::new()
        .pick_folders()
        .unwrap_or_default()
        .into_iter()
        .map(|path| path.display().to_string())
        .collect()
}

#[tauri::command]
pub async fn audiobook_candidates(app: AppHandle, path: String) -> Res<Vec<String>> {
    run(app, move |_, _| audio::batch_candidates(Path::new(&path))).await
}

#[tauri::command]
pub async fn scan_audiobook(app: AppHandle, path: String) -> Res<audio::AudioScan> {
    run(app, move |_, _| audio::scan(Path::new(&path))).await
}

/// Kopiuje audiobook do biblioteki. Bez `book_id` tworzy nową książkę z tagów i nazwy katalogu.
#[tauri::command]
pub async fn add_audiobook(app: AppHandle, book_id: Option<String>, source_path: String) -> Res<String> {
    run(app, move |app, state| {
        let _guard = JobGuard::start(state)?;
        let paths = paths(state)?;
        if paths.library.is_none() {
            return Err("Najpierw wybierz folder biblioteki w ustawieniach.".into());
        }
        let source = PathBuf::from(&source_path);
        let scan = audio::scan(&source)?;
        let (book_id, created) = match book_id {
            Some(id) => (id, false),
            None => {
                let draft = BookDraft {
                    id: None,
                    title: scan.title.clone().unwrap_or_else(|| "Audiobook".into()),
                    original_title: None,
                    subtitle: None,
                    authors: scan.author.clone().into_iter().collect(),
                    translators: vec![],
                    publisher: None,
                    publication_year: scan.year,
                    language: None,
                    description: scan.description.clone(),
                    series_name: None,
                    series_number: None,
                    genres: vec![],
                    tags: vec![],
                    isbn10: None,
                    isbn13: None,
                    page_count: None,
                    cover_url: None,
                    metadata_source: None,
                    external_id: None,
                    edition_id: None,
                    average_rating: None,
                    rating_source: None,
                };
                let saved = state.db.with(|conn| store::save_book(conn, draft, &paths, None))?;
                (saved.book_id, saved.created)
            }
        };
        let plan = state.db.with(|conn| audio::plan_copy(conn, &paths, &book_id));
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => {
                if created {
                    let _ = state.db.with(|conn| store::delete_book(conn, &book_id));
                }
                return Err(error);
            }
        };
        let mut progress = |current, total, label: &str| emit(app, "audio", current, total, label, false);
        let copied = audio::copy_files(&source, &plan.target_dir, &mut progress, &state.cancel);
        emit(app, "audio", 1, 1, "Gotowe", true);
        let files = match copied {
            Ok(files) => files,
            Err(error) => {
                if created {
                    let _ = state.db.with(|conn| store::delete_book(conn, &book_id));
                }
                return log_error(state, "audiobook", Err(error));
            }
        };
        state.db.with(|conn| {
            audio::insert(conn, &paths, &book_id, &plan.dir_relative, &files, scan.narrator.as_deref())?;
            let has_cover: bool = conn
                .query_row("SELECT cover_path IS NOT NULL AND cover_path != '' FROM books WHERE id=?1", [&book_id], |r| r.get(0))
                .map_err(crate::infrastructure::db::map_sql)?;
            if !has_cover {
                if let Some(cover) = &scan.cover {
                    let _ = store::attach_cover(conn, &paths, &book_id, cover);
                }
            }
            Ok(())
        })?;
        Ok(book_id)
    })
    .await
}

#[tauri::command]
pub async fn get_audiobook(app: AppHandle, book_id: String) -> Res<Option<audio::AudiobookRecord>> {
    run(app, move |_, state| {
        let paths = paths(state)?;
        state.db.with(|conn| audio::get_for_book(conn, &paths, &book_id))
    })
    .await
}

#[tauri::command]
pub async fn save_audio_position(app: AppHandle, position: audio::AudioPosition) -> Res<()> {
    run(app, move |_, state| state.db.with(|conn| audio::save_position(conn, &position))).await
}

#[tauri::command]
pub async fn save_audio_bookmarks(app: AppHandle, id: String, bookmarks: serde_json::Value) -> Res<()> {
    run(app, move |_, state| state.db.with(|conn| audio::save_bookmarks(conn, &id, &bookmarks))).await
}

#[tauri::command]
pub async fn remove_audiobook(app: AppHandle, id: String, delete_files: bool) -> Res<()> {
    run(app, move |_, state| {
        let paths = paths(state)?;
        state.db.with(|conn| audio::remove(conn, &paths, &id, delete_files))
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    pub day: String,
    pub listen_ms: i64,
    pub read_ms: i64,
}

/// Czas słuchania i czytania z ostatnich dni (do statystyk).
#[tauri::command]
pub async fn activity_days(app: AppHandle) -> Res<Vec<ActivityDay>> {
    run(app, |_, state| {
        state.db.with(|conn| {
            let mut days: std::collections::BTreeMap<String, (i64, i64)> = Default::default();
            for (day, ms) in audio::listening_days(conn)? {
                days.entry(day).or_default().0 += ms;
            }
            let mut stmt = conn
                .prepare("SELECT key, value FROM app_settings WHERE key LIKE 'read_day:%' ORDER BY key DESC LIMIT 400")
                .map_err(crate::infrastructure::db::map_sql)?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(crate::infrastructure::db::map_sql)?;
            for (key, value) in rows.flatten() {
                days.entry(key.trim_start_matches("read_day:").to_string()).or_default().1 += value.parse::<i64>().unwrap_or(0);
            }
            Ok(days.into_iter().rev().map(|(day, (listen_ms, read_ms))| ActivityDay { day, listen_ms, read_ms }).collect())
        })
    })
    .await
}

// ---------- Czytnik e-booków ----------

const READABLE: &[&str] = &["epub", "pdf", "mobi", "azw", "azw3", "fb2", "cbz"];

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EbookFile {
    pub id: String,
    pub path: String,
    pub name: String,
    pub format: String,
    pub location: Option<String>,
    pub fraction: Option<f64>,
}

#[tauri::command]
pub async fn ebook_file(app: AppHandle, id: String) -> Res<EbookFile> {
    run(app, move |_, state| {
        let paths = paths(state)?;
        state.db.with(|conn| {
            let path = store::absolute_digital_path(conn, &id, &paths)?;
            let format = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !READABLE.contains(&format.as_str()) {
                return Err("Tego formatu nie da się czytać w programie. Użyj „Otwórz”.".into());
            }
            if !path.is_file() {
                return Err("Nie ma pliku tej książki w folderze biblioteki.".into());
            }
            let (location, fraction) = conn
                .query_row("SELECT location, fraction FROM ebook_positions WHERE digital_id=?1", [&id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap_or((None, None));
            Ok(EbookFile {
                id: id.clone(),
                name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                path: path.display().to_string(),
                format,
                location,
                fraction,
            })
        })
    })
    .await
}

#[tauri::command]
pub async fn save_ebook_position(app: AppHandle, id: String, location: Option<String>, fraction: Option<f64>, minutes: Option<f64>) -> Res<()> {
    run(app, move |_, state| {
        state.db.with(|conn| {
            let stamp = crate::infrastructure::db::now();
            let fraction = fraction.map(|f| f.clamp(0.0, 1.0));
            conn.execute(
                "INSERT INTO ebook_positions (digital_id, location, fraction, updated_at) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(digital_id) DO UPDATE SET location=excluded.location, fraction=excluded.fraction, updated_at=excluded.updated_at",
                rusqlite::params![id, location, fraction, stamp],
            )
            .map_err(crate::infrastructure::db::map_sql)?;
            let read_ms = (minutes.unwrap_or(0.0).clamp(0.0, 60.0) * 60_000.0) as i64;
            if read_ms > 0 {
                let day = chrono::Local::now().format("%Y-%m-%d").to_string();
                conn.execute(
                    "INSERT INTO app_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + ?2 AS TEXT)",
                    rusqlite::params![format!("read_day:{day}"), read_ms.to_string()],
                )
                .map_err(crate::infrastructure::db::map_sql)?;
            }
            Ok(())
        })
    })
    .await
}

/// Okładka wyciągnięta z e-booka przez czytnik — zapisywana tylko, gdy książka jeszcze jej nie ma.
#[tauri::command]
pub async fn ebook_cover(app: AppHandle, book_id: String, data: Vec<u8>) -> Res<bool> {
    run(app, move |_, state| {
        let paths = paths(state)?;
        state.db.with(|conn| {
            let has_cover: bool = conn
                .query_row("SELECT cover_path IS NOT NULL AND cover_path != '' FROM books WHERE id=?1", [&book_id], |r| r.get(0))
                .map_err(crate::infrastructure::db::map_sql)?;
            if has_cover || data.len() > 8_000_000 {
                return Ok(false);
            }
            store::attach_cover(conn, &paths, &book_id, &data)?;
            Ok(true)
        })
    })
    .await
}

#[tauri::command]
pub async fn reader_settings(app: AppHandle, value: Option<serde_json::Value>) -> Res<serde_json::Value> {
    run(app, move |_, state| {
        state.db.with(|conn| {
            if let Some(value) = value {
                let text = value.to_string();
                if text.len() > 20_000 {
                    return Err("Za duże ustawienia.".into());
                }
                store::put_setting(conn, "reader_settings", &text)?;
                return Ok(value);
            }
            Ok(store::setting(conn, "reader_settings")?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::json!({})))
        })
    })
    .await
}

// ---------- Kopie metadanych i archiwum ----------

pub fn default_backup_folder(state: &AppState) -> Res<PathBuf> {
    let settings = state.db.with(store::get_settings)?;
    if let Some(dir) = settings.backup_dir {
        return Ok(PathBuf::from(dir));
    }
    settings
        .library_dir
        .map(|lib| PathBuf::from(lib).join(store::BACKUP_DIR))
        .ok_or_else(|| "Wybierz folder biblioteki albo folder kopii w ustawieniach.".to_string())
}

/// Tygodniowa kopia metadanych w tle (ostatnie 10).
pub fn auto_metadata_backup(state: &AppState) -> Res<()> {
    let last = state.db.with(|conn| store::setting(conn, "last_metadata_backup"))?;
    let due = match last.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) {
        Some(at) => chrono::Utc::now() - at.with_timezone(&chrono::Utc) > chrono::Duration::days(7),
        None => true,
    };
    if !due {
        return Ok(());
    }
    let Ok(folder) = default_backup_folder(state) else { return Ok(()) };
    let has_books = state.db.with(store::book_count)? > 0;
    if !has_books {
        return Ok(());
    }
    state.db.with(|conn| archive::write_metadata_backup(conn, &folder.join("Metadane"), 10))?;
    state.db.with(|conn| store::put_setting(conn, "last_metadata_backup", &crate::infrastructure::db::now()))
}

#[tauri::command]
pub async fn backup_metadata(app: AppHandle, folder: Option<String>) -> Res<String> {
    run(app, move |_, state| {
        let target = match folder {
            Some(f) if !f.trim().is_empty() => PathBuf::from(f),
            _ => default_backup_folder(state)?.join("Metadane"),
        };
        let path = state.db.with(|conn| archive::write_metadata_backup(conn, &target, 30))?;
        state.db.with(|conn| store::put_setting(conn, "last_metadata_backup", &crate::infrastructure::db::now()))?;
        Ok(path.display().to_string())
    })
    .await
}

#[tauri::command]
pub async fn restore_metadata(app: AppHandle, path: String) -> Res<String> {
    run(app, move |_, state| {
        let _guard = JobGuard::start(state)?;
        let bytes = fs::read(&path).map_err(|e| format!("Nie można odczytać pliku: {e}"))?;
        if bytes.len() > 500_000_000 {
            return Err("Plik jest za duży.".into());
        }
        let parsed = archive::read_metadata_backup(&bytes)?;
        state.db.with(|conn| backup::safety_copy(conn, &state.data_dir))?;
        state.db.with(|conn| archive::restore_metadata(conn, &parsed))
    })
    .await
}

#[tauri::command]
pub async fn create_archive(app: AppHandle, folder: Option<String>, volume_mb: u64, include_files: bool) -> Res<archive::ArchiveReport> {
    run(app, move |app, state| {
        let _guard = JobGuard::start(state)?;
        let target = match folder {
            Some(f) if !f.trim().is_empty() => PathBuf::from(f),
            _ => default_backup_folder(state)?.join("Archiwa"),
        };
        let paths = paths(state)?;
        let volume = volume_mb.clamp(1, 1_000_000) * 1024 * 1024;
        let result = state.db.with(|conn| {
            let mut progress = |current, total, label: &str| emit(app, "archive", current, total, label, false);
            archive::create_archive(conn, paths.library.as_deref(), &paths.covers, &target, volume, include_files, &mut progress, &state.cancel)
        });
        emit(app, "archive", 1, 1, "Gotowe", true);
        log_error(state, "archiwum", result)
    })
    .await
}

#[tauri::command]
pub async fn inspect_archive(app: AppHandle, path: String) -> Res<archive::ArchiveInfo> {
    run(app, move |_, _| archive::inspect_archive(Path::new(&path))).await
}

#[tauri::command]
pub async fn restore_archive(app: AppHandle, path: String) -> Res<String> {
    run(app, move |app, state| {
        let _guard = JobGuard::start(state)?;
        let paths = paths(state)?;
        let mut progress = |current, total, label: &str| emit(app, "restore", current, total, label, false);
        let extracted = archive::extract_archive(Path::new(&path), paths.library.as_deref(), &paths.covers, &mut progress, &state.cancel);
        emit(app, "restore", 1, 1, "Gotowe", true);
        let temp_db = log_error(state, "przywracanie archiwum", extracted)?;
        let library = paths.library.clone();
        let result = state.db.with_mut(|conn| {
            let safety = backup::restore_database(conn, &temp_db, &state.data_dir)?;
            // Baza z archiwum pamięta folder biblioteki z innego komputera: zostawiamy bieżący.
            if let Some(lib) = &library {
                store::put_setting(conn, "library_dir", &lib.display().to_string())?;
            }
            Ok(safety)
        });
        let _ = fs::remove_file(&temp_db);
        let safety = log_error(state, "przywracanie archiwum", result)?;
        allow_assets(app, state);
        Ok(safety.display().to_string())
    })
    .await
}

// ---------- Okładki ----------

/// Zapisuje okładkę z sieci do pliku wskazanego przez użytkownika.
#[tauri::command]
pub async fn save_cover_as(app: AppHandle, url: String, name: String) -> Res<Option<String>> {
    run(app, move |_, _| {
        let bytes = crate::infrastructure::metadata::download_cover(&url)?;
        let ext = match crate::infrastructure::metadata::image_type(&bytes) {
            Some("image/png") => "png",
            Some("image/webp") => "webp",
            Some("image/gif") => "gif",
            _ => "jpg",
        };
        let stem = crate::domain::safe_component(&name);
        let Some(target) = rfd::FileDialog::new().set_file_name(format!("{stem}.{ext}")).add_filter("Obraz", &[ext]).save_file() else {
            return Ok(None);
        };
        crate::infrastructure::files::write_atomic(&target, &bytes)?;
        Ok(Some(target.display().to_string()))
    })
    .await
}

/// Okładka z pliku na dysku.
#[tauri::command]
pub async fn cover_from_file(app: AppHandle, book_id: String) -> Res<bool> {
    let picked = rfd::AsyncFileDialog::new().add_filter("Obraz", &["jpg", "jpeg", "png", "webp", "gif"]).pick_file().await;
    let Some(file) = picked else { return Ok(false) };
    let path = file.path().to_path_buf();
    run(app, move |_, state| {
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        if meta.len() > 15_000_000 {
            return Err("Obraz jest za duży (ponad 15 MB).".into());
        }
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        let paths = paths(state)?;
        state.db.with(|conn| store::attach_cover(conn, &paths, &book_id, &bytes))?;
        Ok(true)
    })
    .await
}
