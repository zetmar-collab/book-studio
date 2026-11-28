# Book Studio — zasady projektu

Tauri 2 + React 19 + TypeScript + Tailwind 4 (front w `src/`), Rust + SQLite (`src-tauri/`).
Wyprowadzone z `../Bibloteka` (Library Studio); czytnik z `../Czytnik` (foliate-js), odtwarzacz wzorowany na `../Audio`.

## Komendy

```powershell
npm run tauri dev        # okno deweloperskie
npm run check            # tsc + vitest + cargo test — uruchamiać po każdej zmianie
npm run installer        # release exe + instalator Inno Setup (installer\output)
npm run msix             # pakiet MSIX do Microsoft Store (msix_out\BookStudio-<wersja>.msix, niepodpisany)
```

## Microsoft Store

- Tożsamość (nie zmieniać): `Name=MarekZettel-zetmar.BookStudio`, `Publisher=CN=15A53D32-C868-48EE-B700-5DBB5449CA1B`,
  `PublisherDisplayName=Marek Zettel - zetmar`, Store ID `9N1Q5G5BDB4W`, PFN `MarekZettel-zetmar.BookStudio_411qrz2m02jw4`.
- `Package/Properties/DisplayName` musi być nazwą zarezerwowaną w Partner Center („Book Studio”).
- Wersja tylko w `src-tauri/tauri.conf.json` (i `package.json`, `Cargo.toml`, `installer/bookstudio.iss`); `build_msix.ps1` wpisuje ją do manifestu.
- Do Store wysyłamy pakiet **niepodpisany**. Test lokalny: podpisać kopię certyfikatem testowym z `Cert:\CurrentUser\My`
  (ten sam Subject, wspólny z Audiobook Player) i `Add-AppxPackage`.
- MSIX nie wirtualizuje istniejącego `%APPDATA%\pl.zetmar.bookstudio` — wersja ze Store i z instalatora dzielą bazę i blokadę jednej instancji.
- Zgłoszenie 1 wysłane do certyfikacji 27.11.2026 jako wersja 1.0.2 (wcześniej 1.0.1, wycofana): cena 0 PLN, wszystkie rynki, kategoria Books + reference
  (+ Productivity), polityka prywatności `PRIVACY.md`, opisy pl-PL i en-US (`msix/store_listing.md`), notatka dla testerów.
  Przeszło — aplikacja jest w Store.
- Zgłoszenie 2 (aktualizacja 1.0.3) wysłane do certyfikacji 28.11.2026: „Co nowego” pl-PL i en-US, dwie nowe cechy produktu,
  publikacja od razu po certyfikacji. Notatka dla testerów jest teraz na poziomie produktu: „Additional Testing Information”
  (`/dashboard/products/9N1Q5G5BDB4W/suppinfo/additionaltestinginfo`), a nie w opcjach zgłoszenia.
- Partner Center odrzuca pakiet o tej samej pełnej nazwie (wersji), nawet po usunięciu starego — każde ponowne wgranie = wyższa wersja.
- Zrzuty do sklepu (`msix/store_screenshots`, 1920×1080, przykładowe dane): `npx vite` + Edge headless na
  `http://localhost:1420/?demo&lang=pl&theme=light&kind=audio&player=lalka` (tryb demo w `src/demo.ts`, tylko w dev).
- Skrypty `.ps1` zapisywać jako UTF-8 **z BOM** (Windows PowerShell 5 inaczej psuje polskie znaki).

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
