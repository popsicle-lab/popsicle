import { useCallback } from "react";
import { useLocale } from "./LocaleContext";

/** `t("中文", "English")` — inline bilingual strings for the v2 pages. */
export function useT() {
  const { locale } = useLocale();
  return useCallback((zh: string, en: string) => (locale === "en" ? en : zh), [locale]);
}
