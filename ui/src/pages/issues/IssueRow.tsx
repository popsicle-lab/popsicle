import { Layers } from "lucide-react";
import { IssueTypeBadge } from "../../components/IssueTypeBadge";
import { StageBar } from "../../components/StageBar";
import { StatusDot } from "../../components/StatusBadge";
import type { IssueInfo } from "../../hooks/useApi";
import { useT } from "../../i18n/t";
import { columnOf, columnWords, who, type ActiveRun } from "../../lib/work";

/** Where an issue is, in a few words: its stage, what it waits for, or what is left to do. */
export function Whereabouts({ issue, run, held }: { issue: IssueInfo; run?: ActiveRun; held?: string }) {
  const t = useT();
  const column = columnOf(issue);
  if (column === "waiting") return <>{t(`等 ${issue.waits_for?.join("、")}`, `after ${issue.waits_for?.join(", ")}`)}</>;
  if (column === "ready" && issue.run_ids.length > 0) return <>{t("阶段都完成了，可以关闭", "every stage is done; it can be closed")}</>;
  // Nothing has to be done before it, and still `next` does not offer it: its directory is in use, say.
  if (column === "ready" && held) return <span className="line-clamp-2 wrap-anywhere">{held}</span>;
  if (!run) return null;
  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-x-2">
      <StageBar index={run.stage_index} total={run.total_stages} className="w-16 shrink-0" />
      <span className="whitespace-nowrap">
        {run.stage} {run.stage_index + 1}/{run.total_stages}
      </span>
      {run.claimed_by && <span className="max-w-28 truncate">{who(run.claimed_by)}</span>}
    </span>
  );
}

export function IssueRow({ issue: i, run, held, on, grouped, onOpen }: { issue: IssueInfo; run?: ActiveRun; held?: string; on: boolean; grouped: string; onOpen: () => void }) {
  const t = useT();
  const column = columnOf(i);
  return (
    <button
      data-issue={i.key}
      type="button"
      aria-current={on ? "true" : undefined}
      onClick={onOpen}
      className={`flex w-full items-center gap-x-3 gap-y-1 @max-3xl:flex-wrap rounded-md px-3 py-2 text-left text-sm hover:bg-muted ${on ? "bg-primary/10" : ""}`}
    >
      <StatusDot status={column === "done" ? "done" : run ? "active" : "open"} />
      <span className="w-[4.5rem] shrink-0 font-mono text-xs text-muted-foreground">{i.key}</span>
      <span className="min-w-0 flex-1 truncate">{i.title}</span>
      <span className="flex min-w-0 items-center gap-3 text-xs text-muted-foreground @max-3xl:w-full @max-3xl:pl-5">
        {grouped !== "status" && column !== "done" && <span className={column === "needs_person" ? "text-warning" : ""}>{columnWords(t, column)}</span>}
        <Whereabouts issue={i} run={run} held={held} />
        {i.topic && grouped !== "topic" && (
          <span className="inline-flex min-w-0 max-w-44 items-center gap-1" title={t(`议题：${i.topic.title}`, `Topic: ${i.topic.title}`)}>
            <Layers aria-hidden className="size-3.5 shrink-0" /> <span className="truncate">{i.topic.title}</span>
          </span>
        )}
        {grouped !== "product" && <span className="hidden w-24 truncate text-right xl:inline">{i.product_id}</span>}
        <span className="@max-3xl:ml-auto">
          <IssueTypeBadge type={i.issue_type} />
        </span>
      </span>
    </button>
  );
}
