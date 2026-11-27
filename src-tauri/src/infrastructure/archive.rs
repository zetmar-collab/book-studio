//! Kopia metadanych (JSON) i archiwum wieloczęściowe całej biblioteki.
//!
//! Archiwum to zwykły plik ZIP pocięty na woluminy `nazwa.zip.001`, `nazwa.zip.002`… o stałym
//! rozmiarze. Taki podział otwiera 7-Zip (wystarczy wskazać `.001`), a Book Studio czyta go
//! bez sklejania, bo czytnik woluminów udaje jeden ciągły plik.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::Snapshot;
use crate::infrastructure::db::{map_sql, now};
use crate::infrastructure::files::{safe_relative, write_atomic, CANCELLED};
use crate::infrastructure::store::{self, BACKUP_DIR};

pub const MIN_VOLUME: u64 = 1024 * 1024;
const MANIFEST: &str = "book-studio.json";

// ---------- Woluminy ----------

fn volume_path(base: &Path, index: usize) -> PathBuf {
    let mut name = base.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".{:03}", index + 1));
    base.with_file_name(name)
}

/// Plik „wirtualny” złożony z woluminów stałej wielkości. Obsługuje przewijanie, którego potrzebuje
/// zapis ZIP (nagłówki lokalne są poprawiane po skompresowaniu pliku).
pub struct SplitWriter {
    base: PathBuf,
    volume: u64,
    position: u64,
    length: u64,
    files: Vec<File>,
}

impl SplitWriter {
    pub fn create(base: &Path, volume: u64) -> io::Result<Self> {
        Ok(Self { base: base.to_path_buf(), volume: volume.max(MIN_VOLUME), position: 0, length: 0, files: Vec::new() })
    }

    fn file(&mut self, index: usize) -> io::Result<&mut File> {
        while self.files.len() <= index {
            let path = volume_path(&self.base, self.files.len());
            let file = OpenOptions::new().create(true).truncate(true).read(true).write(true).open(path)?;
            self.files.push(file);
        }
        Ok(&mut self.files[index])
    }

    /// Zapisuje dane na dysk i zwraca listę woluminów.
    pub fn finish(mut self) -> io::Result<Vec<PathBuf>> {
        for file in &mut self.files {
            file.sync_all()?;
        }
        Ok((0..self.files.len()).map(|i| volume_path(&self.base, i)).collect())
    }
}

impl Write for SplitWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let index = (self.position / self.volume) as usize;
        let offset = self.position % self.volume;
        let room = (self.volume - offset) as usize;
        let chunk = &buf[..buf.len().min(room)];
        let file = self.file(index)?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(chunk)?;
        self.position += chunk.len() as u64;
        self.length = self.length.max(self.position);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        for file in &mut self.files {
            file.flush()?;
        }
        Ok(())
    }
}

impl Seek for SplitWriter {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.length as i128 + n as i128,
            SeekFrom::Current(n) => self.position as i128 + n as i128,
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "przewinięcie przed początek"));
        }
        self.position = next as u64;
        Ok(self.position)
    }
}

/// Czyta woluminy jako jeden plik.
pub struct SplitReader {
    files: Vec<(File, u64)>,
    starts: Vec<u64>,
    length: u64,
    position: u64,
}

impl SplitReader {
    /// `first` to dowolny wolumin (`.001`, `.002`…) albo zwykły pojedynczy plik ZIP.
    pub fn open(first: &Path) -> Result<Self, String> {
        let name = first.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let paths: Vec<PathBuf> = match name.rsplit_once('.') {
            Some((stem, digits)) if digits.len() == 3 && digits.chars().all(|c| c.is_ascii_digit()) => {
                let base = first.with_file_name(stem);
                (0..10_000).map(|i| volume_path(&base, i)).take_while(|p| p.is_file()).collect()
            }
            _ => vec![first.to_path_buf()],
        };
        if paths.is_empty() {
            return Err("Nie znaleziono pierwszej części archiwum (.001).".into());
        }
        let mut files = Vec::new();
        let mut starts = Vec::new();
        let mut length = 0;
        for path in paths {
            let file = File::open(&path).map_err(|e| format!("Nie można otworzyć {}: {e}", path.display()))?;
            let size = file.metadata().map_err(|e| e.to_string())?.len();
            starts.push(length);
            length += size;
            files.push((file, size));
        }
        Ok(Self { files, starts, length, position: 0 })
    }

