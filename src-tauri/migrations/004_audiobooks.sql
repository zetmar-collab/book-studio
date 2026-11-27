-- Audiobooki: jeden wpis na książkę, pliki w katalogu biblioteki (Audiobooki/Autor/Tytuł).
CREATE TABLE IF NOT EXISTS audiobooks (
  id TEXT PRIMARY KEY,
  book_id TEXT NOT NULL REFERENCES books(id),
  dir_path TEXT NOT NULL,
  files_json TEXT NOT NULL DEFAULT '[]',
  total_ms INTEGER NOT NULL DEFAULT 0,
  narrator TEXT,
  position_file INTEGER NOT NULL DEFAULT 0,
  position_ms INTEGER NOT NULL DEFAULT 0,
  speed REAL NOT NULL DEFAULT 1.0,
  bookmarks_json TEXT NOT NULL DEFAULT '[]',
  listened_ms INTEGER NOT NULL DEFAULT 0,
  finished_at TEXT,
  last_played_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audiobooks_book ON audiobooks(book_id);

-- Miejsce czytania e-booka (lokalizacja foliate-js) i ustawienia czytnika.
CREATE TABLE IF NOT EXISTS ebook_positions (
  digital_id TEXT PRIMARY KEY,
  location TEXT,
  fraction REAL,
  updated_at TEXT NOT NULL
);
