import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource/newsreader/400.css";
import "@fontsource/newsreader/600.css";
import "@fontsource/sora/400.css";
import "@fontsource/sora/500.css";
import "./index.css";
import { App } from "./App";
import { I18nProvider } from "./i18n";
import { UiProvider } from "./ui";
import { applyTheme, storedTheme } from "./theme";

// Tryb demonstracyjny (zrzuty do Microsoft Store) — tylko w `npm run dev` z ?demo w adresie.
if (import.meta.env.DEV && new URLSearchParams(location.search).has("demo")) {
  const { installDemo } = await import("./demo");
  installDemo();
}

applyTheme(storedTheme());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <I18nProvider>
      <UiProvider>
        <App />
      </UiProvider>
    </I18nProvider>
  </StrictMode>,
);
