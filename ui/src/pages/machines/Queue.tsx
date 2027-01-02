import type { Navigate, Page } from "../../app/router";
import { DataTable, type Column } from "../../components/DataTable";
import { useT } from "../../i18n/t";
import { duration, jobWords, standingOf } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { anyJobWords, waited, withoutDetails, type AnyJob, type SshQueue } from "../../lib/ssh";
import { formatTime } from "../../lib/time";
import { JobSheet } from "./JobSheet";
import { SshJobSheet } from "./SshJobSheet";
import { SshSources } from "./SshSources";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";

interface Props {
  jobs: AnyJob[];
  ssh: SshQueue[];
  more: number;
  unsettled: Set<string>;
  page: Extract<Page, { kind: "machines" }>;
  navigate: Navigate;
  reload: () => void;
  onMore: () => void;
}

/** Where a job is, in the URL: `local` or the alias of a machine over SSH. */
const placeOf = (j: AnyJob) => j.over?.alias ?? "local";

/** Queued and running jobs first, then the latest that ended; each machine for itself. */
export function Queue({ jobs, ssh, more, unsettled, page, navigate, reload, onMore }: Props) {
  const t = useT();
  const go = (change: Partial<typeof page>, replace = true) => navigate({ ...page, ...change }, replace);
  const states = [...new Set(jobs.map(standingOf))];
  const projects = [...new Set(jobs.map((j) => j.project))].sort();
  const rows = jobs
    .filter((j) => !page.project || j.project === page.project)
    .filter((j) => !page.on || placeOf(j) === page.on)
    .filter((j) => !page.state || (page.state === "unsettled" ? unsettled.has(j.id) : standingOf(j) === page.state));
  const open = jobs.find((j) => j.id === page.job);
  const columns: Column<AnyJob>[] = [
    {
      id: "check",
      header: t("检查", "Check"),
      sort: (j) => j.check,
      cell: (j) => (
        <span className="flex items-center gap-2">
          <span className="font-mono text-xs font-medium">{j.check}</span>
          {j.over && <Badge variant="outline">SSH {j.over.alias}</Badge>}
        </span>
      ),
    },
    {
      id: "state",
      header: t("状态", "Status"),
      sort: standingOf,
      cell: (j) => {
        const [words, tone] = anyJobWords(t, j);
        const why = j.waiting_for.map((w) => w.reasons?.map((r) => reasonText(t, r, w.message)).join(t("；", "; ")) ?? w.message).join(t("；", "; "));
        return (
          <span className="flex items-center gap-2">
            <Badge variant={tone}>{words}</Badge>
            {why && (
              <span className={`max-w-72 truncate text-xs ${j.no_compatible_machine ? "text-destructive" : "text-muted-foreground"}`} title={why}>
                {j.no_compatible_machine && t("没有机器能接：", "no machine can take it: ")}
                {why}
              </span>
            )}
          </span>
        );
      },
    },
    {
      id: "issue",
      header: "Issue",
      sort: (j) => Number(j.issue_key.split("-").pop()) || 0,
      cell: (j) => (
        <span className="flex items-center gap-2">
          {j.over ? (
            <span className="font-mono text-xs">{j.issue_key}</span>
          ) : (
            <button type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: j.issue_key })}>
              {j.issue_key}
            </button>
          )}
          <span className="text-muted-foreground">{j.stage}</span>
        </span>
      ),
    },
    ...(projects.length > 1 ? [{ id: "project", header: t("项目", "Project"), sort: (j: AnyJob) => j.project, cell: (j: AnyJob) => j.project }] : []),
    { id: "commit", header: t("提交", "Commit"), cell: (j) => <span className="font-mono text-xs text-muted-foreground">{j.commit.slice(0, 7)}</span> },
    { id: "machine", header: t("机器", "Machine"), sort: (j) => j.over?.alias ?? j.attempts.at(-1)?.machine ?? "", cell: (j) => <span className="text-muted-foreground">{j.over?.alias ?? j.attempts.at(-1)?.machine ?? "—"}</span> },
    {
      id: "waited",
      header: t("排队", "Waited"),
      sort: (j) => j.waiting_secs ?? j.attempts.at(-1)?.queued_secs ?? 0,
      className: "text-right",
      cell: (j) => <span className="text-muted-foreground tabular-nums">{waited(j)}</span>,
    },
    {
      id: "ran",
      header: t("执行", "Ran"),
      sort: (j) => j.attempts.at(-1)?.run_secs ?? 0,
      className: "text-right",
      cell: (j) => <span className="tabular-nums">{j.attempts.length ? duration(j.attempts.at(-1)?.run_secs ?? 0) : "—"}</span>,
    },
    {
      id: "when",
      header: t("时间", "When"),
      sort: (j) => j.finished_at ?? j.submitted_at,
      className: "text-right",
      cell: (j) => <span className="text-muted-foreground tabular-nums">{formatTime(j.finished_at ?? j.submitted_at)}</span>,
    },
  ];
  const filtered = !!page.state || !!page.project || !!page.on;
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <NativeSelect value={page.state ?? ""} onChange={(e) => go({ state: e.target.value || undefined })} aria-label={t("按状态筛选", "Filter by status")}>
          <option value="">{t("全部状态", "Any status")}</option>
          <option value="unsettled">{t("要处理的", "Needs a look")}</option>
          {states.map((s) => (
            <option key={s} value={s}>
              {jobWords(t, s)[0]}
            </option>
          ))}
        </NativeSelect>
        {projects.length > 1 && (
          <NativeSelect value={page.project ?? ""} onChange={(e) => go({ project: e.target.value || undefined })} aria-label={t("按项目筛选", "Filter by project")}>
            <option value="">{t("全部项目", "Any project")}</option>
            {projects.map((p) => (
              <option key={p}>{p}</option>
            ))}
          </NativeSelect>
        )}
        {ssh.length > 0 && (
          <NativeSelect value={page.on ?? ""} onChange={(e) => go({ on: e.target.value || undefined })} aria-label={t("按机器筛选", "Filter by machine")}>
            <option value="">{t("全部机器", "Any machine")}</option>
            <option value="local">{t("本机", "This machine")}</option>
            {ssh.map((m) => (
              <option key={m.alias} value={m.alias}>
                SSH {m.alias}
              </option>
            ))}
          </NativeSelect>
        )}
        {filtered && (
          <Button variant="ghost" size="sm" onClick={() => go({ state: undefined, project: undefined, on: undefined })}>
            {t("清除筛选", "Clear")}
          </Button>
        )}
        <span className="ml-auto text-xs text-muted-foreground tabular-nums">{filtered ? t(`${rows.length} / ${jobs.length} 个`, `${rows.length} of ${jobs.length}`) : t(`${jobs.length} 个`, `${jobs.length} job(s)`)}</span>
      </div>
      <SshSources machines={ssh.filter((m) => !page.on || m.alias === page.on)} />
      <div className="card">
        <DataTable
          label={t("队列", "Queue")}
          rows={rows}
          columns={columns}
          rowKey={(j) => j.id}
          selected={page.job}
          onOpen={(j) => go({ job: j.id }, false)}
          empty={filtered ? t("没有符合的任务。", "No job matches.") : ssh.some((m) => withoutDetails(m).some((n) => n > 0)) ? t("没有能列出详情的任务；只知道数目的写在上面。", "No job to show in detail; those known by number only are above.") : t("没有后台检查。检查写上 background: true 后会在这里排队。", "No background checks. A check with background: true is queued here.")}
        />
        {ssh.map(
          (m) =>
            (m.more ?? 0) > 0 && (
              <p key={m.alias} className="border-t px-3 py-2 text-xs text-muted-foreground">
                {t(`${m.alias} 上还有 ${m.more} 个更早结束的没有列出`, `${m.more} more on ${m.alias} that finished earlier are not listed`)}
              </p>
            )
        )}
        {more > 0 && (
          <div className="flex items-center justify-between border-t px-3 py-2 text-xs text-muted-foreground">
            {t(`还有 ${more} 个更早结束的没有列出`, `${more} more that finished earlier are not listed`)}
            <Button variant="ghost" size="sm" onClick={onMore}>
              {t("再加载一些", "Load more")}
            </Button>
          </div>
        )}
      </div>
      {open?.over && <SshJobSheet key={open.id} job={open} over={open.over} onClose={() => go({ job: undefined })} />}
      {open && !open.over && <JobSheet key={open.id} job={open} navigate={navigate} reload={reload} onClose={() => go({ job: undefined })} />}
    </div>
  );
}
