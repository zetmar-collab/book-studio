// Tryb demonstracyjny do zrzutów ekranu dla Microsoft Store — działa wyłącznie w `npm run dev`
// z parametrem ?demo w adresie. Podstawia backend Tauri przykładowymi danymi (bez prawdziwej biblioteki).
// Parametry: lang=pl|en, theme=<motyw>, kind=paper|ebook|audio, layout=grid|list, player=<id>,
// open=<id książki>, view=stats|covers.

type Card = {
  id: string;
  title: string;
  authors: string[];
  year: number;
  series?: string;
  paper?: boolean;
  ebook?: boolean;
  audio?: number;
  finished?: boolean;
  loanedTo?: string;
  genres: string[];
};

const BOOKS: Card[] = [
  { id: "lalka", title: "Lalka", authors: ["Bolesław Prus"], year: 1890, paper: true, ebook: true, audio: 0.42, genres: ["powieść"] },
  { id: "solaris", title: "Solaris", authors: ["Stanisław Lem"], year: 1961, paper: true, ebook: true, audio: 0.18, genres: ["science fiction"] },
  { id: "pan-tadeusz", title: "Pan Tadeusz", authors: ["Adam Mickiewicz"], year: 1834, paper: true, ebook: true, finished: true, genres: ["epopeja"] },
  { id: "quo-vadis", title: "Quo vadis", authors: ["Henryk Sienkiewicz"], year: 1896, paper: true, audio: 0.76, genres: ["powieść historyczna"] },
  { id: "ferdydurke", title: "Ferdydurke", authors: ["Witold Gombrowicz"], year: 1937, paper: true, ebook: true, loanedTo: "Anna", genres: ["powieść"] },
  { id: "chlopi", title: "Chłopi", authors: ["Władysław Reymont"], year: 1904, paper: true, ebook: true, genres: ["powieść"] },
  { id: "niezwyciezony", title: "Niezwyciężony", authors: ["Stanisław Lem"], year: 1964, ebook: true, audio: 0.05, genres: ["science fiction"] },
  { id: "przedwiosnie", title: "Przedwiośnie", authors: ["Stefan Żeromski"], year: 1924, paper: true, finished: true, genres: ["powieść"] },
  { id: "cyberiada", title: "Cyberiada", authors: ["Stanisław Lem"], year: 1965, ebook: true, audio: 0.0001, series: "Bajki robotów", genres: ["science fiction"] },
  { id: "potop", title: "Potop", authors: ["Henryk Sienkiewicz"], year: 1886, paper: true, audio: 0.33, series: "Trylogia", genres: ["powieść historyczna"] },
  { id: "wesele", title: "Wesele", authors: ["Stanisław Wyspiański"], year: 1901, paper: true, ebook: true, genres: ["dramat"] },
  { id: "faraon", title: "Faraon", authors: ["Bolesław Prus"], year: 1897, paper: true, ebook: true, audio: 0.9, genres: ["powieść historyczna"] },
];

const DESCRIPTIONS: Record<string, string> = {
  lalka: "Powieść o Stanisławie Wokulskim, kupcu warszawskim, i jego miłości do Izabeli Łęckiej. Panorama Warszawy końca XIX wieku.",
  solaris: "Psycholog Kris Kelvin przybywa na stację badawczą nad planetą pokrytą oceanem, który wydaje się myśleć.",
};

const CHAPTERS = 24;
const CHAPTER_MS = 41 * 60_000;

function card(book: Card) {
  return {
    id: book.id,
    title: book.title,
    authors: book.authors,
    publicationYear: book.year,
    coverPath: `${book.id}.png`,
    seriesName: book.series ?? null,
    seriesNumber: book.series ? "1" : null,
    tags: [],
    createdAt: "2026-11-01T10:00:00Z",
    averageRating: null,
    hasPaper: Boolean(book.paper),
    hasDigital: Boolean(book.ebook),
    hasAudio: book.audio !== undefined,
    audioProgress: book.audio ?? null,
    loanedTo: book.loanedTo ?? null,
    finished: Boolean(book.finished),
    loanDue: book.loanedTo ? "2026-12-20" : null,
    coverFile: `/demo/${book.id}.png`,
    updatedAt: "2026-11-27T10:00:00Z",
  };
}

