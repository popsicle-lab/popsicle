import { useEffect, useState, type RefObject } from "react";
import { useT } from "../i18n/t";

interface Heading {
  id: string;
  text: string;
  level: number;
}

/** The headings of the text in `of`, and where one is in it. Nothing for a short one. */
export function Toc({ of, content }: { of: RefObject<HTMLElement | null>; content: string }) {
  const t = useT();
  const [list, setList] = useState<Heading[]>([]);
  const [here, setHere] = useState<string | null>(null);
  useEffect(() => {
    const all = [...(of.current?.querySelectorAll<HTMLElement>("h2[id], h3[id]") ?? [])];
    setList(all.map((h) => ({ id: h.id, text: h.textContent ?? "", level: Number(h.tagName[1]) })));
    const seen = new Set<string>();
    const watch = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) seen.add(e.target.id);
          else seen.delete(e.target.id);
        }
        const first = all.find((h) => seen.has(h.id));
        // Between two headings the last one stays.
        if (first) setHere(first.id);
      },
      { rootMargin: "0px 0px -60% 0px" }
    );
    all.forEach((h) => watch.observe(h));
    return () => watch.disconnect();
  }, [of, content]);
  if (list.length < 3) return null;
  return (
    <nav aria-label={t("目录", "Contents")} className="text-sm">
      <h2 className="section-title">{t("目录", "Contents")}</h2>
      <ul className="border-l">
        {list.map((h) => (
          <li key={h.id}>
            <a
              href={`#${h.id}`}
              aria-current={here === h.id ? "location" : undefined}
              className={`-ml-px block border-l py-1 pr-2 hover:text-foreground ${h.level === 3 ? "pl-6" : "pl-3"} ${here === h.id ? "border-primary text-foreground" : "border-transparent text-muted-foreground"}`}
              onClick={(e) => {
                e.preventDefault();
                document.getElementById(h.id)?.scrollIntoView({ block: "start" });
              }}
            >
              {h.text}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
