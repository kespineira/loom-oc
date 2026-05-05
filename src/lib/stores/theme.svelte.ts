import { browser } from "$app/environment";

export type Theme = "dark" | "light";

const STORAGE_KEY = "loom:theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

function hasOverride(): boolean {
  if (!browser) return false;
  const stored = localStorage.getItem(STORAGE_KEY);
  return stored === "dark" || stored === "light";
}

function systemTheme(): Theme {
  if (typeof window === "undefined" || !window.matchMedia) return "dark";
  return window.matchMedia(DARK_QUERY).matches ? "dark" : "light";
}

function detectInitial(): Theme {
  if (!browser) return "dark";
  const stored = localStorage.getItem(STORAGE_KEY);
  if (stored === "dark" || stored === "light") return stored;
  return systemTheme();
}

function createTheme() {
  const initial = detectInitial();
  let value = $state<Theme>(initial);

  function apply(next: Theme) {
    if (!browser) return;
    if (next === "light") {
      document.documentElement.dataset.theme = "light";
    } else {
      delete document.documentElement.dataset.theme;
    }
  }

  if (browser) {
    apply(initial);
    // React to system theme changes only when the user has no explicit override.
    if (typeof window !== "undefined" && window.matchMedia) {
      const mql = window.matchMedia(DARK_QUERY);
      const onChange = (e: MediaQueryListEvent) => {
        if (hasOverride()) return;
        const next: Theme = e.matches ? "dark" : "light";
        value = next;
        apply(next);
      };
      // addEventListener is supported in all modern browsers / Tauri webviews.
      mql.addEventListener("change", onChange);
    }
  }

  return {
    get value() {
      return value;
    },
    set(next: Theme) {
      value = next;
      if (browser) {
        localStorage.setItem(STORAGE_KEY, next);
        apply(next);
      }
    },
    toggle() {
      this.set(value === "dark" ? "light" : "dark");
    },
  };
}

export const theme = createTheme();
