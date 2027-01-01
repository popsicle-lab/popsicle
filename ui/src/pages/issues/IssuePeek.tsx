import { ChevronRight, X } from "lucide-react";
import type { ReactNode } from "react";
import type { Navigate } from "../../app/router";
import { CopyCommand } from "../../components/CopyCommand";
import { IssueTypeBadge } from "../../components/IssueTypeBadge";
import { StageBar } from "../../components/StageBar";
import { StatusDot } from "../../components/StatusBadge";
import type { IssueInfo } from "../../hooks/useApi";
import { useT } from "../../i18n/t";
import { columnOf, columnWords, who, type ActiveRun } from "../../lib/work";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";

interface Props {
  issueKey: string;
  issue?: IssueInfo;
  run?: ActiveRun;
  /** Why `next` does not offer it. */
  held?: string;
  /** Over the page, where there is no room beside it. */
  over: boolean;
  navigate: Navigate;
  onClose: () => void;
}

export function IssuePeek({ issueKey, issue, run, held, over, navigate, onClose }: Props) {
  const t = useT();
  const body = issue ? <Detail issue={issue} run={run} held={held} navigate={navigate} /> : <p className="empty">{t(`没有 ${issueKey} 这个 issue。`, `There is no issue ${issueKey}.`)}</p>;
  if (over) {
    return (
      <Sheet open onOpenChange={(open) => !open && onClose()}>
        <SheetContent className="w-full! gap-0 overflow-y-auto sm:max-w-md!">
          <SheetTitle className="px-5 pt-4 font-mono text-xs font-normal text-muted-foreground">{issueKey}</SheetTitle>
          {body}
        </SheetContent>
      </Sheet>
    );
  }
  return (
    <aside aria-label={issueKey} className="border-l bg-card">
      <div className="sticky top-0 flex items-center border-b bg-card px-5 py-2">
        <span className="flex-1 font-mono text-xs text-muted-foreground">{issueKey}</span>
        <Button variant="ghost" size="icon-sm" onClick={onClose} aria-label={t("关闭", "Close")} title="esc">
          <X />
        </Button>
      </div>
      {body}
    </aside>
  );
}

function Detail({ issue, run, held, navigate }: { issue: IssueInfo; run?: ActiveRun; held?: string; navigate: Navigate }) {
  const t = useT();
  const column = columnOf(issue);
  const toIssue = (key: string) => (
    <button key={key} type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: key })}>
      {key}
    </button>
  );
  return (
    <div className="space-y-6 px-5 py-4">
      <header className="space-y-2">
        <h2 className="text-lg leading-snug font-semibold">{issue.title}</h2>
        <div className="flex flex-wrap gap-1.5">
          <Badge variant={{ done: "success", needs_person: "warning", under_way: "info", awaiting_joint: "info", ready: "neutral", waiting: "neutral" }[column] as "success"}>{columnWords(t, column)}</Badge>
          <IssueTypeBadge type={issue.issue_type} />
          <Badge variant="outline">{issue.priority}</Badge>
        </div>
      </header>

      {run && (
        <button type="button" className="block w-full space-y-1.5 rounded-md border p-3 text-left hover:border-input" onClick={() => navigate({ kind: "pipeline", runId: run.run_id })}>
          <span className="flex items-center gap-2 text-sm">
            <span className="font-medium">{run.stage}</span>
            <span className="flex-1 text-xs text-muted-foreground">{run.claimed_by && who(run.claimed_by)}</span>
            <span className="text-xs text-muted-foreground tabular-nums">
              {run.stage_index + 1}/{run.total_stages}
            </span>
          </span>
          <StageBar index={run.stage_index} total={run.total_stages} />
          {run.last_note && <span className="line-clamp-3 text-xs text-muted-foreground">{run.last_note}</span>}
        </button>
      )}
      {held && (column === "ready" || column === "waiting") && <p className="note wrap-anywhere">{held}</p>}
      {column === "ready" && !held && <CopyCommand command={issue.run_ids.length > 0 ? `popsicle issue close ${issue.key}` : `popsicle issue start ${issue.key}`} />}

      <dl className="grid grid-cols-[5rem_1fr] gap-x-3 gap-y-1.5 text-sm">
        <Line name={t("产品", "Product")}>{issue.product_id}</Line>
        {issue.pipeline && <Line name={t("流水线", "Pipeline")}>{issue.pipeline}</Line>}
        {issue.topic && (
          <Line name={t("议题", "Topic")}>
            <button type="button" className="text-left text-primary hover:underline" onClick={() => navigate({ kind: "topics", topic: issue.topic?.id })}>
              {issue.topic.title}
            </button>
          </Line>
        )}
        {issue.depends_on.length > 0 && (
          <Line name={t("要等", "Waits for")}>
            <span className="flex flex-wrap gap-2">
              {issue.depends_on.map((k) => (
                <span key={k} className="inline-flex items-center gap-1">
                  {toIssue(k)}
                  {!issue.waits_for?.includes(k) && <span className="text-xs text-success">✓</span>}
                </span>
              ))}
            </span>
          </Line>
        )}
      </dl>

      {issue.description && <p className="text-sm leading-relaxed whitespace-pre-wrap">{issue.description}</p>}

      {issue.task_links.length > 0 && (
        <section>
          <h3 className="section-title">{t("任务", "Tasks")}</h3>
          {issue.task_links.map((l, i) =>
            l.task_id ? (
              <button key={i} type="button" className="menu-item -mx-2 w-[calc(100%+1rem)]" onClick={() => navigate({ kind: "task", product: issue.product_id, taskId: l.task_id ?? "", returnTo: { kind: "issues", selectedKey: issue.key } })}>
                <span className="flex-1 text-left font-mono text-xs">{l.task_id}</span>
                <ChevronRight aria-hidden className="size-3.5 text-muted-foreground" />
              </button>
            ) : (
              <p key={i} className="py-1 text-sm">
                {l.proposed_title} <span className="text-xs text-muted-foreground">{t("建议新增", "proposed")}</span>
              </p>
            )
          )}
        </section>
      )}

      <section>
        <h3 className="section-title">Runs</h3>
        {issue.run_ids.length === 0 && <p className="text-sm text-muted-foreground">{t("还没有开始。", "Not started yet.")}</p>}
        {[...issue.run_ids].reverse().map((r) => (
          <button key={r} type="button" className="menu-item -mx-2 w-[calc(100%+1rem)]" onClick={() => navigate({ kind: "pipeline", runId: r })}>
            <StatusDot status={r === issue.active_run_id ? "active" : "done"} />
            <span className="min-w-0 flex-1 truncate text-left font-mono text-xs">{r}</span>
            <ChevronRight aria-hidden className="size-3.5 text-muted-foreground" />
          </button>
        ))}
      </section>
    </div>
  );
}

function Line({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted-foreground">{name}</dt>
      <dd className="min-w-0">{children}</dd>
    </>
  );
}
