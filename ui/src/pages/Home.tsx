import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, Clock, GitPullRequestArrow, ShieldCheck, Sparkles, Users, HelpCircle } from "lucide-react";
import type { Page } from "../app/router";
import { call } from "../lib/api";
import { formatTime } from "../lib/time";
import { getActivity, getInbox, useRefresh, type ActivityRow, type InboxItem } from "../hooks/useApi";
import { StageBar } from "../components/StageBar";
import { useT } from "../i18n/t";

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

interface SessionView {
  id: string;
  label: string;
  owner: string;
  host: string;
  last_seen_at: string;
  claims: { run_id: string; stage: string; expires_at: string }[];
}

interface Props {
  navigate: (p: Page) => void;
  onApprove: (item: InboxItem) => void;
}

const KIND: Record<InboxItem["kind"], { icon: typeof ShieldCheck; tone: string }> = {
  approval: { icon: ShieldCheck, tone: "var(--accent)" },
  gate_failed: { icon: AlertTriangle, tone: "var(--accent-red)" },
  rebase_required: { icon: GitPullRequestArrow, tone: "var(--accent-yellow)" },
  claim_expired: { icon: Clock, tone: "var(--text-secondary)" },
  decision: { icon: HelpCircle, tone: "var(--accent)" },
};

/** Home: what needs me, and what every session is doing (PDR-009, T-CU-0023). */
export function Home({ navigate, onApprove }: Props) {
  const t = useT();
  const [inbox, setInbox] = useState<InboxItem[] | null>(null);
  const [active, setActive] = useState<ActiveRun[]>([]);
  const [sessions, setSessions] = useState<SessionView[]>([]);
  const [activity, setActivity] = useState<ActivityRow[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [items, views, act] = await Promise.all([
        getInbox(),
        call<{ sessions: SessionView[]; active_runs: ActiveRun[] }>("GET", "/v1/views/sessions"),
        getActivity(40),
      ]);
      setInbox(items);
      setSessions(views.sessions);
      setActive(views.active_runs);
      setActivity(act);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  useRefresh(load);

  const sessionLabel = (id: string) => sessions.find((x) => x.id === id)?.label || (id.length > 12 ? `…${id.slice(-6)}` : id);
  const label = (k: InboxItem["kind"]) =>
    ({
      approval: t("待审批", "Needs approval"),
      gate_failed: t("门禁失败", "Gate failed"),
      rebase_required: t("需要 rebase", "Rebase required"),
      claim_expired: t("认领过期", "Claim expired"),
      decision: t("等你决定", "Needs a decision"),
    })[k];

  const pageOf = (item: InboxItem): Page => (item.kind === "decision" ? { kind: "decisions" } : { kind: "pipeline", runId: item.run_id });

  if (error) return <div className="page error-box">{error}</div>;

  return (
    <div className="page grid gap-8 xl:grid-cols-[minmax(0,1fr)_20rem]">
      <div className="min-w-0 space-y-8">
        <section>
          <div className="mb-3 flex items-baseline justify-between">
            <h1 className="page-title">{t("待我处理", "Needs you")}</h1>
            {inbox && <span className="text-[12px] text-[var(--text-muted)]">{inbox.length}</span>}
          </div>
          {inbox === null ? (
            <div className="card empty">…</div>
          ) : inbox.length === 0 ? (
            <div className="card flex items-center gap-3 px-5 py-6">
              <CheckCircle2 className="h-5 w-5 text-[var(--accent-green)]" />
              <div>
                <div className="text-[14px] font-medium">{t("没有等你处理的事", "Nothing waiting on you")}</div>
                <div className="text-[12px] text-[var(--text-secondary)]">
                  {t("审批、门禁失败、需要 rebase、认领过期会出现在这里。", "Approvals, failed gates, rebases and expired claims show up here.")}
                </div>
              </div>
            </div>
          ) : (
            <div className="card divide-y divide-[var(--border)]">
              {inbox.map((item) => {
                const { icon: Icon, tone } = KIND[item.kind];
                return (
                  <div key={`${item.kind}-${item.run_id}-${item.stage}-${item.detail}`} className="flex items-center gap-3 px-4 py-3">
                    <Icon className="h-4 w-4 shrink-0" style={{ color: tone }} />
                    <button type="button" className="min-w-0 flex-1 text-left" onClick={() => navigate(pageOf(item))}>
                      <div className="flex items-center gap-2 text-[12px]">
                        <span className="font-medium" style={{ color: tone }}>{label(item.kind)}</span>
                        <span className="text-[var(--text-muted)]">·</span>
                        <span className="font-mono text-[var(--text-secondary)]">{item.issue_key}</span>
                        <span className="text-[var(--text-muted)]">·</span>
                        <span className="text-[var(--text-secondary)]">{item.stage}</span>
                      </div>
                      <div className="truncate text-[13.5px] font-medium">{item.title}</div>
                      {item.kind !== "approval" && item.detail && (
                        <div className="truncate font-mono text-[11.5px] text-[var(--text-muted)]">{item.detail}</div>
                      )}
                    </button>
                    {item.kind === "approval" ? (
                      <button type="button" className="btn btn-primary shrink-0" onClick={() => onApprove(item)}>
                        {t("审批", "Approve")}
                      </button>
                    ) : (
                      <button type="button" className="btn btn-secondary shrink-0" onClick={() => navigate(pageOf(item))}>
                        {t("查看", "Open")}
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section>
          <h2 className="section-title">{t("进行中", "In progress")}</h2>
          {active.length === 0 ? (
            <div className="card empty">{t("没有进行中的 run", "No runs in progress")}</div>
          ) : (
            <div className="grid gap-3 lg:grid-cols-2">
              {active.map((r) => (
                <button key={r.run_id} type="button" onClick={() => navigate({ kind: "pipeline", runId: r.run_id })} className="card card-interactive p-4 text-left">
                  <div className="flex items-center gap-2 text-[12px] text-[var(--text-secondary)]">
                    <span className="font-mono text-[var(--accent)]">{r.issue_key}</span>
                    <span>{r.product}</span>
                    <span className="ml-auto pill">{r.pipeline}</span>
                  </div>
                  <div className="mt-1 truncate text-[14px] font-medium">{r.title}</div>
                  <div className="mt-3 flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
                    <span>
                      {r.stage}
                      {r.claimed_by && (
                        <span className="ml-2 inline-flex items-center gap-1 text-[var(--text-muted)]">
                          <Users className="h-3 w-3" /> {r.claimed_by}
                        </span>
                      )}
                    </span>
                    <span className="tabular-nums">{r.stage_index + 1}/{r.total_stages}</span>
                  </div>
                  <StageBar index={r.stage_index} total={r.total_stages} className="mt-1.5" />
                  {r.last_note && <div className="note mt-3 line-clamp-2">{r.last_note}</div>}
                </button>
              ))}
            </div>
          )}
        </section>
      </div>

      <aside className="space-y-8">
        <section>
          <h2 className="section-title">{t("会话", "Sessions")}</h2>
          <div className="card divide-y divide-[var(--border)]">
            {sessions.length === 0 && <div className="empty">{t("没有打开的会话", "No open sessions")}</div>}
            {sessions.map((s) => (
              <div key={s.id} className="px-3.5 py-2.5">
                <div className="flex items-center gap-2">
                  <span className="live-dot" />
                  <span className="truncate text-[13px] font-medium">{s.label || s.id.slice(-8)}</span>
                  <span className="ml-auto text-[11px] text-[var(--text-muted)]">{formatTime(s.last_seen_at)}</span>
                </div>
                {s.claims.map((c) => (
                  <div key={`${c.run_id}-${c.stage}`} className="mt-1 truncate pl-4 text-[11.5px] text-[var(--text-secondary)]">
                    {c.stage} · {t("至", "until")} {formatTime(c.expires_at)}
                  </div>
                ))}
              </div>
            ))}
          </div>
        </section>
        <section>
          <h2 className="section-title flex items-center gap-1.5">
            <Sparkles className="h-3.5 w-3.5" /> {t("动态", "Activity")}
          </h2>
          <ol className="activity">
            {activity.length === 0 && <li className="empty">—</li>}
            {activity.map((a) => (
              <li key={a.id}>
                <button
                  type="button"
                  disabled={!a.run_id}
                  onClick={() => a.run_id && navigate({ kind: "pipeline", runId: a.run_id })}
                  className="w-full text-left"
                >
                  <div className="text-[12.5px]">
                    <span className="font-medium">{a.action.replace(/_/g, " ")}</span>
                    {a.stage && <span className="text-[var(--text-secondary)]"> · {a.stage}</span>}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {a.issue_key && <span className="font-mono">{a.issue_key} · </span>}
                    {a.actor && <span title={a.actor}>{sessionLabel(a.actor)} · </span>}
                    {formatTime(a.at)}
                  </div>
                </button>
              </li>
            ))}
          </ol>
        </section>
      </aside>
    </div>
  );
}
