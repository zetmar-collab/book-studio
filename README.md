# Book Studio

Biblioteka książek papierowych, e-booków i audiobooków na Windows 10/11. Baza, pliki i klucze zostają na tym komputerze.

## Pobierz

Windows 10 i 11: [najnowsze wydanie](https://github.com/zetmar-collab/book-studio/releases/latest) —
instalator `Book-Studio-Setup-<wersja>.exe` albo sam program `book-studio.exe` (bez instalacji).
Instalator nie jest podpisany, więc Windows SmartScreen może pokazać ostrzeżenie („Więcej informacji” → „Uruchom mimo to”).

Program powstał z połączenia trzech wcześniejszych aplikacji: **Library Studio** (katalog, metadane, kopie),
**Czytnik** (czytanie e-booków przez foliate-js) i **Audiobook Player** (odtwarzanie audiobooków).

## Funkcje

**Biblioteka**
- Przy pierwszym uruchomieniu użytkownik wskazuje miejsce, w którym powstaje folder biblioteki z podkatalogami
  `Ebooki`, `Audiobooki`, `Okładki` i `Kopie zapasowe`. Dodawane pliki są tam kopiowane (`Ebooki/Autor/Tytuł/…`,
  `Audiobooki/Autor/Tytuł/…`).
- Trzy karty: **Książki papierowe**, **E-booki**, **Audiobooki** — każda z własnymi filtrami
  (wypożyczone, zaległe, w trakcie, przeczytane/wysłuchane, nieprzeczytane) i przyciskiem dodawania.
- Wyszukiwanie pełnotekstowe (FTS5) z polską odmianą, filtry autor/seria/tag/rok, półki zwykłe i z filtrem,
  kosz z „Cofnij”, wykrywanie duplikatów, import z Calibre/Goodreads/CSV, eksport CSV, druk etykiet EAN-13.

**Metadane i okładki**
- LubimyCzytać, UpolujEbooka, Biblioteka Narodowa, Open Library, Google Books; okładki także z Empiku i Apple Books.
- **Osobna wyszukiwarka okładek** (menu „Okładki”): wyniki ze wszystkich źródeł z filtrem po źródle; okładkę
  przypiszesz do książki albo zapiszesz na dysku. Okładka może też pochodzić z pliku albo z wnętrza e-booka.

**Czytanie e-booków** (EPUB, MOBI, AZW3, FB2, CBZ, PDF) bezpośrednio z biblioteki: spis treści, rozmiar i krój
czcionki, interlinia, tryb stron/przewijania, tło jasne/sepia/ciemne, zapamiętywanie miejsca, okładka z pliku.

**Audiobooki**: katalog (wiele plików = rozdziały, kolejność „naturalna”) albo pojedynczy plik; tytuł/autor z nazwy
„Autor - Tytuł” lub z tagów, okładka z tagów lub `cover.jpg`. Odtwarzacz na dole okna działa podczas przeglądania
biblioteki: czas całej książki, ±30 s, rozdziały, prędkość 0,5–3×, wyłącznik czasowy (z wyciszaniem lub do końca
rozdziału), zakładki (Ctrl+B), auto-cofnięcie po przerwie, klawisze multimedialne Windows. Formaty: mp3, m4a, m4b,
aac, flac, ogg, opus, wav (WMA nie jest obsługiwany przez WebView2).

**Kopie zapasowe**
- **Kopia metadanych** (JSON: książki, egzemplarze, półki, postęp czytania i słuchania, zakładki) na żądanie
  i automatycznie raz w tygodniu (ostatnie 10) w `Kopie zapasowe/Metadane`; przywracanie scala dane (nowsze wygrywają).
- **Archiwum wieloczęściowe**: ZIP z bazą, metadanymi, okładkami i wszystkimi plikami biblioteki, podzielony na części
  `BookStudio-<data>.zip.001`, `.002`… (100 MB – 8 GB, np. CD/DVD/FAT32). Części otwiera też 7-Zip.
  Przywracanie: wskaż `.zip.001`.
- Kopia bazy SQLite (codziennie, z sumą SHA-256), synchronizacja przez folder albo WebDAV.

**Pozostałe**: interfejs PL/EN, 6 motywów (systemowy, jasny, sepia, ocean, ciemny, grafit), statystyki czytania
i słuchania (14 dni, cel roczny), wysyłanie e-booków na czytniki USB (Kindle, Kobo, PocketBook, Tolino, Boox).

## Uruchomienie (deweloperskie)

Wymagane: Node.js, Rust (stable) i Visual Studio Build Tools z pakietem C++. WebView2 jest w Windows 11.

```powershell
npm install
npm run tauri dev
```

Testy (TypeScript, Vitest i Rust razem):

```powershell
npm run check
```

## Wydanie: exe i instalator

```powershell
npm run installer
```

Wynik: `src-tauri\target\release\book-studio.exe` i `installer\output\Book-Studio-Setup-<wersja>.exe` (Inno Setup 6).

## Dane

- Baza: `%APPDATA%\pl.zetmar.bookstudio\biblioteka.sqlite` (WAL), log `app.log`.
- Pliki: folder biblioteki wybrany przez użytkownika.
- Czytnik e-booków korzysta z [foliate-js](https://github.com/johnfactotum/foliate-js) (MIT) i pdf.js (Apache-2.0)
  w `public/foliate`.

## Licencja

MIT, zobacz plik [LICENSE](LICENSE).
