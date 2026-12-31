import { useMemo, useState } from "react";
import type { Page } from "../app/router";
import type { IssueInfo } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { Loading } from "../components/Loading";
import { useT } from "../i18n/t";

interface Props {
  navigate: (p: Page) => void;
}

/** Every run, active first; each row opens the stage timeline. */
export function Runs({ navigate }: Props) {
  const t = useT();
  const { data, error } = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  const issues = data?.issues ?? null;
  const [scope, setScope] = useState<"active" | "all">("active");

  const rows = useMemo(() => {
    const list = (issues ?? []).flatMap((i) =>
      i.run_ids.map((runId) => ({ issue: i, runId, active: i.active_run_id === runId }))
    );
    list.sort((a, b) => Number(b.active) - Number(a.active) || b.runId.localeCompare(a.runId));
    return scope === "active" ? list.filter((r) => r.active) : list;
  }, [issues, scope]);

  return (
    <div className="page space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="page-title">Runs</h1>
        <div className="segmented">
          <button type="button" className={scope === "active" ? "on" : ""} onClick={() => setScope("active")}>
            {t("进行中", "Active")}
          </button>
          <button type="button" className={scope === "all" ? "on" : ""} onClick={() => setScope("all")}>
            {t("全部", "All")}
          </button>
        </div>
      </div>
      {error && <div className="error-box">{error}</div>}
      <div className="card divide-y divide-[var(--border)]">
        {issues === null && !error && <Loading rows={6} />}
        {issues && rows.length === 0 && <div className="empty">{scope === "active" ? t("没有进行中的 run", "No active runs") : "—"}</div>}
        {rows.map(({ issue, runId, active }) => (
          <button key={runId} type="button" className="row-interactive flex w-full items-center gap-3 px-4 py-2.5 text-left" onClick={() => navigate({ kind: "pipeline", runId })}>
            <span className={`status-dot ${active ? "status-dot-active" : "status-dot-done"}`} />
            <span className="w-20 shrink-0 font-mono text-[12px] text-[var(--text-secondary)]">{issue.key}</span>
            <span className="min-w-0 flex-1 truncate text-[13.5px]">{issue.title}</span>
            <span className="hidden shrink-0 text-[12px] text-[var(--text-muted)] md:inline">{issue.pipeline}</span>
            <span className="hidden w-28 shrink-0 truncate text-right font-mono text-[11px] text-[var(--text-muted)] lg:inline">{runId.slice(-10)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}
