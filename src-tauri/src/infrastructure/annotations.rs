//! Zakreślenia i notatki w e-bookach. Miejsce zapisane jako CFI foliate-js; usunięcie zostawia nagrobek
//! (`deleted_at`), żeby przeszło przez synchronizację.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::infrastructure::db::{map_sql, now};

pub const COLORS: &[&str] = &["yellow", "green", "blue", "pink"];
const TEXT_LIMIT: usize = 20_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub id: String,
    pub digital_id: String,
    pub cfi: String,
    pub text: String,
    pub note: Option<String>,
    pub color: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationDraft {
    pub id: Option<String>,
    pub digital_id: String,
    pub cfi: String,
    #[serde(default)]
    pub text: String,
    pub note: Option<String>,
    pub color: Option<String>,
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Annotation> {
    Ok(Annotation {
        id: row.get(0)?,
        digital_id: row.get(1)?,
        cfi: row.get(2)?,
        text: row.get(3)?,
        note: row.get(4)?,
        color: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        deleted_at: row.get(8)?,
    })
}

const COLUMNS: &str = "id, digital_id, cfi, text, note, color, created_at, updated_at, deleted_at";

/// Notatki jednego pliku, bez usuniętych.
pub fn list(conn: &Connection, digital_id: &str) -> Result<Vec<Annotation>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM ebook_annotations WHERE digital_id=?1 AND deleted_at IS NULL ORDER BY created_at"))
        .map_err(map_sql)?;
    let rows = stmt.query_map(params![digital_id], map_row).map_err(map_sql)?.filter_map(Result::ok).collect();
    Ok(rows)
}

/// Wszystkie wpisy razem z nagrobkami (do synchronizacji).
pub fn all(conn: &Connection) -> Result<Vec<Annotation>, String> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM ebook_annotations")).map_err(map_sql)?;
    let rows = stmt.query_map([], map_row).map_err(map_sql)?.filter_map(Result::ok).collect();
    Ok(rows)
}

fn get(conn: &Connection, id: &str) -> Result<Option<Annotation>, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM ebook_annotations WHERE id=?1"), params![id], map_row)
        .optional()
        .map_err(map_sql)
}

pub fn save(conn: &Connection, draft: AnnotationDraft) -> Result<Annotation, String> {
    let note = draft.note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if draft.text.len() > TEXT_LIMIT || note.as_ref().is_some_and(|n| n.len() > TEXT_LIMIT) || draft.cfi.len() > 4_000 {
        return Err("Notatka jest za długa.".into());
    }
    let color = draft.color.filter(|c| COLORS.contains(&c.as_str())).unwrap_or_else(|| "yellow".into());
    let stamp = now();
    let id = match draft.id {
        Some(id) => {
            let changed = conn
                .execute(
                    "UPDATE ebook_annotations SET note=?1, color=?2, updated_at=?3 WHERE id=?4 AND deleted_at IS NULL",
                    params![note, color, stamp, id],
                )
                .map_err(map_sql)?;
            if changed == 0 {
                return Err("Nie ma takiej notatki.".into());
            }
            id
        }
        None => {
            let exists: i64 = conn
                .query_row("SELECT COUNT(*) FROM digital_copies WHERE id=?1", params![draft.digital_id], |r| r.get(0))
                .map_err(map_sql)?;
            if exists == 0 {
                return Err("Nie ma takiego e-booka.".into());
            }
            let id = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO ebook_annotations (id, digital_id, cfi, text, note, color, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
                params![id, draft.digital_id, draft.cfi, draft.text.trim(), note, color, stamp],
            )
            .map_err(map_sql)?;
            id
        }
    };
    get(conn, &id)?.ok_or_else(|| "Nie ma takiej notatki.".to_string())
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    let stamp = now();
    conn.execute("UPDATE ebook_annotations SET deleted_at=?1, updated_at=?1 WHERE id=?2 AND deleted_at IS NULL", params![stamp, id])
        .map_err(map_sql)?;
    Ok(())
}

/// Wstawia albo aktualizuje wpis z synchronizacji, gdy jest nowszy od lokalnego. Zwraca, czy coś zmieniono.
pub fn merge(conn: &Connection, row: &Annotation) -> Result<bool, String> {
    if !COLORS.contains(&row.color.as_str()) || row.text.len() > TEXT_LIMIT || row.cfi.len() > 4_000 {
        return Ok(false);
    }
    let changed = conn
        .execute(
            "INSERT INTO ebook_annotations (id, digital_id, cfi, text, note, color, created_at, updated_at, deleted_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(id) DO UPDATE SET cfi=excluded.cfi, text=excluded.text, note=excluded.note, color=excluded.color,
               updated_at=excluded.updated_at, deleted_at=excluded.deleted_at
             WHERE excluded.updated_at > ebook_annotations.updated_at",
            params![row.id, row.digital_id, row.cfi, row.text, row.note, row.color, row.created_at, row.updated_at, row.deleted_at],
        )
        .map_err(map_sql)?;
    Ok(changed > 0)
}

/// Notatki jako Markdown: tytuł, potem cytaty z komentarzami.
pub fn to_markdown(title: &str, authors: &[String], items: &[Annotation]) -> String {
    let mut out = format!("# {title}\n");
    if !authors.is_empty() {
        out.push_str(&format!("\n*{}*\n", authors.join(", ")));
    }
    for item in items {
        out.push('\n');
        for line in item.text.lines().filter(|line| !line.trim().is_empty()) {
            out.push_str(&format!("> {}\n", line.trim()));
        }
        if let Some(note) = item.note.as_deref().filter(|n| !n.trim().is_empty()) {
            out.push_str(&format!("\n{}\n", note.trim()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn annotation(id: &str, updated: &str, deleted: Option<&str>) -> Annotation {
        Annotation {
            id: id.into(),
            digital_id: "d1".into(),
            cfi: "epubcfi(/6/4!/4/2)".into(),
            text: "Cytat".into(),
            note: None,
            color: "yellow".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: updated.into(),
            deleted_at: deleted.map(String::from),
        }
    }

    #[test]
    fn markdown_has_quotes_and_notes() {
        let mut item = annotation("a", "2026-01-01T00:00:00Z", None);
        item.text = "Pierwsza linia\nDruga".into();
        item.note = Some("Ważne".into());
        let text = to_markdown("Lalka", &["Bolesław Prus".into()], &[item]);
        assert!(text.starts_with("# Lalka\n\n*Bolesław Prus*\n"));
        assert!(text.contains("> Pierwsza linia\n> Druga\n\nWażne\n"));
    }

    #[test]
    fn merge_keeps_the_newer_version_and_tombstones() {
        let dir = std::env::temp_dir().join(format!("bib-notes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = crate::infrastructure::db::Database::open(&dir.join("t.sqlite")).unwrap();
        db.with(|conn| {
            assert!(merge(conn, &annotation("a", "2026-02-01T00:00:00Z", None))?);
            assert!(!merge(conn, &annotation("a", "2026-01-15T00:00:00Z", None))?, "starsza wersja nie nadpisuje");
            assert!(merge(conn, &annotation("a", "2026-03-01T00:00:00Z", Some("2026-03-01T00:00:00Z")))?);
            assert!(list(conn, "d1")?.is_empty(), "usunięcie przeszło");
            assert_eq!(all(conn)?.len(), 1);
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
