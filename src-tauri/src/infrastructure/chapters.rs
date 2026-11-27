//! Rozdziały wewnątrz plików MP4/M4A/M4B: lista Nero (`moov/udta/chpl`) albo ścieżka tekstowa
//! QuickTime wskazana przez `tref/chap` (tak zapisują audiobooki iTunes/Apple Books).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub title: String,
    /// Początek rozdziału w milisekundach od początku pliku.
    pub start_ms: i64,
}

const MOOV_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_CHAPTERS: usize = 5000;

/// Czy plik może mieć rozdziały MP4.
pub fn supports(path: &Path) -> bool {
    path.extension()
        .map(|ext| matches!(ext.to_string_lossy().to_ascii_lowercase().as_str(), "m4b" | "m4a" | "mp4" | "aac"))
        .unwrap_or(false)
}

/// Rozdziały pliku (pusta lista, gdy ich nie ma albo pliku nie da się odczytać). Jeden rozdział to brak podziału.
pub fn read(path: &Path) -> Vec<Chapter> {
    if !supports(path) {
        return Vec::new();
    }
    let Ok(mut file) = File::open(path) else { return Vec::new() };
    let Some(moov) = find_top_level(&mut file, b"moov") else { return Vec::new() };
    let mut chapters = quicktime_chapters(&mut file, &moov).filter(|list| list.len() > 1).unwrap_or_default();
    if chapters.len() <= 1 {
        chapters = nero_chapters(&moov).unwrap_or_default();
    }
    chapters.retain(|chapter| chapter.start_ms >= 0);
    chapters.sort_by_key(|chapter| chapter.start_ms);
    chapters.dedup_by_key(|chapter| chapter.start_ms);
    chapters.truncate(MAX_CHAPTERS);
    if chapters.len() <= 1 {
        return Vec::new();
    }
    for (index, chapter) in chapters.iter_mut().enumerate() {
        if chapter.title.trim().is_empty() {
            chapter.title = format!("{}", index + 1);
        }
    }
    chapters
}

/// Zawartość pudełka najwyższego poziomu (bez nagłówka).
fn find_top_level(file: &mut File, kind: &[u8; 4]) -> Option<Vec<u8>> {
    let length = file.metadata().ok()?.len();
    let mut offset = 0_u64;
    while offset + 8 <= length {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut header = [0_u8; 8];
        file.read_exact(&mut header).ok()?;
        let mut size = u32::from_be_bytes(header[0..4].try_into().ok()?) as u64;
        let mut header_len = 8;
        if size == 1 {
            let mut large = [0_u8; 8];
            file.read_exact(&mut large).ok()?;
            size = u64::from_be_bytes(large);
            header_len = 16;
        } else if size == 0 {
            size = length - offset;
        }
        if size < header_len || size > length - offset {
            return None;
        }
        if &header[4..8] == kind {
            let body = size - header_len;
            if body > MOOV_LIMIT {
                return None;
            }
            let mut data = vec![0_u8; body as usize];
            file.read_exact(&mut data).ok()?;
            return Some(data);
        }
        // Spreparowany rozmiar nie może przepełnić licznika ani cofnąć odczytu.
        offset = offset.checked_add(size)?;
    }
    None
}

/// Pudełka bezpośrednio w `data`: (typ, zawartość).
fn children(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut offset = 0_usize;
    while offset + 8 <= data.len() {
        let size = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
        let kind: [u8; 4] = data[offset + 4..offset + 8].try_into().unwrap_or([0; 4]);
        let (start, end) = if size == 1 {
            if offset + 16 > data.len() {
                break;
            }
            let large = u64::from_be_bytes(data[offset + 8..offset + 16].try_into().unwrap_or([0; 8])) as usize;
            (offset + 16, offset.saturating_add(large))
        } else if size == 0 {
            (offset + 8, data.len())
        } else {
            (offset + 8, offset.saturating_add(size))
        };
        if size != 0 && (end > data.len() || end < start) {
            break;
        }
        out.push((kind, &data[start..end]));
        if end <= offset {
            break;
        }
        offset = end;
    }
    out
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(data).into_iter().find(|(k, _)| k == kind).map(|(_, body)| body)
}

fn path<'a>(data: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let mut current = data;
    for kind in kinds {
        current = child(current, kind)?;
    }
    Some(current)
}

fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap_or([0; 4])))
}

fn be_u64(data: &[u8], at: usize) -> Option<u64> {
    data.get(at..at + 8).map(|b| u64::from_be_bytes(b.try_into().unwrap_or([0; 8])))
}

