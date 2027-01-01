import { useMemo, useState } from "react";
import type { Navigate } from "../app/router";
import { DataTable } from "../components/DataTable";
import { Loading } from "../components/Loading";
import { Segmented } from "../components/Segmented";
import { StageBar } from "../components/StageBar";
import type { IssueInfo } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { columnOf, columnWords, useWork, who } from "../lib/work";

/** Every run and how far it is; a row opens its stages. */
export function Runs({ navigate }: { navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  const work = useWork();
  const [scope, setScope] = useState<"active" | "all" | null>(null);
  const all = useMemo(() => {
    const active = new Map(work.data?.active_runs.map((r) => [r.run_id, r]));
    return (data?.issues ?? []).flatMap((issue) => issue.run_ids.map((id) => ({ issue, id, active: issue.active_run_id === id, run: active.get(id) }))).sort((a, b) => Number(b.active) - Number(a.active) || b.id.localeCompare(a.id));
  }, [data, work.data]);
  const going = all.filter((r) => r.active).length;
  // Nothing is under way: the earlier ones, not an empty page.
  const shown = scope ?? (data && going === 0 ? "all" : "active");
  return (
    <div className="page space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="page-title">Runs</h1>
        <Segmented
          label={t("范围", "Scope")}
          value={shown}
          onChange={setScope}
          options={[
            { value: "active", label: t(`进行中 ${going}`, `Under way ${going}`) },
            { value: "all", label: t(`全部 ${all.length}`, `All ${all.length}`) },
          ]}
        />
      </div>
      {error && <div className="error-box">{error}</div>}
      <div className="card">
        {!data && !error && <Loading rows={8} />}
        {data && (
          <DataTable
            label="Runs"
            rows={shown === "active" ? all.filter((r) => r.active) : all}
            rowKey={(r) => r.id}
            onOpen={(r) => navigate({ kind: "pipeline", runId: r.id })}
            empty={t("没有进行中的 run。", "No run is under way.")}
            columns={[
              {
                id: "issue",
                header: "Issue",
                className: "max-w-md min-w-60 whitespace-normal",
                sort: (r) => Number(r.issue.key.split("-").pop()),
                cell: (r) => (
                  <>
                    <span className="block truncate">{r.issue.title}</span>
                    <span className="font-mono text-xs text-muted-foreground">{r.issue.key}</span>
                  </>
                ),
              },
              {
                id: "progress",
                header: t("走到哪", "Progress"),
                sort: (r) => (r.run ? r.run.stage_index / r.run.total_stages : 1),
                cell: (r) =>
                  r.run ? (
                    <span className="flex items-center gap-3">
                      <StageBar index={r.run.stage_index} total={r.run.total_stages} className="w-28" />
                      <span>
                        {r.run.stage} <span className="text-xs text-muted-foreground tabular-nums">{`${r.run.stage_index + 1}/${r.run.total_stages}`}</span>
                      </span>
                    </span>
                  ) : (
                    <span className="text-muted-foreground">{t("走完了", "finished")}</span>
                  ),
              },
              { id: "state", header: t("状态", "Status"), cell: (r) => <span className={r.active && columnOf(r.issue) === "needs_person" ? "text-warning" : "text-muted-foreground"}>{r.active ? columnWords(t, columnOf(r.issue)) : t("已完成", "Done")}</span> },
              { id: "who", header: t("谁在做", "Who"), sort: (r) => r.run?.claimed_by ?? "", cell: (r) => <span className="text-muted-foreground">{r.run?.claimed_by ? who(r.run.claimed_by) : "—"}</span> },
              { id: "pipeline", header: t("流水线", "Pipeline"), sort: (r) => r.issue.pipeline ?? "", cell: (r) => <span className="text-muted-foreground">{r.issue.pipeline}</span> },
            ]}
          />
        )}
      </div>
    </div>
  );
}