    pub fn volumes(&self) -> usize {
        self.files.len()
    }
}

impl Read for SplitReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.length || buf.is_empty() {
            return Ok(0);
        }
        let index = match self.starts.binary_search(&self.position) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let offset = self.position - self.starts[index];
        let (file, size) = &mut self.files[index];
        let room = (*size - offset) as usize;
        if room == 0 {
            // Pusty wolumin: przejdź dalej.
            self.position = self.starts.get(index + 1).copied().unwrap_or(self.length);
            return self.read(buf);
        }
        file.seek(SeekFrom::Start(offset))?;
        let limit = buf.len().min(room);
        let read = file.read(&mut buf[..limit])?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for SplitReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.length as i128 + n as i128,
            SeekFrom::Current(n) => self.position as i128 + n as i128,
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "przewinięcie przed początek"));
        }
        self.position = next as u64;
        Ok(self.position)
    }
}

// ---------- Kopia metadanych ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookRow {
    pub id: String,
    pub book_id: String,
    pub dir_path: String,
    pub files_json: String,
    pub total_ms: i64,
    pub narrator: Option<String>,
    pub position_file: i64,
    pub position_ms: i64,
    pub speed: f64,
    pub bookmarks_json: String,
    pub listened_ms: i64,
    pub finished_at: Option<String>,
    pub last_played_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbookPositionRow {
    pub digital_id: String,
    pub location: Option<String>,
    pub fraction: Option<f64>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataBackup {
    pub app: String,
    pub format: u32,
    pub created_at: String,
    pub library: Snapshot,
    #[serde(default)]
    pub audiobooks: Vec<AudiobookRow>,
    #[serde(default)]
    pub ebook_positions: Vec<EbookPositionRow>,
    #[serde(default)]
    pub settings: Value,
}

pub fn metadata_backup(conn: &Connection) -> Result<MetadataBackup, String> {
    let mut stmt = conn
        .prepare("SELECT id, book_id, dir_path, files_json, total_ms, narrator, position_file, position_ms, speed, bookmarks_json, listened_ms, finished_at, last_played_at, created_at, updated_at FROM audiobooks")
        .map_err(map_sql)?;
    let audiobooks = stmt
        .query_map([], |r| {
            Ok(AudiobookRow {
                id: r.get(0)?,
                book_id: r.get(1)?,
                dir_path: r.get(2)?,
                files_json: r.get(3)?,
                total_ms: r.get(4)?,
                narrator: r.get(5)?,
                position_file: r.get(6)?,
                position_ms: r.get(7)?,
                speed: r.get(8)?,
                bookmarks_json: r.get(9)?,
                listened_ms: r.get(10)?,
                finished_at: r.get(11)?,
                last_played_at: r.get(12)?,
                created_at: r.get(13)?,
                updated_at: r.get(14)?,
            })
        })
        .map_err(map_sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_sql)?;
    drop(stmt);
    let mut stmt = conn.prepare("SELECT digital_id, location, fraction, updated_at FROM ebook_positions").map_err(map_sql)?;
    let ebook_positions = stmt
        .query_map([], |r| Ok(EbookPositionRow { digital_id: r.get(0)?, location: r.get(1)?, fraction: r.get(2)?, updated_at: r.get(3)? }))
        .map_err(map_sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_sql)?;
    drop(stmt);
    let settings = store::get_settings(conn)?;
    Ok(MetadataBackup {
        app: "Book Studio".into(),
        format: 1,
        created_at: now(),
        library: store::snapshot(conn)?,
        audiobooks,
        ebook_positions,
        settings: serde_json::json!({ "theme": settings.theme, "locale": settings.locale }),
    })
}

/// Zapisuje kopię metadanych do `folder` (domyślnie `Kopie zapasowe/Metadane`) i zostawia `keep` najnowszych.
pub fn write_metadata_backup(conn: &Connection, folder: &Path, keep: usize) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| format!("Nie można utworzyć katalogu kopii: {e}"))?;
    let backup = metadata_backup(conn)?;
    let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
    let target = folder.join(format!("metadane-{stamp}.json"));
    let text = serde_json::to_vec_pretty(&backup).map_err(|e| e.to_string())?;
    write_atomic(&target, &text)?;
    if keep > 0 {
        let mut old: Vec<PathBuf> = fs::read_dir(folder)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                name.starts_with("metadane-") && name.ends_with(".json")
            })
            .collect();
        old.sort();
        while old.len() > keep {
            let _ = fs::remove_file(old.remove(0));
        }
    }
    Ok(target)
}