function details(id: string) {
  const book = BOOKS.find((item) => item.id === id) ?? BOOKS[0];
  const edition = { id: `e-${id}`, bookId: id, isbn10: null, isbn13: "9788373271890", editionName: null, publisher: "Wydawnictwo", publicationDate: null, pageCount: 680, coverPath: null, format: null, metadataSource: "lubimyczytac" };
  return {
    book: {
      id, title: book.title, originalTitle: null, subtitle: null, authors: book.authors, translators: [], publisher: "Wydawnictwo",
      publicationYear: book.year, language: "pl", description: DESCRIPTIONS[id] ?? "Klasyka literatury polskiej.", coverPath: `${id}.png`,
      seriesName: book.series ?? null, seriesNumber: book.series ? "1" : null, genres: book.genres, tags: ["klasyka"], averageRating: 7.4,
      ratingSource: "lubimyczytac", createdAt: "2026-11-01T10:00:00Z", updatedAt: "2026-11-27T10:00:00Z",
    },
    editions: [edition],
    physical: book.paper ? [{ id: `p-${id}`, bookEditionId: edition.id, shelfId: null, locationNote: "Salon, regał 2", acquisitionDate: null, price: null, condition: null, owner: null, loanedTo: book.loanedTo ?? null, loanedDate: null, returnDueDate: null, notes: null, barcodeValue: null }] : [],
    digital: book.ebook ? [{ id: `d-${id}`, bookEditionId: edition.id, filePath: `Ebooki/${book.authors[0]}/${book.title}/${book.title}.epub`, fileName: `${book.title}.epub`, fileSize: 812345, fileHashSha256: "", fileFormat: "epub", addedAt: "2026-11-01", lastVerifiedAt: null, notes: null }] : [],
    shelves: [],
    progress: [],
  };
}

function audiobook(id: string) {
  const book = BOOKS.find((item) => item.id === id);
  if (!book || book.audio === undefined) return null;
  const position = Math.floor(book.audio * CHAPTERS);
  return {
    id: `a-${id}`, bookId: id, dirPath: `Audiobooki/${book.authors[0]}/${book.title}`, baseDir: "DEMO",
    files: Array.from({ length: CHAPTERS }, (_, i) => ({ path: `${String(i + 1).padStart(2, "0")}.wav`, title: `${params.get("lang") === "en" ? "Chapter" : "Rozdział"} ${i + 1}`, durationMs: CHAPTER_MS, size: 1 })),
    totalMs: CHAPTERS * CHAPTER_MS, narrator: "Lektor", positionFile: position, positionMs: 754_000, speed: 1.25,
    bookmarks: [{ id: "b1", name: `${params.get("lang") === "en" ? "Chapter" : "Rozdział"} 3 · 12:40`, file: 2, ms: 760_000, createdAt: "" }], listenedMs: 0, finishedAt: null, lastPlayedAt: null,
  };
}

function listBooks(query: { kind?: string; view?: string }) {
  let list = BOOKS;
  if (query.kind === "paper") list = list.filter((b) => b.paper);
  if (query.kind === "ebook") list = list.filter((b) => b.ebook);
  if (query.kind === "audio") list = list.filter((b) => b.audio !== undefined);
  if (query.view === "overdue") return [];
  return list.map(card);
}

function activity() {
  const out = [];
  for (let i = 0; i < 14; i++) {
    const date = new Date();
    date.setDate(date.getDate() - i);
    const day = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
    out.push({ day, readMs: ((i * 37) % 55 + 10) * 60_000, listenMs: ((i * 53) % 70 + 5) * 60_000 });
  }
  return out;
}

