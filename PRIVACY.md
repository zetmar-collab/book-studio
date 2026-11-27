# Polityka prywatności — Book Studio

_Ostatnia aktualizacja: 27 listopada 2026_

## Krótko

Book Studio **nie zbiera, nie przechowuje na serwerach ani nie przesyła autorowi żadnych danych osobowych**.
Nie ma kont użytkownika, logowania, reklam, analityki ani telemetrii.

## Dane przechowywane na Twoim komputerze

Aplikacja zapisuje lokalnie, wyłącznie na Twoim urządzeniu:

- katalog książek (tytuły, autorzy, opisy, ISBN, serie, półki, egzemplarze papierowe i wypożyczenia
  — jeśli je wpiszesz, także imiona osób, którym pożyczyłeś książkę),
- kopie dodanych plików e-booków i audiobooków oraz okładki — w folderze biblioteki, który sam wskażesz,
- postęp czytania i słuchania, zakładki, oceny, notatki i statystyki (liczone wyłącznie lokalnie),
- ustawienia (język, motyw, włączone źródła metadanych, folder kopii, opcjonalny adres WebDAV),
- kopie zapasowe bazy, metadanych (JSON) i archiwa biblioteki — w miejscach, które wybierzesz.

Baza: `%APPDATA%\pl.zetmar.bookstudio`. Opcjonalny klucz Google Books i hasło WebDAV są przechowywane
w Menedżerze poświadczeń Windows, nie w bazie.

Te dane nie są nam przesyłane ani nikomu udostępniane. Usunięcie folderu bazy i folderu biblioteki
kasuje je bezpowrotnie.

## Połączenia sieciowe

Aplikacja łączy się z internetem **tylko wtedy, gdy sam o to poprosisz**: przy wyszukiwaniu książki
po ISBN lub tytule, pobieraniu metadanych i okładek (także „Uzupełnij metadane” dla całej biblioteki)
oraz w wyszukiwarce okładek. Wysyłana jest wówczas wyłącznie fraza wyszukiwania (ISBN, tytuł, autor)
i nagłówek `User-Agent` z nazwą i wersją programu do włączonych w ustawieniach serwisów:

- lubimyczytac.pl, upolujebooka.pl, empik.com
- Biblioteka Narodowa (data.bn.org.pl)
- Open Library (openlibrary.org)
- Google Books (googleapis.com; jeśli podasz własny klucz API, jest wysyłany do Google razem z zapytaniem)
- Apple Books (itunes.apple.com)

Do tych serwisów nie trafiają informacje o Tobie, Twoim urządzeniu, bibliotece ani plikach. Serwisy
mają własne polityki prywatności.

Jeśli włączysz **synchronizację WebDAV**, dane biblioteki są wysyłane na serwer, który sam podasz.
Synchronizacja przez folder (np. OneDrive) działa jak zwykłe kopiowanie plików.

Poza tym aplikacja nie nawiązuje połączeń sieciowych.

## Pliki

Book Studio kopiuje dodawane e-booki i audiobooki do folderu biblioteki; oryginałów nie zmienia
ani nie usuwa. Pliki w folderze biblioteki kasuje tylko na Twoje wyraźne polecenie (usunięcie
audiobooka z plikami albo opróżnienie kosza). Pliki nie są nigdzie wysyłane, poza czytnikiem USB,
na który sam je wyślesz.

## Dzieci

Aplikacja nie zbiera danych od nikogo, w tym od dzieci.

## Kontakt

Pytania i zgłoszenia: https://github.com/zetmar-collab/book-studio/issues
Kod źródłowy (MIT): https://github.com/zetmar-collab/book-studio

---

# Privacy Policy — Book Studio

_Last updated: 27 November 2026_

## In short

Book Studio **does not collect, store on servers or send to its author any personal data**.
There are no user accounts, no sign-in, no ads, no analytics and no telemetry.

## Data stored on your computer

The app stores locally, on your device only:

- your book catalog (titles, authors, descriptions, ISBNs, series, shelves, paper copies and loans —
  if you enter them, also the names of people you lent a book to),
- copies of added e-book and audiobook files and cover images — in the library folder you choose,
- reading and listening progress, bookmarks, ratings, notes and statistics (computed locally only),
- settings (language, theme, enabled metadata sources, backup folder, optional WebDAV address),
- database, metadata (JSON) backups and library archives — in places you choose.

Database: `%APPDATA%\pl.zetmar.bookstudio`. The optional Google Books key and WebDAV password are kept
in Windows Credential Manager, not in the database.

This data is not sent to us or shared with anyone. Deleting the database folder and the library
folder removes it permanently.

## Network connections

The app connects to the internet **only when you ask it to**: when looking up a book by ISBN or
title, fetching metadata and covers (including “Fill in metadata” for the whole library) and in the
cover search. Only the search phrase (ISBN, title, author) and a `User-Agent` header with the app
name and version are sent to the services enabled in settings:

- lubimyczytac.pl, upolujebooka.pl, empik.com
- National Library of Poland (data.bn.org.pl)
- Open Library (openlibrary.org)
- Google Books (googleapis.com; if you enter your own API key it is sent to Google with the query)
- Apple Books (itunes.apple.com)

No information about you, your device, your library or your files is sent to these services. They
have their own privacy policies.

If you turn on **WebDAV sync**, library data is sent to the server you specify. Folder sync
(e.g. OneDrive) works like ordinary file copying.

Apart from this, the app makes no network connections.

## Files

Book Studio copies added e-books and audiobooks into the library folder; it never changes or deletes
the originals. Files in the library folder are deleted only on your explicit request (removing an
audiobook with its files, or emptying the trash). Files are never uploaded anywhere, except to a USB
e-reader you send them to yourself.

## Children

The app collects no data from anyone, including children.

## Contact

Questions and issues: https://github.com/zetmar-collab/book-studio/issues
Source code (MIT): https://github.com/zetmar-collab/book-studio
