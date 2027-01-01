import { useCallback, useEffect, useState } from "react";
import { ArrowLeft, CheckCircle2, Circle, CircleDot, FileText, GitBranch, Lock, ShieldCheck, X, XCircle } from "lucide-react";
import { Loading } from "../components/Loading";
import { problem } from "../lib/api";
import type { Page } from "../app/router";
import {
  getInbox,
  getPipelineStatus,
  readDoc,
  useRefresh,
  type DocFull,
  type InboxItem,
  type PipelineStatusFull,
  type StageStatusInfo,
  unprovenOf,
} from "../hooks/useApi";
import { formatTime } from "../lib/time";
import { MarkdownWithMermaid } from "../components/MarkdownWithMermaid";
import { TelemetryRunPanel } from "../components/TelemetryRunPanel";
import { StatusBadge } from "../components/StatusBadge";
import { useT } from "../i18n/t";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

interface Props {
  runId: string;
  docId?: string;
  navigate: (p: Page) => void;
  onApprove: (item: InboxItem) => void;
}

const checkRow = (status: string) =>
  `flex max-w-full items-center gap-2.5 rounded-md border border-l-3 px-2.5 py-1 text-xs text-muted-foreground ${status === "passed" ? "border-l-success" : status === "skipped" ? "" : "border-l-destructive"}`;

function StageIcon({ state }: { state: string }) {
  if (state === "completed") return <CheckCircle2 className="h-[18px] w-[18px] text-success" />;
  if (state === "ready" || state === "in_progress") return <CircleDot className="h-[18px] w-[18px] text-primary" />;
  if (state === "error") return <XCircle className="h-[18px] w-[18px] text-destructive" />;
  return <Circle className="h-[18px] w-[18px] text-muted-foreground" />;
}

