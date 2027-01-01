// Every text colour on every surface it may stand on, in both themes: at least 4.5:1 (WCAG AA).
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../src/index.css", import.meta.url), "utf8");
const block = (head) => {
  const body = css.slice(css.indexOf(head));
  return Object.fromEntries([...body.slice(0, body.indexOf("\n}")).matchAll(/--([\w-]+): (#\w{6})/g)].map((m) => [m[1], m[2]]));
};
const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const luminance = (c) => {
  const [r, g, b] = c.map((x) => x / 255).map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};
const tint = (a, b, t) => a.map((x, i) => x * t + b[i] * (1 - t));

let bad = 0;
for (const [theme, head] of [["light", ":root {"], ["dark", "\n.dark {"]]) {
  const v = block(head);
  const check = (text, surface, name) => {
    const r = ratio(text, surface);
    if (r < 4.5) {
      bad++;
      console.error(`${theme}: ${name} ${r.toFixed(2)}:1`);
    }
  };
  for (const text of ["foreground", "muted-foreground", "primary", "success", "warning", "destructive", "violet"]) {
    for (const surface of ["background", "card", "popover", "sidebar", "muted", "accent"]) check(rgb(v[text]), rgb(v[surface]), `${text} on ${surface}`);
    if (text.endsWith("foreground")) continue;
    for (const surface of ["background", "card", "muted"]) check(rgb(v[text]), tint(rgb(v[text]), rgb(v[surface]), 0.1), `${text} on its tint over ${surface}`);
  }
  check(rgb(v["primary-foreground"]), rgb(v.primary), "primary-foreground on primary");
}
console.log(bad ? `${bad} pair(s) below 4.5:1` : "contrast: every pair has at least 4.5:1");
process.exit(bad ? 1 : 0);
