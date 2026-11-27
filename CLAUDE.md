# Book Studio — zasady projektu

Tauri 2 + React 19 + TypeScript + Tailwind 4 (front w `src/`), Rust + SQLite (`src-tauri/`).
Wyprowadzone z `../Bibloteka` (Library Studio); czytnik z `../Czytnik` (foliate-js), odtwarzacz wzorowany na `../Audio`.

## Komendy

```powershell
npm run tauri dev        # okno deweloperskie
npm run check            # tsc + vitest + cargo test — uruchamiać po każdej zmianie
npm run installer        # release exe + instalator Inno Setup (installer\output)
```

## Krytyczne — nie łamać

- **Folder biblioteki**: podkatalogi `Ebooki`, `Audiobooki`, `Okładki`, `Kopie zapasowe` (stałe w `store.rs`).
  Pliki trafiają do `<podkatalog>/Autor/Tytuł` przez `files::book_directory` (znacznik `metadata.json` z `bookId`).
- Kasowanie plików tylko wewnątrz folderu biblioteki (`path_within`); katalog audiobooka tylko pod `Audiobooki`.
- Ścieżki z zewnątrz (eksport, archiwum, synchronizacja) zawsze przez `files::safe_relative`.
- Kopiowanie dużych plików **bez blokady bazy** (`state.db.with` tylko na odczyt/zapis wpisów) — patrz `add_audiobook`.
- Długie operacje przez `JobGuard` + zdarzenie `job-progress`; anulowanie przez `state.cancel`.
- Nowa kolumna/tabela = nowa migracja `src-tauri/migrations/00N_*.sql` + `LATEST_SCHEMA` w `db.rs`.
- Każdy napis UI przez `t()`; nowe klucze w `src/i18n-studio.ts` (PL i EN — `enStudio: typeof plStudio` pilnuje kompletu).
- `public/foliate` to kopia foliate-js — nie przepisywać, aktualizować całym katalogiem.
- CSP w `tauri.conf.json` musi pozwalać na `asset:`/`http://asset.localhost` (audio, e-booki) i `blob:` w `frame-src`/`img-src` (foliate).
  **Nigdy `blob:` ani `'unsafe-inline'` w `script-src`**: foliate renderuje książkę w iframe `allow-same-origin allow-scripts`
  i zamienia skrypty z EPUB na adresy `blob:` — gdyby mogły się wykonać, miałyby dostęp do `__TAURI_INTERNALS__` (komendy programu).

## Architektura (dodatki Book Studio)

- `infrastructure/audio.rs` — skan, tagi i długości (lofty), kopiowanie, postęp, zakładki, statystyki dzienne.
- `infrastructure/archive.rs` — kopia metadanych JSON, archiwum ZIP dzielone na woluminy (`SplitWriter`/`SplitReader`).
- `commands_studio.rs` — komendy audio, czytnika, okładek, kopii i archiwum.
- Front: `AudioPlayer.tsx` (pasek na dole, Media Session), `EbookReader.tsx` (nakładka, foliate-js),
  `views/CoversView.tsx`, `Welcome.tsx`, `theme.ts` (6 motywów: `data-palette` + `data-theme`).
