// Logika zapisu miejsca w odtwarzaczu i czytniku — osobno, żeby dało się ją przetestować.

/** Czas po ostatniej aktywności w czytniku, który jeszcze liczy się do czytania. */
export const IDLE_GRACE_MS = 2 * 60_000;

/**
 * Miejsce w pliku (sekundy) do zapisania. `null` — nie zapisujemy: bez elementu <audio> (brak pliku,
 * odłączony dysk) nie znamy miejsca, a zapis wyzerowałby pozycję. Dopóki plik się wczytuje,
 * przewinięcie czeka w `pending`, a `currentTime` wynosi jeszcze 0.
 */
export function audioSecondsToSave(element: { currentTime: number } | null, pending: number | null): number | null {
  if (!element) return null;
  return pending ?? element.currentTime;
}

/** Minuty czytania od `started` do teraz, ale najwyżej do ostatniej aktywności + IDLE_GRACE_MS. */
export function readingMinutes(started: number, lastActivity: number, now: number): number {
  const end = Math.min(now, lastActivity + IDLE_GRACE_MS);
  return Math.max(0, (end - started) / 60_000);
}

/** Indeks bieżącego rozdziału w pliku (ostatni znacznik nie później niż `ms`), -1 przed pierwszym. */
export function chapterAt(chapters: { startMs: number }[], ms: number): number {
  let current = -1;
  for (let i = 0; i < chapters.length; i++) if (chapters[i].startMs <= ms) current = i;
  return current;
}
