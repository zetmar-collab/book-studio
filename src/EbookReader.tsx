import { useEffect, useRef, useState } from "react";
import { api, fileSrc } from "./api";
import { useI18n } from "./i18n";
import { errorText, type Annotation, type AnnotationColor } from "./types";
import { readingMinutes } from "./playback";

type ReaderTheme = "light" | "sepia" | "dark";
type Flow = "paginated" | "scrolled";
type Font = "publisher" | "serif" | "sans";
type ReaderPrefs = { fontSize: number; lineHeight: number; theme: ReaderTheme; flow: Flow; font: Font };

const DEFAULTS: ReaderPrefs = { fontSize: 18, lineHeight: 1.5, theme: "light", flow: "paginated", font: "publisher" };
const COLORS: Record<ReaderTheme, { bg: string; fg: string; link: string }> = {
  light: { bg: "#fbfaf7", fg: "#1d1b18", link: "#1d5b8a" },
  sepia: { bg: "#f3e8d2", fg: "#3b2d1c", link: "#8a4b14" },
  dark: { bg: "#1e1f22", fg: "#dedad2", link: "#8cb8e6" },
};

type TocItem = { label: string; href: string; subitems?: TocItem[] };
type FoliateView = HTMLElement & {
  open: (file: File) => Promise<void>;
  init: (options: { lastLocation?: string }) => Promise<void>;
  close: () => void;
  goTo: (target: string) => Promise<void>;
  goToFraction: (fraction: number) => Promise<void>;
  prev: () => Promise<void>;
  next: () => Promise<void>;
  isFixedLayout: boolean;
  book: { toc?: TocItem[]; getCover?: () => Promise<Blob | null> };
  renderer: HTMLElement & { setStyles?: (css: string) => void; next: () => Promise<void> };
  addAnnotation: (annotation: { value: string; color?: string }) => Promise<unknown>;
  deleteAnnotation: (annotation: { value: string }) => Promise<unknown>;
  getCFI: (index: number, range: Range) => string;
};

type HighlightDraw = (rects: unknown, options?: { color?: string }) => SVGElement;

let foliateLoaded: Promise<unknown> | null = null;
let overlayerLoaded: Promise<{ Overlayer: { highlight: HighlightDraw } }> | null = null;
function loadFoliate(): Promise<unknown> {
  // Moduły foliate-js leżą w public/foliate i ładują się jako zwykłe ES-moduły.
  const url = "/foliate/view.js";
  foliateLoaded ??= import(/* @vite-ignore */ url);
  return foliateLoaded;
}
function loadOverlayer() {
  const url = "/foliate/overlayer.js";
  overlayerLoaded ??= import(/* @vite-ignore */ url);
  return overlayerLoaded;
}

const HIGHLIGHT: Record<AnnotationColor, string> = { yellow: "#f5d90a", green: "#4ade80", blue: "#60a5fa", pink: "#f472b6" };
type Selection = { cfi: string; text: string };

function bookCss(prefs: ReaderPrefs): string {
  const colors = COLORS[prefs.theme];
  const family =
    prefs.font === "serif" ? "Georgia, 'Palatino Linotype', serif" : prefs.font === "sans" ? "'Segoe UI', Arial, sans-serif" : null;
  return `
    @namespace epub "http://www.idpf.org/2007/ops";
    html { color-scheme: ${prefs.theme === "dark" ? "dark" : "light"}; font-size: ${prefs.fontSize}px; }
    html, body { background: ${colors.bg} !important; color: ${colors.fg} !important; }
    ${family ? `body, p, li, div, span, blockquote, td { font-family: ${family} !important; }` : ""}
    p, li, blockquote, dd { line-height: ${prefs.lineHeight}; hyphens: auto; -webkit-hyphens: auto; widows: 2; orphans: 2; }
    a:link, a:visited { color: ${colors.link}; }
    pre { white-space: pre-wrap !important; }
    ${prefs.theme === "dark" ? "img, svg { filter: brightness(0.9); } * { border-color: #555 !important; }" : ""}
    aside[epub|type~="footnote"], aside[epub|type~="endnote"], aside[epub|type~="rearnote"] { display: none; }
  `;
}

