export type Token = { text: string; look: string | null };

const KEYWORDS =
  "module import enum type let const function axiom intent goal safety theorem operation example modifies require ensure invariant else reject given expect rationale measure stakeholder realized_by forall exists in if then true false capability lifecycle decreases";

const PARTS = new RegExp(
  [
    /(?<comment>\/\/.*$)/,
    /(?<string>"(?:[^"\\]|\\.)*")/,
    /(?<note>@\w+)/,
    new RegExp(`(?<keyword>\\b(?:${KEYWORDS.split(" ").join("|")})\\b)`),
    /(?<number>\b\d+\b)/,
    /(?<type>\b[A-Z]\w*\b)/,
  ]
    .map((r) => r.source)
    .join("|"),
  "g"
);

const LOOK: Record<string, string> = {
  comment: "text-muted-foreground",
  string: "text-success",
  note: "text-warning",
  keyword: "text-violet",
  number: "text-warning",
  type: "text-primary",
};

/** One line of an .intent file in pieces; none of its strings or comments goes over a line. */
export function tokens(line: string): Token[] {
  const out: Token[] = [];
  let at = 0;
  for (const m of line.matchAll(PARTS)) {
    if (m.index > at) out.push({ text: line.slice(at, m.index), look: null });
    const kind = Object.entries(m.groups ?? {}).find(([, v]) => v !== undefined)?.[0];
    out.push({ text: m[0], look: kind ? LOOK[kind] : null });
    at = m.index + m[0].length;
  }
  if (at < line.length) out.push({ text: line.slice(at), look: null });
  return out;
}

/** First and last line of a declaration with the notes above it, from 0; null when it is not there. */
export function blockOf(lines: string[], name: string): [number, number] | null {
  const head = lines.findIndex((l) => new RegExp(`^(?:intent|safety|theorem|goal|type|enum|operation)\\s+"?${name.replace(/[^\w]/g, "\\$&")}\\b`).test(l));
  if (head < 0) return null;
  let first = head;
  while (first > 0 && /^@/.test(lines[first - 1])) first--;
  let last = head;
  while (last < lines.length - 1 && !/^\}/.test(lines[last])) last++;
  return [first, last];
}
