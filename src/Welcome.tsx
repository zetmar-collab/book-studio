import { useState } from "react";
import { api } from "./api";
import { useI18n } from "./i18n";
import { errorText } from "./types";

/** Pierwsze uruchomienie: użytkownik wskazuje miejsce, a program tworzy tam folder biblioteki. */
export function Welcome({ onCreated }: { onCreated: () => void }) {
  const { t, locale, setLocale } = useI18n();
  const [name, setName] = useState("Biblioteka Book Studio");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function create() {
    setError(null);
    const parent = await api.pickFolder();
    if (!parent) return;
    const clean = name.replace(/[\/:*?"<>|]/g, "_").trim() || "Biblioteka Book Studio";
    setBusy(true);
    try {
      const base = parent.replace(/[\\/]+$/, "");
      await api.saveSettings({ libraryDir: `${base}\\${clean}`, locale });
      onCreated();
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full items-center justify-center bg-binding p-6 text-sheet dark:bg-binding-deep">
      <div className="max-w-xl">
        <p className="font-display text-6xl leading-none">Book Studio</p>
        <p className="mt-3 text-sheet/80">{t("appTaglineStudio")}</p>
        <h1 className="mt-10 font-display text-3xl">{t("welcomeTitle")}</h1>
        <p className="mt-3 text-sheet/85">{t("welcomeLead")}</p>
        <label className="mt-6 block text-sm text-sheet/80">
          {t("welcomeName")}
          <input value={name} onChange={(event) => setName(event.target.value)} className="mt-1 block w-full border border-sheet/30 bg-sheet/10 px-3 py-2 text-sheet" />
        </label>
        <p className="mt-2 text-xs text-sheet/70">Ebooki · Audiobooki · Okładki · Kopie zapasowe</p>
        <div className="mt-6 flex flex-wrap items-center gap-3">
          <button type="button" disabled={busy} onClick={() => void create()} className="bg-stamp px-5 py-3 text-sheet disabled:opacity-50">{t("welcomeCreate")}</button>
          <button type="button" onClick={() => setLocale(locale === "pl" ? "en" : "pl")} className="px-3 py-2 text-sheet/80 underline">{locale === "pl" ? "English" : "Polski"}</button>
        </div>
        {error ? <p className="mt-4 border-l-2 border-stamp pl-3" role="alert">{error}</p> : null}
      </div>
    </div>
  );
}
