import type { ThemeId } from "./types";

export const THEMES: ThemeId[] = ["system", "light", "sepia", "ocean", "dark", "graphite"];
const DARK_PALETTES = new Set<ThemeId>(["dark", "graphite"]);
const STORAGE = "book-studio-theme";

export function storedTheme(): ThemeId {
  const value = localStorage.getItem(STORAGE) as ThemeId | null;
  return value && THEMES.includes(value) ? value : "system";
}

/** Ustawia motyw: `data-palette` wybiera kolory, `data-theme` (light/dark) steruje wariantem `dark:`. */
export function applyTheme(theme: ThemeId): void {
  const systemDark = matchMedia("(prefers-color-scheme: dark)").matches;
  const palette: ThemeId = theme === "system" ? (systemDark ? "dark" : "light") : theme;
  const root = document.documentElement;
  root.dataset.palette = palette;
  root.dataset.theme = DARK_PALETTES.has(palette) ? "dark" : "light";
  root.style.colorScheme = DARK_PALETTES.has(palette) ? "dark" : "light";
  localStorage.setItem(STORAGE, theme);
}

export function isDarkNow(): boolean {
  return document.documentElement.dataset.theme === "dark";
}

/** Gdy motyw to „systemowy”, przełącza się razem z Windows. */
export function watchSystemTheme(getTheme: () => ThemeId): () => void {
  const query = matchMedia("(prefers-color-scheme: dark)");
  const onChange = () => {
    if (getTheme() === "system") applyTheme("system");
  };
  query.addEventListener("change", onChange);
  return () => query.removeEventListener("change", onChange);
}