function respond(cmd: string, args: Record<string, unknown>, lang: string): unknown {
  switch (cmd) {
    case "get_settings":
      return { libraryDir: "D:\\Biblioteka Book Studio", theme: params.get("theme") ?? "light", openLibrary: true, googleBooks: true, nationalLibrary: true, lubimyCzytac: true, upolujebooka: true, empik: true, appleBooks: true, googleBooksHasKey: false, locale: lang, autoBackup: true, backupDir: null, syncProvider: "folder", syncDir: null, webdavUrl: null, webdavUser: null, webdavHasPassword: false, readingGoal: 24 };
    case "list_books":
      return listBooks((args.query ?? {}) as { kind?: string; view?: string });
    case "list_shelves":
      return [{ id: "s1", name: "Ulubione", description: null, color: null, sortOrder: 0, isSmartShelf: false, smartFilterJson: null, bookCount: 5 }];
    case "list_facets":
      return { authors: [{ name: "Stanisław Lem", count: 3 }], series: [], tags: [], years: [] };
    case "get_book":
      return details(String(args.id));
    case "cover_data":
      return `/demo/${String(args.bookId)}.png`;
    case "get_audiobook":
      return audiobook(String(args.bookId));
    case "activity_days":
      return activity();
    case "reading_stats":
      return { year: 2026, goal: 24, finished: 17, pages: 5480, byMonth: [1, 2, 1, 3, 1, 2, 2, 1, 1, 2, 1, 0], totalBooks: 12, paper: 10, ebooks: 9, loaned: 1, overdue: 0, unread: 6, topGenres: [{ name: "powieść", count: 5 }, { name: "science fiction", count: 3 }, { name: "powieść historyczna", count: 3 }], topAuthors: [{ name: "Stanisław Lem", count: 3 }, { name: "Bolesław Prus", count: 2 }, { name: "Henryk Sienkiewicz", count: 2 }], byYear: [] };
    case "activity_streak":
      return { dailyGoalMinutes: 30, current: 12, longest: 21, todayMinutes: 34 };
    case "list_backups":
    case "list_conflicts":
    case "continue_items":
    case "missing_books":
    case "list_annotations":
      return [];
    case "plugin:event|listen":
      return 1;
    default:
      return null;
  }
}

const params = new URLSearchParams(location.search);

export function installDemo(): void {
  const lang = params.get("lang") === "en" ? "en" : "pl";
  localStorage.setItem("book-studio-locale", lang);
  localStorage.setItem("book-studio-theme", params.get("theme") ?? "light");
  localStorage.setItem("book-studio-kind", params.get("kind") ?? "paper");
  localStorage.setItem("library-layout", params.get("layout") ?? "grid");
  const player = params.get("player");
  if (player) localStorage.setItem("book-studio-player", player);
  else localStorage.removeItem("book-studio-player");
  let callbacks = 0;
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
    invoke: async (cmd: string, args: Record<string, unknown> = {}) => respond(cmd, args, lang),
    transformCallback: () => ++callbacks,
    convertFileSrc: (path: string) => (path === "DEMO\\01.wav" || path.startsWith("DEMO") ? "/demo/sample.wav" : path),
  };
  // Kliknięcia po wyrenderowaniu: ponawiamy, aż przycisk się pojawi.
  const pending = { open: params.get("open"), view: params.get("view"), expand: params.get("expand") };
  const timer = window.setInterval(() => {
    const buttons = Array.from(document.querySelectorAll("button"));
    if (pending.open) {
      const title = BOOKS.find((b) => b.id === pending.open)?.title;
      const target = buttons.find((b) => title && b.querySelector("img") && b.textContent?.includes(title));
      if (target) {
        target.click();
        pending.open = null;
      }
    }
    if (pending.view === "stats") {
      const target = buttons.find((b) => /^(Statystyki|Statistics)$/.test(b.textContent?.trim() ?? ""));
      if (target) {
        target.click();
        pending.view = null;
      }
    }
    if (pending.expand) {
      const target = document.querySelector<HTMLButtonElement>('button[aria-expanded="false"][title]');
      if (target && document.querySelector("audio")) {
        target.click();
        pending.expand = null;
      }
    }
    if (!pending.open && !pending.view && !pending.expand) window.clearInterval(timer);
  }, 250);
}
