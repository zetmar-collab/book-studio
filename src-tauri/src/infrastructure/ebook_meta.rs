//! Dane książki zapisane przy samym pliku: indeks `metadata.calibre`, który Calibre trzyma na czytniku,
//! i metadane OPF wewnątrz pliku EPUB. Nazwa pliku jest dopiero ostatnią deską ratunku.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use serde_json::Value;

use crate::domain::fold;
use crate::infrastructure::importer::{assign_isbn, parse_opf, ImportRow};

const OPF_LIMIT: u64 = 2_000_000;
const CALIBRE_INDEX_LIMIT: u64 = 50_000_000;

/// Indeks `metadata.calibre` z katalogu głównego nośnika: ścieżka pliku (małe litery, ukośniki „/”) → dane.
pub fn calibre_index(root: &Path) -> HashMap<String, ImportRow> {
    let path = root.join("metadata.calibre");
    let mut out = HashMap::new();
    if path.metadata().map(|meta| meta.len() > CALIBRE_INDEX_LIMIT).unwrap_or(true) {
        return out;
    }
    let Ok(text) = fs::read_to_string(&path) else { return out };
    let Ok(Value::Array(entries)) = serde_json::from_str::<Value>(&text) else { return out };
    for entry in entries {
        let Some(lpath) = entry.get("lpath").and_then(Value::as_str) else { continue };
        if let Some(row) = row_from_calibre(&entry) {
            out.insert(lpath_key(lpath), row);
        }
    }
    out
}

pub fn lpath_key(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_lowercase()
}

fn row_from_calibre(entry: &Value) -> Option<ImportRow> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let list = |key: &str| -> Vec<String> {
        entry.get(key).and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect()).unwrap_or_default()
    };
    let title = text("title")?;
    let mut row = ImportRow { title, ..Default::default() };
    row.authors = list("authors").into_iter().filter(|name| fold(name) != "unknown" && fold(name) != "nieznany").collect();
    row.publisher = text("publisher");
    // Calibre zapisuje brak daty jako rok 101.
    row.year = text("pubdate").and_then(|d| d.get(0..4).and_then(|y| y.parse().ok())).filter(|y| *y > 101);
    row.description = text("comments").map(|d| crate::domain::strip_html(&d));
    row.tags = list("tags");
    row.language = list("languages").into_iter().next();
    row.series_name = text("series");
    row.series_number = entry.get("series_index").and_then(Value::as_f64).filter(|_| row.series_name.is_some()).map(|n| {
        if n.fract() == 0.0 { format!("{}", n as i64) } else { n.to_string() }
    });
    if let Some(ids) = entry.get("identifiers").and_then(Value::as_object) {
        if let Some(isbn) = ids.get("isbn").and_then(Value::as_str) {
            assign_isbn(&mut row, isbn);
        }
    }
    Some(row)
}

/// Metadane OPF z wnętrza pliku EPUB (tytuł, autorzy, wydawca, ISBN, opis, seria Calibre).
pub fn from_epub(path: &Path) -> Option<ImportRow> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if !name.ends_with(".epub") {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let container = read_entry(&mut archive, "META-INF/container.xml")?;
    let opf_path = container
        .split("full-path=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .map(str::to_string)
        .or_else(|| (0..archive.len()).find_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()).filter(|n| n.to_lowercase().ends_with(".opf"))))?;
    let opf = read_entry(&mut archive, &opf_path)?;
    // Katalog nie istnieje, więc parse_opf nie dołączy żadnych plików obok.
    let mut row = parse_opf(&opf, Path::new("\u{0}"))?;
    row.files.clear();
    row.cover_file = None;
    row.authors.retain(|name| !matches!(fold(name).as_str(), "unknown" | "nieznany" | "nieznany autor"));
    if row.title.trim().is_empty() || fold(&row.title) == "unknown" {
        return None;
    }
    Some(row)
}

const COVER_LIMIT: u64 = 8_000_000;

/// Okładka zapisana wewnątrz EPUB-a: element manifestu z `properties="cover-image"` (EPUB 3),
/// `<meta name="cover" content="id">` (EPUB 2) albo plik obrazu z „cover” w nazwie.
pub fn epub_cover(path: &Path) -> Option<Vec<u8>> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if !name.ends_with(".epub") {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let container = read_entry(&mut archive, "META-INF/container.xml")?;
    let opf_path = container.split("full-path=\"").nth(1).and_then(|rest| rest.split('"').next())?.to_string();
    let opf = read_entry(&mut archive, &opf_path)?;
    let base = opf_path.rsplit_once('/').map(|(dir, _)| format!("{dir}/")).unwrap_or_default();
    let items = manifest_items(&opf);
    let cover_id = opf
        .split("<meta")
        .skip(1)
        .filter_map(|chunk| chunk.split('>').next())
        .find(|attrs| attr(attrs, "name").as_deref() == Some("cover"))
        .and_then(|attrs| attr(attrs, "content"));
    let href = items
        .iter()
        .find(|item| item.properties.split_whitespace().any(|p| p == "cover-image"))
        .or_else(|| cover_id.as_ref().and_then(|id| items.iter().find(|item| &item.id == id)))
        .or_else(|| items.iter().find(|item| item.media_type.starts_with("image/") && item.href.to_lowercase().contains("cover")))
        .map(|item| item.href.clone())?;
    let entry_name = normalize_zip_path(&format!("{base}{}", percent_decode(&href)));
    let mut entry = archive.by_name(&entry_name).ok()?;
    if entry.size() > COVER_LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    (&mut entry).take(COVER_LIMIT).read_to_end(&mut bytes).ok()?;
    crate::infrastructure::metadata::image_type(&bytes).map(|_| bytes)
}

