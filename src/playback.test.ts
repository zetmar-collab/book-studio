import { describe, expect, it } from "vitest";
import { audioSecondsToSave, chapterAt, IDLE_GRACE_MS, readingMinutes } from "./playback";

describe("zapis miejsca w audiobooku", () => {
  it("bez elementu audio niczego nie zapisuje (nie zeruje pozycji)", () => {
    expect(audioSecondsToSave(null, 120)).toBeNull();
    expect(audioSecondsToSave(null, null)).toBeNull();
  });

  it("przed wczytaniem pliku zapisuje czekające przewinięcie, a nie 0", () => {
    expect(audioSecondsToSave({ currentTime: 0 }, 754.2)).toBe(754.2);
  });

  it("po wczytaniu zapisuje bieżący czas", () => {
    expect(audioSecondsToSave({ currentTime: 31.5 }, null)).toBe(31.5);
  });
});

describe("czas czytania", () => {
  it("liczy czas do teraz przy ciągłej aktywności", () => {
    expect(readingMinutes(0, 9 * 60_000, 10 * 60_000)).toBe(10);
  });

  it("nie dolicza godzin, gdy czytnik był otwarty bez aktywności", () => {
    const minutes = readingMinutes(0, 5 * 60_000, 8 * 3_600_000);
    expect(minutes).toBe((5 * 60_000 + IDLE_GRACE_MS) / 60_000);
  });
});

describe("rozdziały w pliku", () => {
  const marks = [{ startMs: 0 }, { startMs: 60_000 }, { startMs: 120_000 }];
  it("wskazuje ostatni rozdział przed bieżącym miejscem", () => {
    expect(chapterAt(marks, 0)).toBe(0);
    expect(chapterAt(marks, 90_000)).toBe(1);
    expect(chapterAt(marks, 500_000)).toBe(2);
    expect(chapterAt([], 10)).toBe(-1);
  });
});
