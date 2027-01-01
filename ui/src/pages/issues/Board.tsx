import { useState } from "react";
import { Layers } from "lucide-react";
import { IssueTypeBadge } from "../../components/IssueTypeBadge";
import type { IssueInfo } from "../../hooks/useApi";
import { useT } from "../../i18n/t";
import { columnOf, COLUMNS, columnWords, type ActiveRun } from "../../lib/work";
import { Whereabouts } from "./IssueRow";
import { Button } from "@/components/ui/button";

const LATELY = 10;

/** A place for each issue, as the engine sees it; nothing to drag, for the engine moves them (PDR-031). */
export function Board({ issues, runs, held, onOpen }: { issues: IssueInfo[]; runs: Map<string, ActiveRun>; held: Map<string, string>; onOpen: (key: string) => void }) {
  const t = useT();
  const [all, setAll] = useState(false);
  return (
    <div className="flex min-h-0 flex-1 snap-x scroll-px-8 gap-3 overflow-x-auto px-8 py-4 max-[820px]:scroll-px-4 max-[820px]:px-4">
      {COLUMNS.map((c) => {
        const here = issues.filter((i) => columnOf(i) === c);
        const shown = c === "done" && !all ? here.slice(0, LATELY) : here;
        return (
          <section key={c} aria-label={columnWords(t, c)} className="flex w-64 min-w-56 flex-1 snap-start flex-col rounded-lg bg-muted/60">
            <h2 className={`flex items-center gap-2 px-3 py-2 text-sm font-medium ${c === "needs_person" && here.length > 0 ? "text-warning" : ""}`}>
              {columnWords(t, c)} <span className="font-normal text-muted-foreground tabular-nums">{here.length}</span>
            </h2>
            <div className="min-h-0 flex-1 space-y-2 overflow-y-auto px-2 pb-2">
              {shown.map((i) => (
                <button key={i.key} data-issue={i.key} type="button" className="card block w-full space-y-1.5 p-3 text-left hover:border-input" onClick={() => onOpen(i.key)}>
                  <span className="flex items-center gap-2 text-xs text-muted-foreground">
                    <span className="flex-1 font-mono">{i.key}</span>
                    <IssueTypeBadge type={i.issue_type} />
                  </span>
                  <span className="line-clamp-3 text-sm">{i.title}</span>
                  <span className="block text-xs text-muted-foreground empty:hidden">{c !== "done" && <Whereabouts issue={i} run={runs.get(i.key)} held={held.get(i.key)} />}</span>
                  {i.topic && (
                    <span className="flex items-center gap-1 text-xs text-muted-foreground">
                      <Layers aria-hidden className="size-3.5 shrink-0" /> <span className="truncate">{i.topic.title}</span>
                    </span>
                  )}
                </button>
              ))}
              {here.length === 0 && <p className="px-1 py-2 text-xs text-muted-foreground">{t("没有", "None")}</p>}
              {shown.length < here.length && (
                <Button variant="ghost" size="sm" className="w-full" onClick={() => setAll(true)}>
                  {t(`还有 ${here.length - shown.length} 个更早的`, `${here.length - shown.length} earlier ones`)}
                </Button>
              )}
            </div>
          </section>
        );
      })}
    </div>
  );
}
