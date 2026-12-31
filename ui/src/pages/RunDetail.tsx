import { useCallback, useEffect, useState } from "react";
import { ArrowLeft, CheckCircle2, Circle, CircleDot, FileText, GitBranch, Lock, ShieldCheck, XCircle } from "lucide-react";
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
} from "../hooks/useApi";
import { formatTime } from "../lib/time";
import { MarkdownWithMermaid } from "../components/MarkdownWithMermaid";
import { TelemetryRunPanel } from "../components/TelemetryRunPanel";
import { useT } from "../i18n/t";

interface Props {
  runId: string;
  docId?: string;
  navigate: (p: Page) => void;
  onApprove: (item: InboxItem) => void;
}

function StageIcon({ state }: { state: string }) {
  if (state === "completed") return <CheckCircle2 className="h-[18px] w-[18px] text-[var(--accent-green)]" />;
  if (state === "ready" || state === "in_progress") return <CircleDot className="h-[18px] w-[18px] text-[var(--accent)]" />;
  if (state === "error") return <XCircle className="h-[18px] w-[18px] text-[var(--accent-red)]" />;
  return <Circle className="h-[18px] w-[18px] text-[var(--text-muted)]" />;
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
      <li key={s.name} className={`timeline-item ${current ? "timeline-current" : ""}`}>
        <span className="timeline-icon">
          <StageIcon state={s.state} />
        </span>
        <div className="min-w-0 flex-1 pb-6">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[14px] font-medium">{s.name}</span>
            {s.requires_approval && (
              <span className="pill">
                <ShieldCheck className="h-3 w-3" /> {t("需审批", "approval")}
              </span>
            )}
            {s.promotes && <span className="pill">{t("晋升", "promotes")}</span>}
            {s.claimed_by && (
              <span className="pill" title={s.claimed_by}>
                <Lock className="h-3 w-3" /> {s.claimed_by_label || s.claimed_by.slice(-8)} · {formatTime(s.lease_expires_at)}
              </span>
            )}
            {approval && (
              <button type="button" className="btn btn-primary ml-auto h-7 px-3 text-[12px]" onClick={() => onApprove(approval)}>
                {t("审批", "Approve")}
              </button>
            )}
          </div>
          {s.description && <p className="mt-0.5 text-[12.5px] text-[var(--text-secondary)]">{s.description}</p>}
          {(s.gates?.length ?? 0) + (s.checks?.length ?? 0) > 0 && (
            <div className="mt-2 space-y-1">
              {(s.checks ?? []).slice(-4).map((c, i) => (
                <div key={i} className={`check-row ${c.status === "passed" ? "check-pass" : c.status === "skipped" ? "check-skip" : "check-fail"}`}>
                  <span className="font-medium">{c.check}</span>
                  <span className="truncate font-mono">{c.command ?? c.detail ?? c.status}</span>
                  <span className="ml-auto shrink-0 tabular-nums">
                    {c.status}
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
                  <div key={g} className="check-row check-skip">
                    <span className="font-medium">{g}</span>
                    <span>{t("完成阶段时运行", "runs on stage complete")}</span>
                  </div>
                ))}
              {failing && <div className="text-[11.5px] text-[var(--accent-red)]">{failing.detail}</div>}
            </div>
          )}
          {s.documents.length > 0 && (
            <div className="mt-2 flex flex-wrap gap-1.5">
              {s.documents.map((d) => (
                <button
                  key={d.id}
                  type="button"
                  onClick={() => navigate({ kind: "pipeline", runId, docId: d.id })}
                  className={`doc-chip ${docId === d.id ? "doc-chip-on" : ""}`}
                >
                  <FileText className="h-3.5 w-3.5" />
                  <span className="truncate">{d.title}</span>
                  <span className="font-mono text-[10.5px] text-[var(--text-muted)]">{d.id}</span>
                </button>
              ))}
            </div>
          )}
        </div>
      </li>
    );
  };

  return (
    <div className={`run-layout ${doc ? "run-layout-split" : ""}`}>
      <div className="page min-w-0">
        <button type="button" className="mb-4 inline-flex items-center gap-1 text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)]" onClick={() => navigate({ kind: "runs" })}>
          <ArrowLeft className="h-3.5 w-3.5" /> Runs
        </button>
        <header className="mb-6">
          <div className="flex flex-wrap items-center gap-2 text-[12px] text-[var(--text-secondary)]">
            <button type="button" className="font-mono text-[var(--accent)] hover:underline" onClick={() => navigate({ kind: "issues", selectedKey: run.issue_key })}>
              {run.issue_key}
            </button>
            <span className="pill">{run.pipeline_name}</span>
            <span className={`pill ${run.run_status === "completed" ? "pill-green" : "pill-accent"}`}>{run.run_status}</span>
            <span className="tabular-nums">
              {done}/{run.stages.length}
            </span>
          </div>
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-[11.5px] text-[var(--text-muted)]">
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
        <ol className="timeline">{run.stages.map(stageRow)}</ol>
        <section className="mt-4">
          <h2 className="section-title">{t("观测", "Telemetry")}</h2>
          <TelemetryRunPanel runId={runId} />
        </section>
      </div>
      {doc && (
        <aside className="doc-pane">
          <div className="sticky top-0 z-10 flex items-center gap-2 border-b border-[var(--border)] bg-[var(--bg-secondary)] px-5 py-3">
            <FileText className="h-4 w-4 text-[var(--text-secondary)]" />
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px] font-medium">{doc.title}</div>
              <div className="font-mono text-[11px] text-[var(--text-muted)]">
                {doc.id} · {doc.doc_type} · {doc.check_passed ? "doc check ✓" : "doc check ✗"}
              </div>
            </div>
            <button type="button" className="icon-btn" onClick={() => navigate({ kind: "pipeline", runId })} aria-label="Close">
              ×
            </button>
          </div>
          <MarkdownWithMermaid content={doc.body.replace(/^---[\s\S]*?\n---\n/, "")} className="prose prose-invert max-w-none px-6 py-5 text-[13.5px]" />
        </aside>
      )}
    </div>
  );
}