pub fn read_metadata_backup(bytes: &[u8]) -> Result<MetadataBackup, String> {
    let value: MetadataBackup = serde_json::from_slice(bytes).map_err(|_| "Ten plik nie jest kopią metadanych Book Studio.".to_string())?;
    if value.app != "Book Studio" {
        return Err("Ten plik nie jest kopią metadanych Book Studio.".into());
    }
    Ok(value)
}

/// Przywraca metadane: książki przez zwykły import (nowsze wygrywają), audiobooki i miejsca czytania
/// wstawia albo aktualizuje, gdy kopia jest nowsza.
pub fn restore_metadata(conn: &Connection, backup: &MetadataBackup) -> Result<String, String> {
    let report = store::import_snapshot(conn, &backup.library)?;
    let mut audio = 0;
    for row in &backup.audiobooks {
        // Katalog audiobooka musi być postaci `Audiobooki/Autor/Tytuł` — płytsza ścieżka (np. sam katalog
        // autora) przy „Usuń z plikami” skasowałaby cudze audiobooki.
        let Some(relative) = safe_relative(&row.dir_path) else { continue };
        let parts: Vec<_> = relative.components().collect();
        if parts.len() < 3 || parts[0].as_os_str() != store::AUDIO_DIR {
            continue;
        }
        let book_exists: i64 = conn
            .query_row("SELECT COUNT(*) FROM books WHERE id=?1", params![row.book_id], |r| r.get(0))
            .map_err(map_sql)?;
        if book_exists == 0 {
            continue;
        }
        let changed = conn
            .execute(
                "INSERT INTO audiobooks (id, book_id, dir_path, files_json, total_ms, narrator, position_file, position_ms, speed, bookmarks_json, listened_ms, finished_at, last_played_at, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                 ON CONFLICT(id) DO UPDATE SET dir_path=excluded.dir_path, files_json=excluded.files_json, total_ms=excluded.total_ms,
                   narrator=excluded.narrator, position_file=excluded.position_file, position_ms=excluded.position_ms, speed=excluded.speed,
                   bookmarks_json=excluded.bookmarks_json, listened_ms=excluded.listened_ms, finished_at=excluded.finished_at,
                   last_played_at=excluded.last_played_at, updated_at=excluded.updated_at
                 WHERE excluded.updated_at > audiobooks.updated_at",
                params![row.id, row.book_id, row.dir_path, row.files_json, row.total_ms, row.narrator, row.position_file, row.position_ms, row.speed, row.bookmarks_json, row.listened_ms, row.finished_at, row.last_played_at, row.created_at, row.updated_at],
            )
            .map_err(map_sql)?;
        audio += changed;
    }
    for row in &backup.ebook_positions {
        conn.execute(
            "INSERT INTO ebook_positions (digital_id, location, fraction, updated_at) VALUES (?1,?2,?3,?4)
             ON CONFLICT(digital_id) DO UPDATE SET location=excluded.location, fraction=excluded.fraction, updated_at=excluded.updated_at
             WHERE excluded.updated_at > ebook_positions.updated_at",
            params![row.digital_id, row.location, row.fraction, row.updated_at],
        )
        .map_err(map_sql)?;
    }
    Ok(format!(
        "Książki: dodano {}, zaktualizowano {}, pominięto {}. Audiobooki: {audio}.",
        report.inserted, report.updated, report.skipped
    ))
}

