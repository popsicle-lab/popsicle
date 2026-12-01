import { useCallback, useEffect, useState } from "react";
import { Activity, CheckCircle2, CircleDot, GitBranch, ListTodo, ShieldCheck, Users } from "lucide-react";
import { call } from "../lib/api";
import { useRefresh } from "../hooks/useApi";
import { useLocale } from "../i18n/LocaleContext";

interface ActiveRun {
  issue_key: string;
  title: string;
  product: string;
  run_id: string;
  pipeline: string;
  stage: string;
  stage_index: number;
  total_stages: number;
  worktree_path?: string;
  claimed_by?: string;
  lease_expires_at?: string;
  last_note?: string;
}

interface ContextReport {
  generated_at: string;
  active: ActiveRun[];
  recently_closed: { key: string; title: string; product: string; conclusion: string }[];
  open_items: { issue_key: string; doc_id: string; item: string }[];
  acceptance?: { issue_key: string; run_id: string; status: string; detail: string; evidence?: string } | null;
}

interface Props {
  onOpenIssue: (key: string) => void;
  onOpenRun: (runId: string) => void;
}

function Stat({ icon: Icon, label, value, tone }: { icon: typeof Activity; label: string; value: number | string; tone: string }) {
  return (
    <div className="card flex items-center gap-3 px-4 py-3">
      <span className="grid h-9 w-9 place-items-center rounded-[var(--radius-sm)]" style={{ background: `color-mix(in srgb, ${tone} 14%, transparent)`, color: tone }}>
        <Icon className="h-4.5 w-4.5" />
      </span>
      <div>
        <div className="text-[20px] font-semibold leading-none tabular-nums">{value}</div>
        <div className="mt-1 text-[12px] text-[var(--text-secondary)]">{label}</div>
      </div>
    </div>
  );
}

function StageBar({ index, total }: { index: number; total: number }) {
  return (
    <div className="flex gap-1" aria-label={`${index + 1}/${total}`}>
      {Array.from({ length: total }, (_, i) => (
        <span
          key={i}
          className="h-1.5 flex-1 rounded-full"
          style={{ background: i < index ? "var(--accent-green)" : i === index ? "var(--accent)" : "var(--border-strong)" }}
        />
      ))}
    </div>
  );
}

