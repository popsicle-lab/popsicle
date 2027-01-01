import { useState } from "react";
import { BookText, Flag, ListChecks, Scale } from "lucide-react";
import type { Navigate } from "../app/router";
import { useT } from "../i18n/t";
import { pageOf, useSpecSearch, type Hit } from "../lib/specs";
import { Loading } from "./Loading";
import { Button } from "@/components/ui/button";

export const HIT_ICON = { rule: Scale, promise: Flag, task: ListChecks, decision: BookText };

export function kindWords(t: (zh: string, en: string) => string, kind: Hit["kind"]) {
  return { rule: t("规则", "Rules"), promise: t("承诺", "Promises"), task: t("任务", "Tasks"), decision: t("决策", "Decisions") }[kind];
}

const STEP = 50;

/** What the search found, kind by kind, and how many more there are. */
export function SearchHits({ query, navigate }: { query: string; navigate: Navigate }) {
  const t = useT();
  const [limit, setLimit] = useState(STEP);
  const { data, error, asked } = useSpecSearch(query, limit);
  if (error) return <div className="error-box">{error}</div>;
  if (!data) {
    return (
      <div className="card">
        <Loading rows={6} />
      </div>
    );
  }
  const kinds = (["rule", "promise", "task", "decision"] as const).filter((k) => data.hits.some((h) => h.kind === k));
  return (
    <div className="space-y-4" aria-live="polite">
      {data.unread.map(([product, why]) => (
        <p key={product} className="text-sm text-warning">
          {t(`没能搜 ${product} 的规则：${why}`, `The rules of ${product} were not searched: ${why}`)}
        </p>
      ))}
      {data.hits.length === 0 && <div className="card empty">{t(`没有同时含有“${asked}”这些词的规则、承诺、任务或决策。`, `Nothing contains all of “${asked}”.`)}</div>}
      {kinds.map((kind) => {
        const Icon = HIT_ICON[kind];
        const hits = data.hits.filter((h) => h.kind === kind);
        return (
          <section key={kind} className="card p-2">
            <h2 className="section-title flex items-center gap-1.5 px-2 pt-1">
              <Icon aria-hidden className="size-3.5" /> {kindWords(t, kind)} <span className="tabular-nums">{hits.length}</span>
            </h2>
            {hits.map((h, i) => (
              <button key={`${h.product}-${h.id}-${h.name}-${i}`} type="button" className="menu-item w-full text-left" onClick={() => navigate(pageOf(h))}>
                <span className="min-w-0 flex-1">
                  <span className={`block truncate ${kind === "rule" ? "font-mono text-xs font-medium" : ""}`}>{h.name}</span>
                  {h.about && kind !== "decision" && <span className="block truncate text-xs text-muted-foreground">{h.about}</span>}
                </span>
                <span className="shrink-0 font-mono text-xs text-muted-foreground">{kind === "task" || kind === "decision" ? h.id : h.product}</span>
              </button>
            ))}
          </section>
        );
      })}
      {data.more > 0 && (
        <div className="flex items-center gap-3 text-sm text-muted-foreground">
          {t(`还有 ${data.more} 条匹配没有显示`, `${data.more} more match and are not shown`)}
          <Button variant="outline" size="sm" onClick={() => setLimit((n) => n + STEP * 2)}>
            {t("再显示一些", "Show more")}
          </Button>
        </div>
      )}
    </div>
  );
}
