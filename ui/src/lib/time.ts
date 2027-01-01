import type { Locale } from "../i18n/LocaleContext";

let locale: Locale = "zh-CN";

/** Set with the language of the pages; they are drawn anew when it changes. */
export function setTimeLocale(l: Locale) {
  locale = l;
}

/** Local "MM-DD HH:mm" for an RFC 3339 timestamp; relative for the last hour. */
export function formatTime(ts: string | undefined | null): string {
  if (!ts) return "—";
  const d = new Date(ts);
  if (Number.isNaN(d.getTime())) return ts;
  const zh = locale !== "en";
  const diff = (Date.now() - d.getTime()) / 1000;
  const minutes = Math.floor(Math.abs(diff) / 60);
  if (diff >= 0 && diff < 60) return zh ? "刚刚" : "just now";
  if (diff >= 0 && diff < 3600) return zh ? `${minutes} 分钟前` : `${minutes} min ago`;
  if (diff < 0 && diff > -3600) return zh ? `${minutes + 1} 分钟后` : `in ${minutes + 1} min`;
  const p = (n: number) => String(n).padStart(2, "0");
  const day = `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
  // Around the new year "12-31" is still clear; half a year later it is not.
  return Math.abs(diff) < 180 * 86400 ? day : `${d.getFullYear()}-${day}`;
}

export const minutesSince = (ts: string) => (Date.now() - new Date(ts).getTime()) / 60000;