/** Home: the project's progress, generated from the state db (ADR-037). */
export function OverviewView({ onOpenIssue, onOpenRun }: Props) {
  const { m } = useLocale();
  const o = m.overview;
  const [report, setReport] = useState<ContextReport | null>(null);
  const [sessions, setSessions] = useState<number>(0);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [ctx, s] = await Promise.all([
        call<{ report: ContextReport }>("GET", "/v1/context"),
        call<{ sessions: unknown[] }>("GET", "/v1/views/sessions"),
      ]);
      setReport(ctx.report);
      setSessions(s.sessions.length);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  useRefresh(load);

  if (error) return <div className="page text-[13px] text-[var(--accent-red)]">{error}</div>;
  if (!report) return <div className="page text-[13px] text-[var(--text-muted)]">…</div>;

  return (
    <div className="page space-y-6">
      <header>
        <h1 className="page-title">{o.title}</h1>
        <p className="page-subtitle">{o.subtitle}</p>
      </header>

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat icon={CircleDot} label={o.activeRuns} value={report.active.length} tone="var(--accent)" />
        <Stat icon={Users} label={o.sessions} value={sessions} tone="var(--type-technical)" />
        <Stat icon={ListTodo} label={o.openItems} value={report.open_items.length} tone="var(--accent-yellow)" />
        <Stat icon={CheckCircle2} label={o.recentlyClosed} value={report.recently_closed.length} tone="var(--accent-green)" />
      </div>

      <section>
        <h2 className="section-title">{o.inProgress}</h2>
        {report.active.length === 0 ? (
          <div className="empty">{o.noActive}</div>
        ) : (
          <div className="grid gap-3 xl:grid-cols-2">
            {report.active.map((r) => (
              <button key={r.run_id} type="button" onClick={() => onOpenRun(r.run_id)} className="card card-interactive p-4 text-left">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 text-[12px] text-[var(--text-secondary)]">
                      <span className="font-mono text-[var(--accent)]">{r.issue_key}</span>
                      <span>·</span>
                      <span>{r.product}</span>
                    </div>
                    <div className="mt-1 truncate text-[14px] font-medium">{r.title}</div>
                  </div>
                  <span className="pill">{r.pipeline}</span>
                </div>
                <div className="mt-3 flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
                  <span>
                    {o.stage} <span className="font-medium text-[var(--text-primary)]">{r.stage}</span>
                  </span>
                  <span className="tabular-nums">{r.stage_index + 1}/{r.total_stages}</span>
                </div>
                <div className="mt-1.5">
                  <StageBar index={r.stage_index} total={r.total_stages} />
                </div>
                {(r.claimed_by || r.worktree_path) && (
                  <div className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-[12px] text-[var(--text-secondary)]">
                    {r.claimed_by && (
                      <span className="inline-flex items-center gap-1">
                        <Users className="h-3.5 w-3.5" /> {r.claimed_by}
                      </span>
                    )}
                    {r.worktree_path && (
                      <span className="inline-flex min-w-0 items-center gap-1">
                        <GitBranch className="h-3.5 w-3.5 shrink-0" />
                        <span className="truncate font-mono">{r.worktree_path}</span>
                      </span>
                    )}
                  </div>
                )}
                {r.last_note && <div className="note mt-3">{r.last_note}</div>}
              </button>
            ))}
          </div>
        )}
      </section>

      <div className="grid gap-6 xl:grid-cols-[3fr_2fr]">
        <section>
          <h2 className="section-title">{o.recentlyClosed}</h2>
          <div className="card divide-y divide-[var(--border)]">
            {report.recently_closed.length === 0 && <div className="empty">—</div>}
            {report.recently_closed.map((c) => (
              <button key={c.key} type="button" onClick={() => onOpenIssue(c.key)} className="row-interactive block w-full px-4 py-3 text-left">
                <div className="flex items-center gap-2">
                  <CheckCircle2 className="h-4 w-4 shrink-0 text-[var(--accent-green)]" />
                  <span className="font-mono text-[12px] text-[var(--text-secondary)]">{c.key}</span>
                  <span className="truncate text-[13px] font-medium">{c.title}</span>
                </div>
                {c.conclusion && <p className="mt-1 line-clamp-2 pl-6 text-[12px] text-[var(--text-secondary)]">{c.conclusion}</p>}
              </button>
            ))}
          </div>
        </section>
        <section className="space-y-6">
          <div>
            <h2 className="section-title">{o.openItems}</h2>
            <div className="card divide-y divide-[var(--border)]">
              {report.open_items.length === 0 && <div className="empty">{o.noOpenItems}</div>}
              {report.open_items.slice(0, 12).map((it, i) => (
                <div key={`${it.doc_id}-${i}`} className="px-4 py-2.5 text-[12px]">
                  <div className="text-[var(--text-primary)]">{it.item}</div>
                  <div className="mt-0.5 font-mono text-[11px] text-[var(--text-muted)]">
                    {it.issue_key} · {it.doc_id}
                  </div>
                </div>
              ))}
            </div>
          </div>
          <div>
            <h2 className="section-title">{o.acceptance}</h2>
            <div className="card flex items-start gap-3 px-4 py-3 text-[12px]">
              <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
              {report.acceptance ? (
                <div>
                  <div>
                    <span className="font-mono">{report.acceptance.issue_key}</span> · {report.acceptance.status}
                  </div>
                  <div className="mt-0.5 text-[var(--text-secondary)]">{report.acceptance.detail}</div>
                </div>
              ) : (
                <span className="text-[var(--text-secondary)]">{o.noAcceptance}</span>
              )}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
