-- Dzienny czas słuchania i czytania (wcześniej klucze listen_day:/read_day: w app_settings).
CREATE TABLE IF NOT EXISTS activity_days (
  day TEXT PRIMARY KEY,
  listen_ms INTEGER NOT NULL DEFAULT 0,
  read_ms INTEGER NOT NULL DEFAULT 0
);

INSERT INTO activity_days (day, listen_ms)
  SELECT substr(key, 12), CAST(value AS INTEGER) FROM app_settings WHERE key LIKE 'listen_day:%'
  ON CONFLICT(day) DO UPDATE SET listen_ms = listen_ms + excluded.listen_ms;

INSERT INTO activity_days (day, read_ms)
  SELECT substr(key, 10), CAST(value AS INTEGER) FROM app_settings WHERE key LIKE 'read_day:%'
  ON CONFLICT(day) DO UPDATE SET read_ms = read_ms + excluded.read_ms;

DELETE FROM app_settings WHERE key LIKE 'listen_day:%' OR key LIKE 'read_day:%';

-- Zakreślenia i notatki w e-bookach (miejsce jako CFI foliate-js). deleted_at — nagrobek dla synchronizacji.
CREATE TABLE IF NOT EXISTS ebook_annotations (
  id TEXT PRIMARY KEY,
  digital_id TEXT NOT NULL,
  cfi TEXT NOT NULL,
  text TEXT NOT NULL DEFAULT '',
  note TEXT,
  color TEXT NOT NULL DEFAULT 'yellow',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_annotations_digital ON ebook_annotations(digital_id);
