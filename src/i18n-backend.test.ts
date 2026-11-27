import { describe, expect, it } from "vitest";
import { translateBackend } from "./i18n";

// Źródła Rusta jako tekst (Vite wczytuje je w czasie testu), bez części z testami.
const sources = import.meta.glob("../src-tauri/src/**/*.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** Stałe komunikaty błędów zwracane do okna: `Err("…")`, `ok_or_else(|| "…".into())`, `map_err(|_| "…")`. */
function backendMessages(): string[] {
  const found = new Set<string>();
  const patterns = [
    /(?:Err\(|ok_or_else\(\|\| |ok_or\(|map_err\(\|_\| )"((?:[^"\\]|\\.)+)"\s*(?:\.into\(\)|\.to_string\(\)|\.to_owned\(\)|\))/g,
    /return Err\("((?:[^"\\]|\\.)+)"/g,
    /pub const NEWER_SCHEMA: &str = "((?:[^"\\]|\\.)+)"/g,
  ];
  for (const text of Object.values(sources)) {
    const code = text.split("#[cfg(test)]")[0];
    for (const pattern of patterns) {
      for (const match of code.matchAll(pattern)) {
        const message = match[1];
        if (!message.includes("{") && /^[A-ZĄĆĘŁŃÓŚŹŻ]/.test(message)) found.add(message);
      }
    }
  }
  return [...found].sort();
}

describe("komunikaty z backendu", () => {
  it("znajduje komunikaty w źródłach Rusta", () => {
    expect(backendMessages().length).toBeGreaterThan(50);
  });

  it("każdy stały komunikat błędu ma tłumaczenie angielskie", () => {
    const missing = backendMessages().filter((message) => translateBackend(message) === message);
    expect(missing).toEqual([]);
  });
});
