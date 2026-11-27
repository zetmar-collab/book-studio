import { useMemo, useState } from "react";
import { api } from "../api";
import { useSourceLabel } from "../CoverPicker";
import { useI18n } from "../i18n";
import { useUi } from "../ui";
import { errorText, type BookCard, type CoverCandidate } from "../types";

const field = "w-full border border-rule bg-sheet px-3 py-2 dark:border-night-rule dark:bg-night";

type Found = CoverCandidate & { preview: string; key: string };

/** Osobna wyszukiwarka okładek: szuka we wszystkich źródłach, pozwala przypisać okładkę albo zapisać plik. */
export function CoversView({ books, onChanged }: { books: BookCard[]; onChanged: () => void }) {
  const { t } = useI18n();
  const { notify } = useUi();
  const sourceLabel = useSourceLabel();
  const [title, setTitle] = useState("");
  const [author, setAuthor] = useState("");
  const [isbn, setIsbn] = useState("");
  const [found, setFound] = useState<Found[]>([]);
  const [source, setSource] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [selected, setSelected] = useState<Found | null>(null);
  const [target, setTarget] = useState("");

  const sources = useMemo(() => [...new Set(found.map((cover) => cover.source))], [found]);
  const visible = source ? found.filter((cover) => cover.source === source) : found;

  async function search() {
    if (!title.trim() && !author.trim() && !isbn.trim()) return;
    setBusy(true);
    setMessage(t("coversSearching"));
    setFound([]);
    setSelected(null);
    try {
      const covers = await api.searchCovers({ title: title.trim() || undefined, author: author.trim() || undefined, isbn: isbn.trim() || undefined });
      // Podglądy pobieramy po kilka naraz, żeby nie zasypać serwisów zapytaniami.
      const results: Found[] = [];
      for (let i = 0; i < covers.length; i += 4) {
        const chunk = await Promise.all(
          covers.slice(i, i + 4).map(async (cover, j) => ({ ...cover, key: `${i + j}-${cover.url}`, preview: await api.previewCover(cover.url).catch(() => "") })),
        );
        results.push(...chunk.filter((cover) => cover.preview));
        setFound([...results]);
      }
      setMessage(results.length ? null : t("coversNone"));
    } catch (cause) {
      setMessage(errorText(cause));
    } finally {
      setBusy(false);
    }
  }

  function fromBook(id: string) {
    const book = books.find((item) => item.id === id);
    if (!book) return;
    setTitle(book.title);
    setAuthor(book.authors[0] ?? "");
    setTarget(book.id);
  }

  async function assign() {
    if (!selected || !target) return;
    try {
      await api.attachCover(target, selected.url);
      notify(t("coversAssigned"));
      onChanged();
    } catch (cause) {
      notify(errorText(cause));
    }
  }

  async function saveAs() {
    if (!selected) return;
    try {
      const path = await api.saveCoverAs(selected.url, title || selected.title || "okladka");
      if (path) notify(`${t("coversSavedTo")}: ${path}`);
    } catch (cause) {
      notify(errorText(cause));
    }
  }

  return (
    <section>
      <header className="border-b border-rule pb-6 dark:border-night-rule">
        <h1 className="font-display text-5xl leading-none">{t("coversTitle")}</h1>
        <p className="mt-3 max-w-[60ch] text-muted">{t("coversLead")}</p>
      </header>
      <form className="mt-6 grid gap-3 sm:grid-cols-[2fr_1.5fr_1fr_auto]" onSubmit={(event) => { event.preventDefault(); void search(); }}>
        <label className="text-sm">{t("modeTitle")}<input value={title} onChange={(event) => setTitle(event.target.value)} className={field} /></label>
        <label className="text-sm">{t("author")}<input value={author} onChange={(event) => setAuthor(event.target.value)} className={field} /></label>
        <label className="text-sm">ISBN<input value={isbn} onChange={(event) => setIsbn(event.target.value)} className={field} inputMode="numeric" /></label>
        <button type="submit" disabled={busy} className="self-end bg-stamp px-4 py-2 text-sheet disabled:opacity-50">{t("coversSearch")}</button>
      </form>
      {books.length ? (
        <label className="mt-3 block max-w-md text-sm">
          {t("coversFromBook")}
          <select value={target} onChange={(event) => fromBook(event.target.value)} className={field}>
            <option value="">{t("coversPickBook")}</option>
            {books.map((book) => <option key={book.id} value={book.id}>{book.title}{book.authors[0] ? ` — ${book.authors[0]}` : ""}</option>)}
          </select>
        </label>
      ) : null}
      {message ? <p className="mt-4 text-muted" role="status">{message}</p> : null}
      {sources.length > 1 ? (
        <div className="mt-6 flex flex-wrap gap-2">
          <button type="button" onClick={() => setSource("")} className={source === "" ? "bg-binding px-3 py-1.5 text-sheet" : "border border-rule px-3 py-1.5 dark:border-night-rule"}>{t("coversAllSources")} ({found.length})</button>
          {sources.map((name) => (
            <button key={name} type="button" onClick={() => setSource(name)} className={source === name ? "bg-binding px-3 py-1.5 text-sheet" : "border border-rule px-3 py-1.5 dark:border-night-rule"}>
              {sourceLabel(name)} ({found.filter((cover) => cover.source === name).length})
            </button>
          ))}
        </div>
      ) : null}
      <div className="mt-6 grid gap-6 lg:grid-cols-[1fr_280px]">
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(120px,1fr))] gap-4">
          {visible.map((cover) => (
            <li key={cover.key}>
              <button type="button" onClick={() => setSelected(cover)} className={`block w-full text-left ${selected?.key === cover.key ? "outline-2 outline-offset-2 outline-stamp" : ""}`} aria-pressed={selected?.key === cover.key}>
                <img src={cover.preview} alt="" className="aspect-[2/3] w-full bg-sheet object-cover" />
                <span className="mt-1 block truncate text-xs text-muted">{sourceLabel(cover.source)}</span>
              </button>
            </li>
          ))}
        </ul>
        {selected ? (
          <aside className="h-fit border border-rule p-4 dark:border-night-rule lg:sticky lg:top-4">
            <img src={selected.preview} alt="" className="w-full object-contain" />
            <p className="mt-2 text-sm">{selected.title || "—"}</p>
            <p className="text-xs text-muted">{sourceLabel(selected.source)}</p>
            <label className="mt-4 block text-sm">
              {t("coversAssign")}
              <select value={target} onChange={(event) => setTarget(event.target.value)} className={field}>
                <option value="">{t("coversPickBook")}</option>
                {books.map((book) => <option key={book.id} value={book.id}>{book.title}</option>)}
              </select>
            </label>
            <div className="mt-3 flex flex-wrap gap-2">
              <button type="button" disabled={!target} onClick={() => void assign()} className="bg-binding px-3 py-2 text-sheet disabled:opacity-50">{t("coversAssign")}</button>
              <button type="button" onClick={() => void saveAs()} className="border border-rule px-3 py-2 dark:border-night-rule">{t("coversSaveAs")}</button>
            </div>
          </aside>
        ) : null}
      </div>
    </section>
  );
}