/// Lista Nero: wersja, flagi, (u32 przy wersji 1), liczba (u8), potem [u64 czas w 100 ns, u8 długość, tytuł].
fn nero_chapters(moov: &[u8]) -> Option<Vec<Chapter>> {
    let chpl = path(moov, &[b"udta", b"chpl"])?;
    let version = *chpl.first()?;
    let mut at = 4 + if version > 0 { 4 } else { 0 };
    let count = *chpl.get(at)? as usize;
    at += 1;
    let mut out = Vec::new();
    for _ in 0..count {
        let start = be_u64(chpl, at)?;
        let len = *chpl.get(at + 8)? as usize;
        let title = String::from_utf8_lossy(chpl.get(at + 9..at + 9 + len)?).trim().to_string();
        out.push(Chapter { title, start_ms: (start / 10_000).min(i64::MAX as u64) as i64 });
        at += 9 + len;
    }
    Some(out)
}

/// Ścieżki (trak) z identyfikatorem z `tkhd`.
fn tracks(moov: &[u8]) -> Vec<(u32, &[u8])> {
    children(moov)
        .into_iter()
        .filter(|(kind, _)| kind == b"trak")
        .filter_map(|(_, trak)| {
            let tkhd = child(trak, b"tkhd")?;
            let id = if tkhd.first() == Some(&1) { be_u32(tkhd, 20)? } else { be_u32(tkhd, 12)? };
            Some((id, trak))
        })
        .collect()
}

