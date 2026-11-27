import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, fileSrc } from "./api";
import { useI18n } from "./i18n";
import { formatDuration } from "./i18n-studio";
import { errorText, type Audiobook, type AudioBookmark } from "./types";

const SPEEDS = [0.5, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];
const SLEEP = [0, 15, 30, 45, 60, 90];
const SAVE_EVERY_MS = 5000;

type Props = {
  bookId: string;
  autoplay: boolean;
  onClose: () => void;
  onChanged: () => void;
};

function joinPath(base: string, relative: string): string {
  return `${base.replace(/[\\/]+$/, "")}\\${relative.replace(/\//g, "\\")}`;
}

/** Odtwarzacz audiobooka: jeden element <audio>, pliki jako rozdziały, czas liczony dla całej książki. */
export function AudioPlayer({ bookId, autoplay, onClose, onChanged }: Props) {
  const { t } = useI18n();
  const audio = useRef<HTMLAudioElement | null>(null);
  const [book, setBook] = useState<Audiobook | null>(null);
  const [title, setTitle] = useState("");
  const [author, setAuthor] = useState("");
  const [cover, setCover] = useState<string | null>(null);
  const [fileIndex, setFileIndex] = useState(0);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [durations, setDurations] = useState<number[]>([]);
  const [expanded, setExpanded] = useState(false);
  const [bookmarks, setBookmarks] = useState<AudioBookmark[]>([]);
  const [sleepMin, setSleepMin] = useState(0);
  const [sleepEnd, setSleepEnd] = useState<number | null>(null);
  const [sleepChapter, setSleepChapter] = useState(false);
  const [now, setNow] = useState(Date.now());
  const [error, setError] = useState<string | null>(null);
  const pendingSeek = useRef<number | null>(null);
  const listened = useRef(0);
  const lastTick = useRef<number | null>(null);
  const pausedAt = useRef<number | null>(null);
  const shouldPlay = useRef(autoplay);

  // Wczytanie audiobooka i danych książki.
  useEffect(() => {
    let alive = true;
    setError(null);
    setBook(null);
    Promise.all([api.audiobook(bookId), api.getBook(bookId), api.cover(bookId).catch(() => null)])
      .then(([record, details, coverData]) => {
        if (!alive) return;
        if (!record) {
          setError(t("noAudiobook"));
          return;
        }
        if (!record.baseDir) setError(t("audioMissing"));
        setBook(record);
        setTitle(details.book.title);
        setAuthor(details.book.authors.join(", "));
        setCover(coverData);
        setDurations(record.files.map((file) => file.durationMs));
        setBookmarks(Array.isArray(record.bookmarks) ? record.bookmarks : []);
        setSpeed(record.speed || 1);
        const index = Math.min(Math.max(record.positionFile, 0), Math.max(record.files.length - 1, 0));
        setFileIndex(index);
        pendingSeek.current = record.positionMs / 1000;
      })
      .catch((cause) => alive && setError(errorText(cause)));
    return () => {
      alive = false;
    };
  }, [bookId, t]);

  const file = book?.files[fileIndex];
  const src = book?.baseDir && file ? fileSrc(joinPath(book.baseDir, file.path)) : null;

  const offsets = useMemo(() => {
    const out: number[] = [];
    let sum = 0;
    for (const value of durations) {
      out.push(sum);
      sum += value;
    }
    return { starts: out, total: sum };
  }, [durations]);

  const positionMs = (offsets.starts[fileIndex] ?? 0) + time * 1000;

  const save = useCallback(
    (extra?: { finished?: boolean }) => {
      if (!book) return;
      const delta = Math.round(listened.current);
      listened.current = 0;
      const element = audio.current;
      void api
        .saveAudioPosition({
          id: book.id,
          positionFile: fileIndex,
          positionMs: Math.round((element?.currentTime ?? time) * 1000),
          speed,
          listenedDeltaMs: delta,
          finished: extra?.finished,
        })
        .catch(() => {});
    },
    [book, fileIndex, speed, time],
  );

  // Zapis co kilka sekund i przy zamknięciu.
  const saveRef = useRef(save);
  saveRef.current = save;
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (playing) saveRef.current();
    }, SAVE_EVERY_MS);
    return () => window.clearInterval(timer);
  }, [playing]);
  useEffect(() => () => saveRef.current(), []);

  useEffect(() => {
    if (audio.current) audio.current.playbackRate = speed;
  }, [speed, src]);

  // Wyłącznik czasowy z wyciszaniem w ostatnich 10 sekundach.
  useEffect(() => {
    if (!sleepEnd) return;
    const timer = window.setInterval(() => {
      const left = sleepEnd - Date.now();
      setNow(Date.now());
      const element = audio.current;
      if (!element) return;
      if (left <= 0) {
        element.pause();
        element.volume = 1;
        setSleepEnd(null);
        setSleepMin(0);
      } else if (left < 10_000) {
        element.volume = Math.max(0.05, left / 10_000);
      }
    }, 500);
    return () => window.clearInterval(timer);
  }, [sleepEnd]);

  // Klawisze multimedialne i panel systemu (Media Session).
  useEffect(() => {
    if (!("mediaSession" in navigator) || !book) return;
    navigator.mediaSession.metadata = new MediaMetadata({ title, artist: author, album: file?.title ?? "", artwork: cover ? [{ src: cover }] : [] });
    navigator.mediaSession.setActionHandler("play", () => void audio.current?.play());
    navigator.mediaSession.setActionHandler("pause", () => audio.current?.pause());
    navigator.mediaSession.setActionHandler("seekbackward", () => skip(-30));
    navigator.mediaSession.setActionHandler("seekforward", () => skip(30));
    navigator.mediaSession.setActionHandler("previoustrack", () => goToFile(fileIndex - 1, 0));
    navigator.mediaSession.setActionHandler("nexttrack", () => goToFile(fileIndex + 1, 0));
    return () => {
      for (const action of ["play", "pause", "seekbackward", "seekforward", "previoustrack", "nexttrack"] as MediaSessionAction[]) {
        navigator.mediaSession.setActionHandler(action, null);
      }
    };
  });

  function goToFile(index: number, seconds: number, play = playing) {
    if (!book || index < 0 || index >= book.files.length) return;
    save();
    shouldPlay.current = play;
    if (index === fileIndex && audio.current) {
      audio.current.currentTime = seconds;
      setTime(seconds);
      if (play) void audio.current.play();
      return;
    }
    pendingSeek.current = seconds;
    setFileIndex(index);
    setTime(seconds);
  }

  /** Przewija o `seconds` w całej książce, także między plikami. */
  function skip(seconds: number) {
    seekBook(positionMs / 1000 + seconds);
  }

  function seekBook(seconds: number) {
    if (!book) return;
    const target = Math.max(0, Math.min(seconds * 1000, Math.max(offsets.total - 500, 0)));
    let index = offsets.starts.findIndex((start, i) => target >= start && target < start + (durations[i] || 0));
    if (index < 0) index = target <= 0 ? 0 : book.files.length - 1;
    goToFile(index, (target - (offsets.starts[index] ?? 0)) / 1000);
  }

  function toggle() {
    const element = audio.current;
    if (!element) return;
    if (element.paused) {
      // Po dłuższej przerwie cofamy kilka sekund, żeby złapać wątek.
      if (pausedAt.current) {
        const gap = Date.now() - pausedAt.current;
        const back = gap > 30 * 60_000 ? 30 : gap > 5 * 60_000 ? 10 : gap > 60_000 ? 3 : 0;
        if (back) element.currentTime = Math.max(0, element.currentTime - back);
      }
      void element.play().catch((cause) => setError(errorText(cause)));
    } else {
      element.pause();
    }
  }

  function setSleep(minutes: number | "chapter") {
    if (minutes === "chapter") {
      setSleepChapter(true);
      setSleepEnd(null);
      setSleepMin(-1);
      return;
    }
    setSleepChapter(false);
    setSleepMin(minutes);
    setSleepEnd(minutes ? Date.now() + minutes * 60_000 : null);
    if (audio.current) audio.current.volume = 1;
  }

  function persistBookmarks(next: AudioBookmark[]) {
    setBookmarks(next);
    if (book) void api.saveAudioBookmarks(book.id, next).catch((cause) => setError(errorText(cause)));
  }

  function addBookmark() {
    const name = `${file?.title ?? ""} · ${formatDuration(time * 1000)}`.trim();
    persistBookmarks([...bookmarks, { id: crypto.randomUUID(), name, file: fileIndex, ms: Math.round(time * 1000), createdAt: new Date().toISOString() }]);
  }

  // Skróty: spacja, strzałki — tylko gdy fokus nie jest w polu tekstowym.
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable)) return;
      if (document.querySelector("[data-ebook-reader]")) return;
      if (event.code === "Space" && !event.ctrlKey) {
        event.preventDefault();
        toggle();
      } else if (event.ctrlKey && event.key === "ArrowRight") {
        skip(30);
      } else if (event.ctrlKey && event.key === "ArrowLeft") {
        skip(-30);
      } else if (event.ctrlKey && event.key.toLowerCase() === "b") {
        event.preventDefault();
        addBookmark();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const totalMs = offsets.total || book?.totalMs || 0;
  const remaining = Math.max(0, totalMs - positionMs);
  const sleepLeft = sleepEnd ? Math.max(0, sleepEnd - now) : null;
  const button = "rounded-sm px-2 py-1 hover:bg-sheet/15 disabled:opacity-40";

  return (
    <div className="border-t border-rule bg-binding text-sheet print:hidden dark:border-night-rule dark:bg-binding-deep" role="region" aria-label={t("audioSection")}>
      {src ? (
        <audio
          ref={audio}
          src={src}
          preload="auto"
          onLoadedMetadata={(event) => {
            const element = event.currentTarget;
            element.playbackRate = speed;
            if (pendingSeek.current !== null) {
              element.currentTime = Math.min(pendingSeek.current, Math.max(element.duration - 1, 0) || pendingSeek.current);
              pendingSeek.current = null;
            }
            if (Number.isFinite(element.duration) && element.duration > 0) {
              const real = Math.round(element.duration * 1000);
              setDurations((current) => (current[fileIndex] === real ? current : current.map((value, i) => (i === fileIndex ? real : value))));
            }
            if (shouldPlay.current) void element.play().catch(() => {});
          }}
          onTimeUpdate={(event) => {
            const current = event.currentTarget.currentTime;
            setTime(current);
            const stamp = performance.now();
            if (lastTick.current !== null && !event.currentTarget.paused) {
              listened.current += Math.min(stamp - lastTick.current, 2000);
            }
            lastTick.current = stamp;
          }}
          onPlay={() => {
            setPlaying(true);
            shouldPlay.current = true;
            pausedAt.current = null;
            lastTick.current = performance.now();
          }}
          onPause={() => {
            setPlaying(false);
            shouldPlay.current = false;
            pausedAt.current = Date.now();
            lastTick.current = null;
            save();
          }}
          onEnded={() => {
            if (sleepChapter) {
              setSleepChapter(false);
              setSleepMin(0);
              shouldPlay.current = false;
              goToFile(fileIndex + 1, 0, false);
              return;
            }
            if (book && fileIndex + 1 < book.files.length) {
              goToFile(fileIndex + 1, 0, true);
            } else {
              setPlaying(false);
              save({ finished: true });
              onChanged();
            }
          }}
          onError={() => setError(t("audioFileError"))}
        />
      ) : null}
      {expanded && book ? (
        <div className="grid max-h-[45vh] gap-6 overflow-auto border-b border-sheet/15 px-6 py-4 md:grid-cols-2">
          <section>
            <h2 className="font-display text-xl">{t("audioChapters")}</h2>
            <ol className="mt-2 text-sm">
              {book.files.map((item, index) => (
                <li key={item.path}>
                  <button type="button" onClick={() => goToFile(index, 0, true)} className={`flex w-full justify-between gap-3 rounded-sm px-2 py-1 text-left hover:bg-sheet/10 ${index === fileIndex ? "bg-sheet/15" : ""}`}>
                    <span className="truncate">{index + 1}. {item.title}</span>
                    <span className="shrink-0 tabular-nums text-sheet/70">{formatDuration(durations[index] ?? item.durationMs)}</span>
                  </button>
                </li>
              ))}
            </ol>
          </section>
          <section>
            <div className="flex items-center justify-between">
              <h2 className="font-display text-xl">{t("audioBookmarks")}</h2>
              <button type="button" onClick={addBookmark} className="border border-sheet/40 px-2 py-1 text-sm">{t("audioBookmarkAdd")}</button>
            </div>
            {bookmarks.length === 0 ? <p className="mt-2 text-sm text-sheet/70">{t("audioNoBookmarks")}</p> : null}
            <ul className="mt-2 text-sm">
              {bookmarks.map((mark) => (
                <li key={mark.id} className="flex items-center gap-2">
                  <button type="button" onClick={() => goToFile(mark.file, mark.ms / 1000, true)} className="min-w-0 flex-1 truncate rounded-sm px-2 py-1 text-left hover:bg-sheet/10">{mark.name}</button>
                  <button
                    type="button"
                    className="px-1 text-sheet/70"
                    onClick={() => {
                      const name = window.prompt(t("audioBookmarkName"), mark.name);
                      if (name !== null) persistBookmarks(bookmarks.map((item) => (item.id === mark.id ? { ...item, name: name.trim() || item.name } : item)));
                    }}
                    aria-label={t("audioBookmarkName")}
                  >
                    ✎
                  </button>
                  <button type="button" className="px-1 text-sheet/70" onClick={() => persistBookmarks(bookmarks.filter((item) => item.id !== mark.id))} aria-label={t("remove")}>✕</button>
                </li>
              ))}
            </ul>
          </section>
        </div>
      ) : null}
      <div className="flex flex-wrap items-center gap-3 px-4 py-2">
        {cover ? <img src={cover} alt="" className="h-12 w-9 shrink-0 object-cover" /> : <span className="h-12 w-9 shrink-0 bg-sheet/15" aria-hidden />}
        <div className="min-w-0 w-48">
          <p className="truncate font-display text-lg leading-tight">{title || "…"}</p>
          <p className="truncate text-xs text-sheet/75">{file ? `${fileIndex + 1}/${book?.files.length} · ${file.title}` : author}</p>
        </div>
        <div className="flex items-center gap-1" role="group">
          <button type="button" className={button} disabled={!book || fileIndex === 0} onClick={() => goToFile(fileIndex - 1, 0)} title={t("audioPrev")} aria-label={t("audioPrev")}>⏮</button>
          <button type="button" className={button} disabled={!src} onClick={() => skip(-30)} title={t("audioBack")} aria-label={t("audioBack")}>↺30</button>
          <button type="button" className="rounded-full bg-sheet px-4 py-2 text-binding disabled:opacity-40" disabled={!src} onClick={toggle} aria-label={playing ? t("audioPause") : t("audioPlay")}>{playing ? "❚❚" : "▶"}</button>
          <button type="button" className={button} disabled={!src} onClick={() => skip(30)} title={t("audioForward")} aria-label={t("audioForward")}>30↻</button>
          <button type="button" className={button} disabled={!book || fileIndex + 1 >= (book?.files.length ?? 0)} onClick={() => goToFile(fileIndex + 1, 0)} title={t("audioNext")} aria-label={t("audioNext")}>⏭</button>
        </div>
        <div className="flex min-w-[220px] flex-1 items-center gap-2 text-xs tabular-nums">
          <span>{formatDuration(positionMs)}</span>
          <input
            type="range"
            className="range-accent flex-1"
            min={0}
            max={Math.max(1, Math.round(totalMs / 1000))}
            value={Math.round(positionMs / 1000)}
            onChange={(event) => seekBook(Number(event.target.value))}
            aria-label={t("audioListened")}
            disabled={!src}
          />
          <span title={t("audioRemaining")}>-{formatDuration(remaining / speed)}</span>
        </div>
        <label className="flex items-center gap-1 text-xs">
          <span className="sr-only">{t("audioSpeed")}</span>
          <select value={speed} onChange={(event) => setSpeed(Number(event.target.value))} className="bg-transparent text-sheet" title={t("audioSpeed")}>
            {SPEEDS.map((value) => <option key={value} value={value} className="text-ink">{value}×</option>)}
          </select>
        </label>
        <label className="flex items-center gap-1 text-xs" title={t("audioSleep")}>
          <span aria-hidden>☾</span>
          <span className="sr-only">{t("audioSleep")}</span>
          <select
            value={sleepChapter ? "chapter" : String(sleepMin)}
            onChange={(event) => setSleep(event.target.value === "chapter" ? "chapter" : Number(event.target.value))}
            className="bg-transparent text-sheet"
          >
            {SLEEP.map((value) => <option key={value} value={value} className="text-ink">{value ? `${value} ${t("minutesShort")}` : t("audioSleepOff")}</option>)}
            <option value="chapter" className="text-ink">{t("audioSleepChapter")}</option>
          </select>
          {sleepLeft !== null ? <span className="tabular-nums">{formatDuration(sleepLeft)}</span> : null}
        </label>
        <button type="button" className={button} onClick={addBookmark} disabled={!src} title={`${t("audioBookmarkAdd")} (Ctrl+B)`} aria-label={t("audioBookmarkAdd")}>🔖</button>
        <button type="button" className={button} onClick={() => setExpanded(!expanded)} aria-expanded={expanded} title={t("audioExpand")} aria-label={t("audioExpand")}>{expanded ? "▾" : "▴"}</button>
        <button type="button" className={button} onClick={() => { save(); onClose(); }} title={t("audioClose")} aria-label={t("audioClose")}>✕</button>
      </div>
      {error ? <p className="px-4 pb-2 text-sm text-[#ffd7d2]" role="alert">{error}</p> : null}
    </div>
  );
}
