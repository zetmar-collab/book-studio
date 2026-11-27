//! Dzienny czas słuchania i czytania, seria dni i cel dzienny.

use chrono::{Duration, Local, NaiveDate};
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::infrastructure::db::map_sql;
use crate::infrastructure::store::{put_setting, setting};

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn add_listen(conn: &Connection, ms: i64) -> Result<(), String> {
    add(conn, &today(), ms, 0)
}

pub fn add_read(conn: &Connection, ms: i64) -> Result<(), String> {
    add(conn, &today(), 0, ms)
}

fn add(conn: &Connection, day: &str, listen_ms: i64, read_ms: i64) -> Result<(), String> {
    if listen_ms <= 0 && read_ms <= 0 {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO activity_days (day, listen_ms, read_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT(day) DO UPDATE SET listen_ms = listen_ms + excluded.listen_ms, read_ms = read_ms + excluded.read_ms",
        params![day, listen_ms.max(0), read_ms.max(0)],
    )
    .map_err(map_sql)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    pub day: String,
    pub listen_ms: i64,
    pub read_ms: i64,
}

/// Ostatnie dni z aktywnością, od najnowszego.
pub fn days(conn: &Connection, limit: i64) -> Result<Vec<ActivityDay>, String> {
    let mut stmt = conn.prepare("SELECT day, listen_ms, read_ms FROM activity_days ORDER BY day DESC LIMIT ?1").map_err(map_sql)?;
    let rows = stmt
        .query_map(params![limit], |row| Ok(ActivityDay { day: row.get(0)?, listen_ms: row.get(1)?, read_ms: row.get(2)? }))
        .map_err(map_sql)?
        .filter_map(Result::ok)
        .collect();
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Streak {
    /// Dzienny cel w minutach (0 = wystarczy minuta aktywności).
    pub daily_goal_minutes: i64,
    /// Ile dni z rzędu cel jest spełniony. Dziś liczy się, gdy już spełniony; inaczej seria trwa od wczoraj.
    pub current: i64,
    pub longest: i64,
    pub today_minutes: i64,
}

pub fn daily_goal(conn: &Connection) -> Result<i64, String> {
    Ok(setting(conn, "daily_goal_minutes")?.and_then(|value| value.parse().ok()).unwrap_or(0_i64).clamp(0, 24 * 60))
}

pub fn set_daily_goal(conn: &Connection, minutes: i64) -> Result<(), String> {
    put_setting(conn, "daily_goal_minutes", &minutes.clamp(0, 24 * 60).to_string())
}

pub fn streak(conn: &Connection) -> Result<Streak, String> {
    let goal = daily_goal(conn)?;
    let rows = days(conn, 5000)?;
    Ok(compute_streak(&rows, goal, Local::now().date_naive()))
}

/// Seria z listy dni (dowolna kolejność). Dzień się liczy, gdy łączny czas ≥ cel (co najmniej minuta).
pub fn compute_streak(rows: &[ActivityDay], goal_minutes: i64, today: NaiveDate) -> Streak {
    let threshold = goal_minutes.max(1) * 60_000;
    let mut met: Vec<NaiveDate> = rows
        .iter()
        .filter(|row| row.listen_ms + row.read_ms >= threshold)
        .filter_map(|row| NaiveDate::parse_from_str(&row.day, "%Y-%m-%d").ok())
        .collect();
    met.sort();
    met.dedup();
    let today_key = today.format("%Y-%m-%d").to_string();
    let today_minutes = rows.iter().filter(|row| row.day == today_key).map(|row| (row.listen_ms + row.read_ms) / 60_000).sum();
    let mut longest = 0;
    let mut run = 0;
    let mut previous: Option<NaiveDate> = None;
    for day in &met {
        run = if previous.is_some_and(|p| *day - p == Duration::days(1)) { run + 1 } else { 1 };
        longest = longest.max(run);
        previous = Some(*day);
    }
    let set: std::collections::HashSet<NaiveDate> = met.iter().copied().collect();
    let mut cursor = if set.contains(&today) { today } else { today - Duration::days(1) };
    let mut current = 0;
    while set.contains(&cursor) {
        current += 1;
        cursor -= Duration::days(1);
    }
    Streak { daily_goal_minutes: goal_minutes, current, longest, today_minutes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: &str, minutes: i64) -> ActivityDay {
        ActivityDay { day: day.into(), listen_ms: minutes * 60_000, read_ms: 0 }
    }

    #[test]
    fn streak_counts_consecutive_days_meeting_the_goal() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let rows = vec![day("2026-11-27", 30), day("2026-11-26", 20), day("2026-11-25", 5), day("2026-11-20", 40), day("2026-11-19", 40), day("2026-11-18", 40)];
        let streak = compute_streak(&rows, 15, today);
        assert_eq!(streak.current, 2, "25 listopada nie spełnia celu");
        assert_eq!(streak.longest, 3);
        assert_eq!(streak.today_minutes, 30);
    }

    #[test]
    fn streak_survives_until_today_is_done() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let rows = vec![day("2026-11-26", 10), day("2026-11-25", 10)];
        assert_eq!(compute_streak(&rows, 0, today).current, 2, "dziś jeszcze nic, ale seria trwa od wczoraj");
        assert_eq!(compute_streak(&[day("2026-11-24", 10)], 0, today).current, 0);
    }

    #[test]
    fn activity_is_summed_per_day() {
        let dir = std::env::temp_dir().join(format!("bib-activity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = crate::infrastructure::db::Database::open(&dir.join("t.sqlite")).unwrap();
        db.with(|conn| {
            add_listen(conn, 60_000)?;
            add_listen(conn, 30_000)?;
            add_read(conn, 120_000)?;
            let rows = days(conn, 10)?;
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].listen_ms, rows[0].read_ms), (90_000, 120_000));
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migration_moves_old_day_keys() {
        let dir = std::env::temp_dir().join(format!("bib-activity-mig-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            // Baza w wersji 4 ze starymi kluczami.
            for (version, sql) in [
                (1, include_str!("../../migrations/001_init.sql")),
                (2, include_str!("../../migrations/002_evolve.sql")),
                (3, include_str!("../../migrations/003_trash_search.sql")),
                (4, include_str!("../../migrations/004_audiobooks.sql")),
            ] {
                conn.execute_batch(sql).unwrap();
                conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2026-01-01T00:00:00Z')", params![version]).unwrap();
            }
            conn.execute("INSERT INTO app_settings (key, value) VALUES ('listen_day:2026-11-01', '60000'), ('read_day:2026-11-01', '5000')", []).unwrap();
        }
        let db = crate::infrastructure::db::Database::open(&path).unwrap();
        db.with(|conn| {
            let rows = days(conn, 10)?;
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].day.as_str(), rows[0].listen_ms, rows[0].read_ms), ("2026-11-01", 60_000, 5_000));
            let left: i64 = conn
                .query_row("SELECT COUNT(*) FROM app_settings WHERE key LIKE 'listen_day:%' OR key LIKE 'read_day:%'", [], |r| r.get(0))
                .map_err(map_sql)?;
            assert_eq!(left, 0);
            Ok(())
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
