import { useSyncExternalStore } from "react";

export type Theme = "system" | "light" | "dark";

const KEY = "popsicle.theme";
const system = window.matchMedia("(prefers-color-scheme: dark)");
const listeners = new Set<() => void>();

const chosen = (): Theme => {
  const t = localStorage.getItem(KEY);
  return t === "light" || t === "dark" ? t : "system";
};

const isDark = () => document.documentElement.classList.contains("dark");

/** index.html does the same before the first paint. */
function apply() {
  const t = chosen();
  document.documentElement.classList.toggle("dark", t === "dark" || (t === "system" && system.matches));
  listeners.forEach((l) => l());
}
system.addEventListener("change", apply);
// Another tab changed it.
window.addEventListener("storage", (e) => e.key === KEY && apply());

export function setTheme(t: Theme) {
  if (t === "system") localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, t);
  apply();
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export const useTheme = () => useSyncExternalStore(subscribe, chosen, chosen);
/** For what draws its own colours: diagrams. */
export const useDark = () => useSyncExternalStore(subscribe, isDark, isDark);