// ---------- Archiwum biblioteki ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveReport {
    pub volumes: Vec<String>,
    pub files: u64,
    pub bytes: u64,
}

fn library_files(library: &Path) -> Vec<(PathBuf, String)> {
    let skip = library.join(BACKUP_DIR);
    walkdir::WalkDir::new(library)
        .into_iter()
        .filter_entry(|e| e.path() != skip)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| !e.file_name().to_string_lossy().ends_with(".part"))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(library).ok()?.to_string_lossy().replace('\\', "/");
            Some((e.into_path(), rel))
        })
        .collect()
}

/// Tworzy archiwum: `biblioteka/…` (pliki), `baza/biblioteka.sqlite`, `metadane.json`, `okladki/…`
/// (okładki spoza folderu biblioteki) i `book-studio.json`. Zwraca listę woluminów.
#[allow(clippy::too_many_arguments)]
pub fn create_archive(
    db: &crate::infrastructure::db::Database,
    library: Option<&Path>,
    covers: &Path,
    destination: &Path,
    volume_bytes: u64,
    include_files: bool,
    progress: &mut dyn FnMut(u64, u64, &str),
    cancel: &AtomicBool,
) -> Result<ArchiveReport, String> {
    fs::create_dir_all(destination).map_err(|e| format!("Nie można utworzyć katalogu archiwum: {e}"))?;
    if let Some(lib) = library {
        if include_files && crate::infrastructure::files::path_within(lib, destination) && !crate::infrastructure::files::path_within(&lib.join(BACKUP_DIR), destination) {
            return Err(format!("Archiwum nie może powstać wewnątrz folderu biblioteki (poza „{BACKUP_DIR}”)."));
        }
    }
    let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
    let base = destination.join(format!("BookStudio-{stamp}.zip"));
    // Spójna kopia bazy przez API kopii SQLite, do pliku tymczasowego.
    let temp_db = std::env::temp_dir().join(format!("book-studio-{}.sqlite", uuid::Uuid::new_v4()));
    // Baza jest zajęta tylko na kopię SQLite i odczyt metadanych; pakowanie plików idzie już bez blokady.
    let metadata = db.with(|conn| {
        let mut target = Connection::open(&temp_db).map_err(|e| e.to_string())?;
        {
            let backup = rusqlite::backup::Backup::new(conn, &mut target).map_err(|e| e.to_string())?;
            backup.step(-1).map_err(|e| e.to_string())?;
        }
        target.close().map_err(|(_, e)| e.to_string())?;
        metadata_backup(conn)
    });
    let metadata = match metadata.and_then(|m| serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())) {
        Ok(metadata) => metadata,
        Err(error) => {
            let _ = fs::remove_file(&temp_db);
            return Err(error);
        }
    };
    let mut entries: Vec<(PathBuf, String)> = Vec::new();
    if include_files {
        if let Some(lib) = library {
            entries.extend(library_files(lib).into_iter().map(|(p, r)| (p, format!("biblioteka/{r}"))));
        }
    }
    if covers.is_dir() {
        for entry in walkdir::WalkDir::new(covers).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
            if let Ok(rel) = entry.path().strip_prefix(covers) {
                entries.push((entry.path().to_path_buf(), format!("okladki/{}", rel.to_string_lossy().replace('\\', "/"))));
            }
        }
    }
    let result = (|| -> Result<ArchiveReport, String> {
        let writer = SplitWriter::create(&base, volume_bytes).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(writer);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let manifest = serde_json::json!({
            "app": "Book Studio",
            "format": 1,
            "createdAt": now(),
            "files": entries.len(),
            "includesLibraryFiles": include_files,
        });
        zip.start_file(MANIFEST, deflated).map_err(|e| e.to_string())?;
        zip.write_all(manifest.to_string().as_bytes()).map_err(|e| e.to_string())?;
        zip.start_file("metadane.json", deflated).map_err(|e| e.to_string())?;
        zip.write_all(&metadata).map_err(|e| e.to_string())?;
        zip.start_file("baza/biblioteka.sqlite", deflated).map_err(|e| e.to_string())?;
        io::copy(&mut File::open(&temp_db).map_err(|e| e.to_string())?, &mut zip).map_err(|e| e.to_string())?;
        let total = entries.len() as u64;
        let mut bytes = 0;
        for (index, (path, name)) in entries.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            // Pliki audio, obrazy i e-booki są już skompresowane, więc zapisujemy je bez kompresji.
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let options = if ["json", "txt", "opf", "xml", "csv", "md", "html", "fb2"].contains(&ext.as_str()) { deflated } else { stored };
            zip.start_file(name.as_str(), options).map_err(|e| e.to_string())?;
            let mut input = File::open(path).map_err(|e| format!("Nie można odczytać {}: {e}", path.display()))?;
            bytes += io::copy(&mut input, &mut zip).map_err(|e| e.to_string())?;
            progress(index as u64 + 1, total, name);
        }
        let writer = zip.finish().map_err(|e| e.to_string())?;
        let volumes = writer.finish().map_err(|e| e.to_string())?;
        Ok(ArchiveReport { volumes: volumes.iter().map(|p| p.display().to_string()).collect(), files: total, bytes })
    })();
    let _ = fs::remove_file(&temp_db);
    if result.is_err() {
        for i in 0..10_000 {
            let path = volume_path(&base, i);
            if !path.exists() {
                break;
            }
            let _ = fs::remove_file(path);
        }
    }
    result
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveInfo {
    pub volumes: usize,
    pub created_at: Option<String>,
    pub files: u64,
    pub includes_library_files: bool,
}