fn quicktime_chapters(file: &mut File, moov: &[u8]) -> Option<Vec<Chapter>> {
    let all = tracks(moov);
    let chapter_id = all.iter().find_map(|(_, trak)| {
        let chap = path(trak, &[b"tref", b"chap"])?;
        be_u32(chap, 0)
    })?;
    let trak = all.iter().find(|(id, _)| *id == chapter_id)?.1;
    let mdia = child(trak, b"mdia")?;
    let mdhd = child(mdia, b"mdhd")?;
    let timescale = if mdhd.first() == Some(&1) { be_u32(mdhd, 20)? } else { be_u32(mdhd, 12)? } as u64;
    if timescale == 0 {
        return None;
    }
    let stbl = path(mdia, &[b"minf", b"stbl"])?;
    // Czasy próbek (stts): pary (liczba, czas trwania).
    let stts = child(stbl, b"stts")?;
    let mut starts = Vec::new();
    let mut clock = 0_u64;
    for entry in 0..be_u32(stts, 4)? as usize {
        let count = be_u32(stts, 8 + entry * 8)?;
        let delta = be_u32(stts, 12 + entry * 8)? as u64;
        for _ in 0..count {
            if starts.len() >= MAX_CHAPTERS {
                break;
            }
            starts.push(clock);
            clock = clock.saturating_add(delta);
        }
    }
    // Rozmiary próbek (stsz).
    let stsz = child(stbl, b"stsz")?;
    let fixed = be_u32(stsz, 4)?;
    let sample_count = (be_u32(stsz, 8)? as usize).min(MAX_CHAPTERS);
    let sizes: Vec<u32> = (0..sample_count).map(|i| if fixed != 0 { Some(fixed) } else { be_u32(stsz, 12 + i * 4) }).collect::<Option<_>>()?;
    // Przesunięcia porcji (stco/co64) i podział próbek na porcje (stsc).
    let offsets: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        (0..be_u32(stco, 4)? as usize).map(|i| be_u32(stco, 8 + i * 4).map(u64::from)).collect::<Option<_>>()?
    } else {
        let co64 = child(stbl, b"co64")?;
        (0..be_u32(co64, 4)? as usize).map(|i| be_u64(co64, 8 + i * 8)).collect::<Option<_>>()?
    };
    let stsc = child(stbl, b"stsc")?;
    let runs: Vec<(u32, u32)> = (0..be_u32(stsc, 4)? as usize).map(|i| Some((be_u32(stsc, 8 + i * 12)?, be_u32(stsc, 12 + i * 12)?))).collect::<Option<_>>()?;
    let mut sample_offsets = Vec::with_capacity(sample_count);
    let mut sample = 0_usize;
    for (chunk_index, chunk_offset) in offsets.iter().enumerate() {
        let chunk_number = chunk_index as u32 + 1;
        let per_chunk = runs.iter().rev().find(|(first, _)| *first <= chunk_number).map(|(_, n)| *n).unwrap_or(1);
        let mut position = *chunk_offset;
        for _ in 0..per_chunk {
            if sample >= sample_count {
                break;
            }
            sample_offsets.push(position);
            position = position.saturating_add(sizes[sample] as u64);
            sample += 1;
        }
    }
    let mut out = Vec::new();
    for (index, offset) in sample_offsets.iter().enumerate() {
        let size = sizes[index].min(4096) as usize;
        if size < 2 {
            continue;
        }
        let mut buffer = vec![0_u8; size];
        file.seek(SeekFrom::Start(*offset)).ok()?;
        file.read_exact(&mut buffer).ok()?;
        let len = u16::from_be_bytes([buffer[0], buffer[1]]) as usize;
        let text = buffer.get(2..2 + len.min(size - 2)).unwrap_or(&[]);
        let title = String::from_utf8_lossy(text).trim().to_string();
        let start = *starts.get(index).unwrap_or(&0);
        out.push(Chapter { title, start_ms: (start.saturating_mul(1000) / timescale).min(i64::MAX as u64) as i64 });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn reads_nero_chapter_list() {
        let mut chpl = vec![1, 0, 0, 0, 0, 0, 0, 0, 2];
        for (start, title) in [(0_u64, "Wstęp"), (600_000_000, "Rozdział 1")] {
            chpl.extend_from_slice(&start.to_be_bytes());
            chpl.push(title.len() as u8);
            chpl.extend_from_slice(title.as_bytes());
        }
        let moov = boxed(b"moov", &boxed(b"udta", &boxed(b"chpl", &chpl)));
        let mut file = boxed(b"ftyp", b"M4B \0\0\0\0");
        file.extend_from_slice(&moov);
        let dir = std::env::temp_dir().join(format!("bib-chap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ksiazka.m4b");
        std::fs::write(&path, &file).unwrap();
        let chapters = read(&path);
        assert_eq!(chapters, vec![Chapter { title: "Wstęp".into(), start_ms: 0 }, Chapter { title: "Rozdział 1".into(), start_ms: 60_000 }]);
        assert!(read(&dir.join("brak.m4b")).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn malformed_box_sizes_do_not_hang_or_panic() {
        let dir = std::env::temp_dir().join(format!("bib-chap-bad-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("zly.m4b");
        // Pudełko z rozmiarem 64-bitowym bliskim maksimum, potem śmieci.
        let mut file = vec![0, 0, 0, 1, b'f', b'r', b'e', b'e'];
        file.extend_from_slice(&u64::MAX.to_be_bytes());
        file.extend_from_slice(&[0_u8; 64]);
        std::fs::write(&path, &file).unwrap();
        assert!(read(&path).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_quicktime_chapter_track() {
        // Ścieżka audio (id 1) wskazuje ścieżkę rozdziałów (id 2) z dwiema próbkami tekstu.
        let mut text = Vec::new();
        for title in ["Jeden", "Dwa"] {
            text.extend_from_slice(&(title.len() as u16).to_be_bytes());
            text.extend_from_slice(title.as_bytes());
        }
        let tkhd = |id: u32| {
            let mut body = vec![0_u8; 84];
            body[12..16].copy_from_slice(&id.to_be_bytes());
            boxed(b"tkhd", &body)
        };
        let mut chap = Vec::new();
        chap.extend_from_slice(&2_u32.to_be_bytes());
        let audio = [tkhd(1), boxed(b"tref", &boxed(b"chap", &chap))].concat();
        let mut mdhd = vec![0_u8; 24];
        mdhd[12..16].copy_from_slice(&1000_u32.to_be_bytes());
        let mut stts = vec![0, 0, 0, 0, 0, 0, 0, 2];
        for delta in [90_000_u32, 30_000] {
            stts.extend_from_slice(&1_u32.to_be_bytes());
            stts.extend_from_slice(&delta.to_be_bytes());
        }
        let mut stsz = vec![0_u8; 4];
        stsz.extend_from_slice(&0_u32.to_be_bytes());
        stsz.extend_from_slice(&2_u32.to_be_bytes());
        stsz.extend_from_slice(&7_u32.to_be_bytes());
        stsz.extend_from_slice(&5_u32.to_be_bytes());
        let mut stsc = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsc.extend_from_slice(&1_u32.to_be_bytes());
        stsc.extend_from_slice(&2_u32.to_be_bytes());
        stsc.extend_from_slice(&1_u32.to_be_bytes());
        let header = boxed(b"ftyp", b"M4B \0\0\0\0");
        let mdat = boxed(b"mdat", &text);
        let text_offset = (header.len() + 8) as u32;
        let mut stco = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stco.extend_from_slice(&text_offset.to_be_bytes());
        let stbl = [boxed(b"stts", &stts), boxed(b"stsz", &stsz), boxed(b"stsc", &stsc), boxed(b"stco", &stco)].concat();
        let mdia = [boxed(b"mdhd", &mdhd), boxed(b"minf", &boxed(b"stbl", &stbl))].concat();
        let chapters_trak = [tkhd(2), boxed(b"mdia", &mdia)].concat();
        let moov = boxed(b"moov", &[boxed(b"trak", &audio), boxed(b"trak", &chapters_trak)].concat());
        let file = [header, mdat, moov].concat();
        let dir = std::env::temp_dir().join(format!("bib-qtchap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ksiazka.m4b");
        std::fs::write(&path, &file).unwrap();
        assert_eq!(read(&path), vec![Chapter { title: "Jeden".into(), start_ms: 0 }, Chapter { title: "Dwa".into(), start_ms: 90_000 }]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