/** One run as a stage timeline with gates, claims and documents (ADR-041). */
export function RunDetail({ runId, docId, navigate, onApprove }: Props) {
  const t = useT();
  const [run, setRun] = useState<PipelineStatusFull | null>(null);
  const [inbox, setInbox] = useState<InboxItem[]>([]);
  const [doc, setDoc] = useState<DocFull | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [r, items] = await Promise.all([getPipelineStatus(runId), getInbox()]);
      setRun(r);
      setInbox(items.filter((i) => i.run_id === runId));
      setError(null);
    } catch (e) {
      setError(problem(e));
    }
  }, [runId]);
  useEffect(() => {
    void load();
  }, [load]);
  useRefresh(load);
  useEffect(() => {
    if (!docId) {
      setDoc(null);
      return;
    }
    readDoc(docId).then(setDoc).catch(() => setDoc(null));
  }, [docId]);

  if (error) return <div className="page error-box">{error}</div>;
  if (!run) return <div className="page"><Loading rows={8} /></div>;
  const done = run.stages.filter((s) => s.state === "completed").length;

  const stageRow = (s: StageStatusInfo) => {
    const approval = inbox.find((i) => i.kind === "approval" && i.stage === s.name);
    const failing = inbox.find((i) => i.kind === "gate_failed" && i.stage === s.name);
    const current = s.name === run.current_stage && run.run_status !== "completed";
    return (
      <li key={s.name} className="timeline-item">
        <span className="relative z-1 mt-px h-fit bg-background">
          <StageIcon state={s.state} />
        </span>
        <div className="min-w-0 flex-1 pb-6">
          <div className="flex flex-wrap items-center gap-2">
            <span className={`text-base font-medium ${current ? "text-primary" : ""}`}>{s.name}</span>
            {s.requires_approval && (
              <Badge variant="outline">
                <ShieldCheck className="h-3 w-3" /> {t("需审批", "approval")}
              </Badge>
            )}
            {s.promotes && <Badge variant="outline">{t("晋升", "promotes")}</Badge>}
            {s.claimed_by && (
              <Badge variant="outline" title={s.claimed_by}>
                <Lock className="h-3 w-3" /> {s.claimed_by_label || s.claimed_by.slice(-8)} · {formatTime(s.lease_expires_at)}
              </Badge>
            )}
            {approval && (
              <Button type="button" size="sm" className="ml-auto h-7 px-3 text-xs" onClick={() => onApprove(approval)}>
                {t("审批", "Approve")}
              </Button>
            )}
          </div>
          {s.description && <p className="mt-0.5 text-sm text-muted-foreground">{s.description}</p>}
          {(s.gates?.length ?? 0) + (s.checks?.length ?? 0) > 0 && (
            <div className="mt-2 space-y-1">
              {(s.checks ?? []).slice(-4).map((c, i) => (
                <div key={i} className={checkRow(c.status)}>
                  <span className="font-medium">{c.check}</span>
                  <span className="truncate font-mono">{c.command ?? c.detail ?? c.status}</span>
                  <span className="ml-auto shrink-0 tabular-nums">
                    {c.status}
                    {c.status === "passed" && unprovenOf(c) > 0 && <span className="text-warning">{t(` · 按策略放行，${unprovenOf(c)} 条没证明`, ` · by policy, ${unprovenOf(c)} not proven`)}</span>}
                    {c.reused_from?.length ? ` · ${t("沿用", "reused")}` : ""}
                    {c.external && (
                      <a className="underline" href={c.external.url} target="_blank" rel="noreferrer">
                        {` · GitHub #${c.external.run_id}`}
                      </a>
                    )}
                    {c.exit_code !== undefined && c.exit_code !== null ? ` · exit ${c.exit_code}` : ""}
                    {c.commit ? ` · ${c.commit.slice(0, 7)}` : ""}
                  </span>
                </div>
              ))}
              {(s.checks?.length ?? 0) === 0 &&
                s.gates?.map((g) => (
                  <div key={g} className={checkRow("skipped")}>
                    <span className="font-medium">{g}</span>
                    <span>{t("完成阶段时运行", "runs on stage complete")}</span>
                  </div>
                ))}
              {failing && <div className="text-xs text-destructive">{failing.detail}</div>}
            </div>
          )}
          {s.documents.length > 0 && (
            <div className="mt-2 flex flex-wrap gap-1.5">
              {s.documents.map((d) => (
                <button
                  key={d.id}
                  type="button"
                  onClick={() => navigate({ kind: "pipeline", runId, docId: d.id })}
                  className={`inline-flex max-w-full items-center gap-1.5 rounded-md border px-2 py-1 text-xs hover:border-primary ${docId === d.id ? "border-primary bg-primary/10" : ""}`}
                >
                  <FileText className="h-3.5 w-3.5" />
                  <span className="truncate">{d.title}</span>
                  <span className="font-mono text-xs text-muted-foreground">{d.id}</span>
                </button>
              ))}
            </div>
          )}
        </div>
      </li>
    );
  };

  return (
    <div className={doc ? "grid h-full grid-cols-[minmax(0,1fr)_minmax(24rem,44%)] max-[820px]:grid-cols-1 *:overflow-y-auto" : ""}>
      <div className="page min-w-0">
        <button type="button" className="mb-4 inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground" onClick={() => navigate({ kind: "runs" })}>
          <ArrowLeft className="h-3.5 w-3.5" /> Runs
        </button>
        <header className="mb-6">
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <button type="button" className="font-mono text-primary hover:underline" onClick={() => navigate({ kind: "issues", selectedKey: run.issue_key })}>
              {run.issue_key}
            </button>
            <Badge variant="outline">{run.pipeline_name}</Badge>
            <StatusBadge status={run.run_status} />
            <span className="tabular-nums">
              {done}/{run.stages.length}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-xs text-muted-foreground">
            <span>{run.id}</span>
            {run.branch && (
              <span className="inline-flex items-center gap-1">
                <GitBranch className="h-3 w-3" /> {run.branch}
              </span>
            )}
            {run.worktree_path && <span>{run.worktree_path}</span>}
            {run.base_sha && <span>base {run.base_sha.slice(0, 7)}</span>}
          </div>
        </header>
        <ol className="relative">{run.stages.map(stageRow)}</ol>
        <section className="mt-4">
          <h2 className="section-title">{t("观测", "Telemetry")}</h2>
          <TelemetryRunPanel runId={runId} />
        </section>
      </div>
      {doc && (
        <aside className="border-l bg-card">
          <div className="sticky top-0 z-10 flex items-center gap-2 border-b bg-card px-5 py-3">
            <FileText className="h-4 w-4 text-muted-foreground" />
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-medium">{doc.title}</div>
              <div className="font-mono text-xs text-muted-foreground">
                {doc.id} · {doc.doc_type} · {doc.check_passed ? "doc check ✓" : "doc check ✗"}
              </div>
            </div>
            <Button type="button" variant="ghost" size="icon-sm" onClick={() => navigate({ kind: "pipeline", runId })} aria-label={t("关闭", "Close")}>
              <X />
            </Button>
          </div>
          <MarkdownWithMermaid content={doc.body.replace(/^---[\s\S]*?\n---\n/, "")} className="prose px-6 py-5" />
        </aside>
      )}
    </div>
  );
}