pub fn inspect_archive(first: &Path) -> Result<ArchiveInfo, String> {
    let reader = SplitReader::open(first)?;
    let volumes = reader.volumes();
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| "To nie jest archiwum Book Studio albo brakuje którejś części.".to_string())?;
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| "To nie jest archiwum Book Studio.".to_string())?
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let manifest: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(ArchiveInfo {
        volumes,
        created_at: manifest.get("createdAt").and_then(Value::as_str).map(String::from),
        files: manifest.get("files").and_then(Value::as_u64).unwrap_or(0),
        includes_library_files: manifest.get("includesLibraryFiles").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Rozpakowane archiwum czekające na zatwierdzenie. Pliki leżą w katalogach roboczych na tym samym dysku
/// co cel, więc biblioteka zostaje nietknięta, dopóki baza nie zostanie przywrócona. Bez `commit`
/// wszystko, co rozpakowano, znika (także po błędzie i przerwaniu).
pub struct ExtractedArchive {
    pub database: PathBuf,
    staged: Vec<(PathBuf, PathBuf)>,
    staging_dirs: Vec<PathBuf>,
}

impl ExtractedArchive {
    /// Przenosi rozpakowane pliki na miejsce (zmiana nazwy w obrębie dysku, bez kopiowania).
    pub fn commit(mut self, progress: &mut dyn FnMut(u64, u64, &str)) -> Result<(), String> {
        let staged = std::mem::take(&mut self.staged);
        let total = staged.len() as u64;
        for (index, (from, to)) in staged.iter().enumerate() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if fs::rename(from, to).is_err() {
                // Inny dysk albo zablokowany plik: kopia i usunięcie.
                crate::infrastructure::files::copy_atomic(from, to)?;
                let _ = fs::remove_file(from);
            }
            progress(index as u64 + 1, total, &to.to_string_lossy());
        }
        Ok(())
    }
}

impl Drop for ExtractedArchive {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.database);
        for dir in &self.staging_dirs {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Rozpakowuje archiwum: bazę do pliku tymczasowego (sprawdzaną od razu), pliki biblioteki i okładki do
/// katalogów roboczych. Wywołujący przywraca bazę przez `backup::restore_database`, a potem woła `commit`.
pub fn extract_archive(
    first: &Path,
    library: Option<&Path>,
    covers: &Path,
    progress: &mut dyn FnMut(u64, u64, &str),
    cancel: &AtomicBool,
) -> Result<ExtractedArchive, String> {
    inspect_archive(first)?;
    let reader = SplitReader::open(first)?;
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| "Archiwum jest uszkodzone albo niekompletne.".to_string())?;
    let total = zip.len() as u64;
    let token = uuid::Uuid::new_v4();
    let mut extracted = ExtractedArchive {
        database: std::env::temp_dir().join(format!("book-studio-restore-{token}.sqlite")),
        staged: Vec::new(),
        staging_dirs: Vec::new(),
    };
    let library_stage = library.map(|lib| lib.join(BACKUP_DIR).join(format!(".przywracanie-{token}")));
    let covers_stage = covers.parent().unwrap_or(covers).join(format!(".przywracanie-okladek-{token}"));
    extracted.staging_dirs.extend(library_stage.iter().cloned());
    extracted.staging_dirs.push(covers_stage.clone());
    let mut found_db = false;
    for index in 0..zip.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        // (plik roboczy, miejsce docelowe po zatwierdzeniu)
        let target = if name == "baza/biblioteka.sqlite" {
            found_db = true;
            Some((extracted.database.clone(), None))
        } else if let Some(rest) = name.strip_prefix("biblioteka/") {
            match (library, library_stage.as_ref(), safe_relative(rest)) {
                (Some(lib), Some(stage), Some(rel)) => Some((stage.join(&rel), Some(lib.join(rel)))),
                _ => None,
            }
        } else if let Some(rest) = name.strip_prefix("okladki/") {
            safe_relative(rest).map(|rel| (covers_stage.join(&rel), Some(covers.join(rel))))
        } else {
            None
        };
        if let Some((work, destination)) = target {
            if let Some(parent) = work.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            {
                let mut out = File::create(&work).map_err(|e| format!("Nie można zapisać {}: {e}", work.display()))?;
                io::copy(&mut entry, &mut out).map_err(|e| format!("Błąd rozpakowania {name}: {e}"))?;
                out.sync_all().map_err(|e| e.to_string())?;
            }
            if let Some(destination) = destination {
                extracted.staged.push((work, destination));
            }
        }
        progress(index as u64 + 1, total, &name);
    }
    if !found_db {
        return Err("W archiwum nie ma bazy biblioteki.".into());
    }
    Ok(extracted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_writer_and_reader_roundtrip_a_zip() {
        let dir = std::env::temp_dir().join(format!("bs-arch-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let base = dir.join("test.zip");
        let payload: Vec<u8> = (0..3_500_000u32).map(|i| (i % 251) as u8).collect();
        {
            let writer = SplitWriter::create(&base, MIN_VOLUME).unwrap();
            let mut zip = zip::ZipWriter::new(writer);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
            zip.start_file(MANIFEST, options).unwrap();
            zip.write_all(br#"{"createdAt":"x","files":1}"#).unwrap();
            zip.start_file("biblioteka/a.bin", options).unwrap();
            zip.write_all(&payload).unwrap();
            let volumes = zip.finish().unwrap().finish().unwrap();
            assert_eq!(volumes.len(), 4);
            assert!(volumes[0].to_string_lossy().ends_with("test.zip.001"));
            for volume in &volumes[..3] {
                assert_eq!(fs::metadata(volume).unwrap().len(), MIN_VOLUME);
            }
        }
        let info = inspect_archive(&dir.join("test.zip.001")).unwrap();
        assert_eq!(info.volumes, 4);
        let mut zip = zip::ZipArchive::new(SplitReader::open(&dir.join("test.zip.002")).unwrap()).unwrap();
        let mut back = Vec::new();
        zip.by_name("biblioteka/a.bin").unwrap().read_to_end(&mut back).unwrap();
        assert_eq!(back, payload);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_volume_is_reported() {
        let dir = std::env::temp_dir().join(format!("bs-arch-miss-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        assert!(SplitReader::open(&dir.join("x.zip.001")).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