struct ManifestItem {
    id: String,
    href: String,
    media_type: String,
    properties: String,
}

fn manifest_items(opf: &str) -> Vec<ManifestItem> {
    opf.split("<item")
        .skip(1)
        .filter(|chunk| chunk.starts_with([' ', '\t', '\n', '\r']))
        .filter_map(|chunk| chunk.split('>').next())
        .filter_map(|attrs| {
            Some(ManifestItem {
                id: attr(attrs, "id").unwrap_or_default(),
                href: attr(attrs, "href")?,
                media_type: attr(attrs, "media-type").unwrap_or_default(),
                properties: attr(attrs, "properties").unwrap_or_default(),
            })
        })
        .collect()
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        let mut rest = attrs;
        while let Some(pos) = rest.find(&needle) {
            // Nazwa atrybutu musi zaczynać się po spacji (np. „id”, a nie „xml:id” czy „cover-id”).
            let before = rest[..pos].chars().last();
            let value = &rest[pos + needle.len()..];
            if before.is_none_or(char::is_whitespace) {
                return value.split(quote).next().map(str::to_string);
            }
            rest = value;
        }
    }
    None
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() && text.is_char_boundary(i + 3) {
            if let Ok(value) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// „OEBPS/Text/../Images/cover.jpg” → „OEBPS/Images/cover.jpg”.
fn normalize_zip_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let file = archive.by_name(name).ok()?;
    if file.size() > OPF_LIMIT {
        return None;
    }
    let mut text = String::new();
    file.take(OPF_LIMIT).read_to_string(&mut text).ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_epub(path: &Path, opf: &str) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("mimetype", options).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        zip.start_file("META-INF/container.xml", options).unwrap();
        zip.write_all(br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
        zip.start_file("OEBPS/content.opf", options).unwrap();
        zip.write_all(opf.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn reads_title_and_author_from_epub() {
        let dir = std::env::temp_dir().join(format!("bib-epub-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("AI dla Laika - Marek Zettel.epub");
        write_epub(&path, r#"<package><metadata><dc:title>AI dla Laika</dc:title><dc:creator opf:role="aut">Marek Zettel</dc:creator><dc:identifier opf:scheme="ISBN">9788328396661</dc:identifier><dc:language>pl</dc:language></metadata></package>"#);
        let row = from_epub(&path).unwrap();
        assert_eq!(row.title, "AI dla Laika");
        assert_eq!(row.authors, vec!["Marek Zettel".to_string()]);
        assert_eq!(row.isbn13.as_deref(), Some("9788328396661"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_cover_embedded_in_epub() {
        let dir = std::env::temp_dir().join(format!("bib-epubcover-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("book.epub");
        let png: &[u8] = b"\x89PNG\r\n\x1a\n0000000000000000";
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("META-INF/container.xml", options).unwrap();
        zip.write_all(br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#).unwrap();
        zip.start_file("OEBPS/content.opf", options).unwrap();
        zip.write_all(br#"<package><metadata><dc:title>T</dc:title><meta name="cover" content="img1"/></metadata><manifest><item id="text" href="Text/a.xhtml" media-type="application/xhtml+xml"/><item id="img1" href="Images/okladka%20duza.png" media-type="image/png"/></manifest></package>"#).unwrap();
        zip.start_file("OEBPS/Images/okladka duza.png", options).unwrap();
        zip.write_all(png).unwrap();
        zip.finish().unwrap();
        assert_eq!(epub_cover(&path).as_deref(), Some(png));
        assert_eq!(normalize_zip_path("OEBPS/Text/../Images/c.jpg"), "OEBPS/Images/c.jpg");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_calibre_device_index() {
        let dir = std::env::temp_dir().join(format!("bib-cal-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("metadata.calibre"),
            r#"[{"lpath": "Books/AI dla Laika - Marek Zettel.epub", "title": "AI dla Laika", "authors": ["Marek Zettel"], "publisher": "Cyfrowy Przyjaciel", "pubdate": "0101-01-01T00:00:00+00:00", "series": "Dla laika", "series_index": 2.0, "tags": ["AI"], "identifiers": {"isbn": "978-83-283-9666-1"}}]"#,
        )
        .unwrap();
        let index = calibre_index(&dir);
        let row = index.get(&lpath_key("Books\\AI dla Laika - Marek Zettel.epub")).unwrap();
        assert_eq!(row.title, "AI dla Laika");
        assert_eq!(row.authors, vec!["Marek Zettel".to_string()]);
        assert_eq!(row.year, None);
        assert_eq!(row.series_number.as_deref(), Some("2"));
        assert_eq!(row.isbn13.as_deref(), Some("9788328396661"));
        let _ = fs::remove_dir_all(dir);
    }
}