type Props = { digitalId: string; bookId: string; title: string; onClose: () => void };

export function EbookReader({ digitalId, bookId, title, onClose }: Props) {
  const { t, locale } = useI18n();
  const host = useRef<HTMLDivElement | null>(null);
  const view = useRef<FoliateView | null>(null);
  const [prefs, setPrefs] = useState<ReaderPrefs>(DEFAULTS);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [toc, setToc] = useState<TocItem[]>([]);
  const [showToc, setShowToc] = useState(false);
  const [fraction, setFraction] = useState(0);
  const [chapter, setChapter] = useState("");
  const [fixed, setFixed] = useState(false);
  const [zoom, setZoom] = useState("fit-page");
  const position = useRef<{ cfi: string | null; fraction: number }>({ cfi: null, fraction: 0 });
  /** Czy książka naprawdę się otworzyła i zgłosiła miejsce — bez tego nie nadpisujemy zapisanej pozycji. */
  const moved = useRef(false);
  const started = useRef(Date.now());
  const lastActivity = useRef(Date.now());
  const saveTimer = useRef<number | null>(null);
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const [notes, setNotes] = useState<Annotation[]>([]);
  const notesRef = useRef<Annotation[]>([]);
  notesRef.current = notes;
  const [showNotes, setShowNotes] = useState(false);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [activeNote, setActiveNote] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  function persist() {
    if (!moved.current) return;
    // Czas czytania liczymy tylko do ostatniej aktywności (+2 min), żeby czytnik otwarty na noc nie dopisywał godzin.
    const minutes = readingMinutes(started.current, lastActivity.current, Date.now());
    started.current = Date.now();
    void api.saveEbookPosition(digitalId, position.current.cfi, position.current.fraction, minutes > 0 ? minutes : undefined).catch(() => {});
  }

  useEffect(() => {
    let alive = true;
    let element: FoliateView | null = null;
    (async () => {
      try {
        const [info, saved, savedNotes] = await Promise.all([
          api.ebookFile(digitalId),
          api.readerSettings().catch(() => ({})),
          api.annotations(digitalId).catch(() => [] as Annotation[]),
        ]);
        const merged = { ...DEFAULTS, ...(saved as Partial<ReaderPrefs>) };
        if (!alive) return;
        setPrefs(merged);
        setNotes(savedNotes);
        notesRef.current = savedNotes;
        await loadFoliate();
        const { Overlayer } = await loadOverlayer();
        const response = await fetch(fileSrc(info.path));
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const blob = await response.blob();
        if (!alive) return;
        element = document.createElement("foliate-view") as FoliateView;
        element.style.width = "100%";
        element.style.height = "100%";
        host.current?.append(element);
        view.current = element;
        element.addEventListener("relocate", (event) => {
          const detail = (event as CustomEvent).detail as { fraction?: number; cfi?: string; tocItem?: { label?: string } };
          position.current = { cfi: detail.cfi ?? position.current.cfi, fraction: detail.fraction ?? position.current.fraction };
          moved.current = true;
          lastActivity.current = Date.now();
          setFraction(detail.fraction ?? 0);
          setChapter(detail.tocItem?.label ?? "");
          if (saveTimer.current) window.clearTimeout(saveTimer.current);
          saveTimer.current = window.setTimeout(() => persist(), 2000);
        });
        // Zaznaczenie tekstu w rozdziale: pasek z „Zakreśl”, „Notatka”, „Słownik”, „Tłumacz”.
        element.addEventListener("load", (event) => {
          const { doc, index } = (event as CustomEvent).detail as { doc: Document; index: number };
          doc.addEventListener("pointerup", () => {
            window.setTimeout(() => {
              const picked = doc.getSelection();
              if (!picked || picked.isCollapsed || picked.rangeCount === 0) return;
              const text = picked.toString().trim();
              if (!text) return;
              try {
                setSelection({ cfi: element!.getCFI(index, picked.getRangeAt(0)), text: text.slice(0, 5000) });
              } catch {
                // zaznaczenie poza treścią książki
              }
            }, 0);
          });
          doc.addEventListener("keydown", () => {
            lastActivity.current = Date.now();
          });
        });
        // Zakreślenia rysuje foliate na warstwie każdego rozdziału po jego wczytaniu.
        element.addEventListener("create-overlay", () => {
          for (const note of notesRef.current) void element!.addAnnotation({ value: note.cfi, color: note.color }).catch(() => {});
        });
        element.addEventListener("draw-annotation", (event) => {
          const { draw, annotation } = (event as CustomEvent).detail as { draw: (fn: HighlightDraw, options: { color: string }) => void; annotation: { color?: AnnotationColor } };
          draw(Overlayer.highlight, { color: HIGHLIGHT[annotation.color ?? "yellow"] ?? HIGHLIGHT.yellow });
        });
        element.addEventListener("show-annotation", (event) => {
          const { value } = (event as CustomEvent).detail as { value: string };
          const found = notesRef.current.find((note) => note.cfi === value);
          if (found) {
            setActiveNote(found.id);
            setShowNotes(true);
          }
        });
        await element.open(new File([blob], info.name));
        const isFixed = Boolean(element.isFixedLayout);
        setFixed(isFixed);
        if (isFixed) {
          element.renderer.setAttribute("zoom", "fit-page");
        } else {
          element.renderer.setAttribute("flow", merged.flow);
          element.renderer.setAttribute("gap", "6%");
          element.renderer.setAttribute("margin", "48px");
          element.renderer.setAttribute("max-inline-size", "760px");
          element.renderer.setAttribute("max-column-count", "2");
          element.renderer.setStyles?.(bookCss(merged));
        }
        setToc(element.book.toc ?? []);
        let opened = false;
        if (info.location) {
          try {
            await element.init({ lastLocation: info.location });
            opened = true;
          } catch {
            opened = false;
          }
        }
        if (!opened && info.fraction) {
          try {
            await element.goToFraction(info.fraction);
            opened = true;
          } catch {
            opened = false;
          }
        }
        if (!opened) await element.renderer.next();
        if (alive) setLoading(false);
        // Okładka z pliku, jeśli książka jeszcze jej nie ma.
        element.book.getCover?.()
          .then(async (cover) => {
            if (!cover) return;
            const bytes = new Uint8Array(await cover.arrayBuffer());
            if (bytes.length < 6_000_000) await api.ebookCover(bookId, bytes);
          })
          .catch(() => {});
      } catch (cause) {
        if (alive) {
          setError(`${t("readerOpenError")}: ${errorText(cause)}`);
          setLoading(false);
        }
      }
    })();
    return () => {
      alive = false;
      if (saveTimer.current) window.clearTimeout(saveTimer.current);
      persist();
      try {
        element?.close();
      } catch {
        // foliate może rzucić przy zamykaniu nie w pełni otwartej książki
      }
      element?.remove();
      view.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [digitalId]);

  // Zmiana wyglądu bez ponownego otwierania książki.
  useEffect(() => {
    const element = view.current;
    if (!element || fixed) return;
    element.renderer.setAttribute("flow", prefs.flow);
    element.renderer.setStyles?.(bookCss(prefs));
  }, [prefs, fixed]);

  useEffect(() => {
    if (fixed) view.current?.renderer.setAttribute("zoom", zoom);
  }, [zoom, fixed]);

  async function highlight(color: AnnotationColor, withNote: boolean) {
    if (!selection) return;
    try {
      const saved = await api.saveAnnotation({ digitalId, cfi: selection.cfi, text: selection.text, color });
      setNotes((current) => [...current, saved]);
      await view.current?.addAnnotation({ value: saved.cfi, color: saved.color });
      setSelection(null);
      if (withNote) {
        setActiveNote(saved.id);
        setShowNotes(true);
      }
    } catch (cause) {
      setNotice(errorText(cause));
    }
  }

  async function changeNote(note: Annotation, patch: { note?: string | null; color?: AnnotationColor }) {
    try {
      const saved = await api.saveAnnotation({ id: note.id, digitalId, cfi: note.cfi, note: patch.note ?? note.note, color: patch.color ?? note.color });
      setNotes((current) => current.map((item) => (item.id === saved.id ? saved : item)));
      if (patch.color) await view.current?.addAnnotation({ value: saved.cfi, color: saved.color });
    } catch (cause) {
      setNotice(errorText(cause));
    }
  }

  async function removeNote(note: Annotation) {
    try {
      await api.deleteAnnotation(note.id);
      setNotes((current) => current.filter((item) => item.id !== note.id));
      await view.current?.deleteAnnotation({ value: note.cfi });
    } catch (cause) {
      setNotice(errorText(cause));
    }
  }

  async function exportNotes() {
    try {
      const path = await api.exportAnnotations(digitalId);
      if (path) setNotice(`${t("readerExported")}: ${path}`);
    } catch (cause) {
      setNotice(errorText(cause));
    }
  }

  function lookup(mode: "dictionary" | "translate") {
    if (!selection) return;
    void api.lookupWord(selection.text, mode, locale).catch((cause) => setNotice(errorText(cause)));
  }

  function update(patch: Partial<ReaderPrefs>) {
    const next = { ...prefsRef.current, ...patch };
    setPrefs(next);
    void api.readerSettings(next).catch(() => {});
  }

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      lastActivity.current = Date.now();
      // W polu notatki spacja i strzałki piszą tekst, a nie przewracają stron.
      const target = event.target as HTMLElement | null;
      if (target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT" || target.tagName === "SELECT" || target.isContentEditable)) return;
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      } else if (event.key === "ArrowLeft" || event.key === "PageUp") {
        void view.current?.prev();
      } else if (event.key === "ArrowRight" || event.key === "PageDown" || (event.key === " " && !event.shiftKey)) {
        event.preventDefault();
        void view.current?.next();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const colors = COLORS[prefs.theme];
  const bar = "flex flex-wrap items-center gap-2 bg-binding px-3 py-2 text-sheet dark:bg-binding-deep";
  const btn = "rounded-sm px-2 py-1 hover:bg-sheet/15";

  return (
    <div data-ebook-reader className="fixed inset-0 z-50 flex flex-col" style={{ background: colors.bg }} role="dialog" aria-modal="true" aria-label={title}>
      <div className={bar}>
        <button type="button" className={btn} onClick={onClose}>← {t("readerBack")}</button>
        <button type="button" className={btn} onClick={() => setShowToc(!showToc)} aria-expanded={showToc} disabled={toc.length === 0}>☰ {t("readerToc")}</button>
        <button type="button" className={btn} onClick={() => setShowNotes(!showNotes)} aria-expanded={showNotes}>✎ {t("readerNotes")}{notes.length ? ` (${notes.length})` : ""}</button>
        <p className="min-w-0 flex-1 truncate text-center font-display text-lg">{title}{chapter ? <span className="text-sm text-sheet/70"> · {chapter}</span> : null}</p>
        {fixed ? (
          <select value={zoom} onChange={(event) => setZoom(event.target.value)} className="bg-transparent text-sheet">
            <option value="fit-page" className="text-ink">{t("readerZoomFit")}</option>
            <option value="fit-width" className="text-ink">{t("readerZoomWidth")}</option>
          </select>
        ) : (
          <>
            <button type="button" className={btn} onClick={() => update({ fontSize: Math.max(12, prefs.fontSize - 1) })} aria-label={t("readerFontSmaller")} title={t("readerFontSmaller")}>A−</button>
            <span className="w-10 text-center text-sm tabular-nums">{prefs.fontSize}px</span>
            <button type="button" className={btn} onClick={() => update({ fontSize: Math.min(36, prefs.fontSize + 1) })} aria-label={t("readerFontLarger")} title={t("readerFontLarger")}>A+</button>
            <select value={prefs.font} onChange={(event) => update({ font: event.target.value as Font })} className="bg-transparent text-sheet" aria-label={t("readerFont")} title={t("readerFont")}>
              <option value="publisher" className="text-ink">{t("readerFontPublisher")}</option>
              <option value="serif" className="text-ink">{t("readerFontSerif")}</option>
              <option value="sans" className="text-ink">{t("readerFontSans")}</option>
            </select>
            <select value={prefs.lineHeight} onChange={(event) => update({ lineHeight: Number(event.target.value) })} className="bg-transparent text-sheet" aria-label={t("readerLineHeight")} title={t("readerLineHeight")}>
              {[1.2, 1.4, 1.5, 1.7, 2].map((value) => <option key={value} value={value} className="text-ink">↕ {value}</option>)}
            </select>
            <button type="button" className={btn} onClick={() => update({ flow: prefs.flow === "paginated" ? "scrolled" : "paginated" })}>
              {prefs.flow === "paginated" ? t("readerFlowPaged") : t("readerFlowScrolled")}
            </button>
          </>
        )}
        <select value={prefs.theme} onChange={(event) => update({ theme: event.target.value as ReaderTheme })} className="bg-transparent text-sheet" aria-label={t("readerThemeLabel")} title={t("readerThemeLabel")}>
          <option value="light" className="text-ink">{t("readerThemeLight")}</option>
          <option value="sepia" className="text-ink">{t("readerThemeSepia")}</option>
          <option value="dark" className="text-ink">{t("readerThemeDark")}</option>
        </select>
      </div>
      <div className="relative flex min-h-0 flex-1">
        {showToc ? (
          <nav className="w-72 shrink-0 overflow-auto border-r border-rule bg-sheet p-3 text-ink dark:border-night-rule dark:bg-night-sheet dark:text-night-ink" aria-label={t("readerToc")}>
            <TocList items={toc} onGo={(href) => { void view.current?.goTo(href); setShowToc(false); }} />
          </nav>
        ) : null}
        <button type="button" className="w-10 shrink-0 text-2xl opacity-40 hover:opacity-90" style={{ color: colors.fg }} onClick={() => void view.current?.prev()} aria-label={t("readerPrev")}>‹</button>
        <div ref={host} className={`min-w-0 flex-1 ${prefs.theme === "dark" && fixed ? "[&_foliate-view]:invert [&_foliate-view]:hue-rotate-180" : ""}`} />
        <button type="button" className="w-10 shrink-0 text-2xl opacity-40 hover:opacity-90" style={{ color: colors.fg }} onClick={() => void view.current?.next()} aria-label={t("readerNext")}>›</button>
        {showNotes ? (
          <aside className="flex w-80 shrink-0 flex-col overflow-auto border-l border-rule bg-sheet p-3 text-ink dark:border-night-rule dark:bg-night-sheet dark:text-night-ink" aria-label={t("readerNotes")}>
            <div className="flex items-center justify-between gap-2">
              <h2 className="font-display text-xl">{t("readerNotes")}</h2>
              <button type="button" className="text-sm underline disabled:opacity-50" disabled={notes.length === 0} onClick={() => void exportNotes()}>{t("readerExportNotes")}</button>
            </div>
            {notes.length === 0 ? <p className="mt-3 text-sm text-muted">{t("readerNoNotes")}</p> : null}
            <ul className="mt-3 space-y-4">
              {notes.map((note) => (
                <li key={note.id} className={`border-l-4 pl-2 ${activeNote === note.id ? "bg-paper dark:bg-night" : ""}`} style={{ borderColor: HIGHLIGHT[note.color] }}>
                  <button type="button" className="block w-full text-left text-sm italic" onClick={() => { setActiveNote(note.id); void view.current?.goTo(note.cfi); }}>
                    „{note.text.length > 240 ? `${note.text.slice(0, 240)}…` : note.text}”
                  </button>
                  <textarea
                    key={`${note.id}-${note.updatedAt}`}
                    defaultValue={note.note ?? ""}
                    placeholder={t("readerNotePlaceholder")}
                    autoFocus={activeNote === note.id && !note.note}
                    onBlur={(event) => {
                      const value = event.target.value.trim();
                      if (value !== (note.note ?? "")) void changeNote(note, { note: value || null });
                    }}
                    className="mt-1 w-full border border-rule bg-transparent p-1 text-sm dark:border-night-rule"
                    rows={2}
                  />
                  <div className="mt-1 flex items-center gap-1" role="group" aria-label={t("readerColor")}>
                    {(Object.keys(HIGHLIGHT) as AnnotationColor[]).map((color) => (
                      <button key={color} type="button" className={`h-4 w-4 rounded-full ${note.color === color ? "ring-2 ring-stamp" : ""}`} style={{ background: HIGHLIGHT[color] }} onClick={() => void changeNote(note, { color })} aria-label={`${t("readerColor")}: ${color}`} />
                    ))}
                    <button type="button" className="ml-auto text-xs text-stamp" onClick={() => void removeNote(note)}>{t("readerDeleteNote")}</button>
                  </div>
                </li>
              ))}
            </ul>
          </aside>
        ) : null}
        {selection ? (
          <div className="absolute inset-x-0 top-2 z-10 mx-auto flex w-fit max-w-[90%] flex-wrap items-center gap-2 rounded-sm bg-binding px-3 py-2 text-sm text-sheet shadow-lg dark:bg-binding-deep" role="toolbar" aria-label={t("readerHighlight")}>
            <span className="max-w-[16rem] truncate italic text-sheet/80">„{selection.text}”</span>
            {(Object.keys(HIGHLIGHT) as AnnotationColor[]).map((color) => (
              <button key={color} type="button" className="h-5 w-5 rounded-full border border-sheet/40" style={{ background: HIGHLIGHT[color] }} onClick={() => void highlight(color, false)} aria-label={`${t("readerHighlight")}: ${color}`} title={t("readerHighlight")} />
            ))}
            <button type="button" className={btn} onClick={() => void highlight("yellow", true)}>✎ {t("readerAddNote")}</button>
            <button type="button" className={btn} onClick={() => lookup("dictionary")}>{t("readerDictionary")}</button>
            <button type="button" className={btn} onClick={() => lookup("translate")}>{t("readerTranslate")}</button>
            <button type="button" className={btn} onClick={() => setSelection(null)} aria-label={t("readerSelectionClose")}>✕</button>
          </div>
        ) : null}
        {notice ? (
          <p className="absolute inset-x-0 bottom-2 z-10 mx-auto w-fit max-w-[90%] bg-sheet px-3 py-2 text-sm text-ink shadow dark:bg-night-sheet dark:text-night-ink" role="status">
            {notice} <button type="button" className="ml-2 underline" onClick={() => setNotice(null)}>✕</button>
          </p>
        ) : null}
        {loading ? <p className="absolute inset-0 flex items-center justify-center" style={{ color: colors.fg }}>{t("readerLoading")}</p> : null}
        {error ? <p className="absolute inset-x-0 top-10 mx-auto max-w-lg border-l-2 border-stamp bg-sheet p-4 text-stamp" role="alert">{error}</p> : null}
      </div>
      <div className="flex items-center gap-3 px-4 py-2 text-sm" style={{ color: colors.fg }}>
        <input
          type="range"
          className="range-accent flex-1"
          min={0}
          max={1000}
          value={Math.round(fraction * 1000)}
          onChange={(event) => void view.current?.goToFraction(Number(event.target.value) / 1000)}
          aria-label="%"
        />
        <span className="w-12 text-right tabular-nums">{Math.round(fraction * 100)}%</span>
      </div>
    </div>
  );
}

function TocList({ items, onGo }: { items: TocItem[]; onGo: (href: string) => void }) {
  return (
    <ul className="text-sm">
      {items.map((item, index) => (
        <li key={`${item.href}-${index}`}>
          <button type="button" className="block w-full rounded-sm px-2 py-1 text-left hover:bg-paper dark:hover:bg-night" onClick={() => onGo(item.href)}>{item.label}</button>
          {item.subitems?.length ? <div className="pl-3"><TocList items={item.subitems} onGo={onGo} /></div> : null}
        </li>
      ))}
    </ul>
  );
}
