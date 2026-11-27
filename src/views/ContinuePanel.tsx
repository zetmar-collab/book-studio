import { useState } from "react";
import { coverSrc } from "../api";
import { useI18n } from "../i18n";
import type { ContinueItem } from "../types";

type Props = {
  items: ContinueItem[];
  onListen: (bookId: string) => void;
  onRead: (digitalId: string, bookId: string, title: string) => void;
  onOpen: (bookId: string) => void;
};

/** „Kontynuuj”: ostatnio słuchane i czytane, nieukończone pozycje — jedno kliknięcie wraca do miejsca. */
export function ContinuePanel({ items, onListen, onRead, onOpen }: Props) {
  const { t } = useI18n();
  if (items.length === 0) return null;
  return (
    <section className="mb-8" aria-labelledby="continue-title">
      <h2 id="continue-title" className="font-display text-2xl">{t("continueTitle")}</h2>
      <ul className="mt-3 flex gap-4 overflow-x-auto pb-2">
        {items.map((item) => (
          <li key={`${item.kind}-${item.bookId}`} className="w-36 shrink-0">
            <button type="button" className="block w-full text-left" onClick={() => onOpen(item.bookId)}>
              <Cover item={item} />
              <span className="mt-1 block h-1 w-full bg-rule dark:bg-night-rule" aria-hidden>
                <span className="block h-1 bg-stamp" style={{ width: `${Math.min(100, Math.round(item.progress * 100))}%` }} />
              </span>
              <span className="mt-2 line-clamp-2 block font-display text-base leading-tight">{item.title}</span>
              <span className="block truncate text-xs text-muted dark:text-night-muted">{item.authors.join(", ")}</span>
            </button>
            <button
              type="button"
              className="mt-2 w-full bg-binding px-2 py-1 text-sm text-sheet hover:opacity-90"
              onClick={() => (item.kind === "audio" ? onListen(item.bookId) : item.digitalId && onRead(item.digitalId, item.bookId, item.title))}
            >
              {item.kind === "audio" ? `▶ ${t("continueListen")}` : `📖 ${t("continueRead")}`} · {Math.round(item.progress * 100)}%
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Cover({ item }: { item: ContinueItem }) {
  const [broken, setBroken] = useState(false);
  const src = broken ? null : coverSrc(item.coverFile, item.lastAt);
  return src ? (
    <img src={src} alt="" loading="lazy" onError={() => setBroken(true)} className="aspect-[2/3] w-full object-cover" />
  ) : (
    <span className="flex aspect-[2/3] w-full items-end bg-binding p-1 font-display text-sm text-sheet" aria-hidden>{item.title}</span>
  );
}
