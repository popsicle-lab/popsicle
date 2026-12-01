import { useCallback, useEffect, useState } from "react";
import { call } from "../lib/api";
import { formatTime } from "../lib/time";
import { useRefresh } from "../hooks/useApi";
import { useLocale } from "../i18n/LocaleContext";

interface Claim {
  run_id: string;
  stage: string;
  claimed_at: string;
  expires_at: string;
}

interface Session {
  id: string;
  label: string;
  owner: string;
  host: string;
  pid: number;
  started_at: string;
  last_seen_at: string;
  claims: Claim[];
}

interface ActiveRun {
  issue_key: string;
  title: string;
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

interface SessionsData {
  sessions: Session[];
  active_runs: ActiveRun[];
}

interface Span {
  span: string;
  [key: string]: string;
}

type Counts = Record<string, number>;

function bump(counts: Counts, key: string | undefined) {
  const k = key || "—";
  counts[k] = (counts[k] ?? 0) + 1;
}

function CountTable({ title, counts }: { title: string; counts: Counts }) {
  const rows = Object.entries(counts).sort((a, b) => b[1] - a[1]);
  return (
    <div className="card p-3">
      <div className="mb-2 text-[12px] font-medium text-[var(--text-secondary)]">{title}</div>
      {rows.length === 0 ? (
        <div className="text-[12px] text-[var(--text-tertiary)]">—</div>
      ) : (
        <table className="w-full text-[12px]">
          <tbody>
            {rows.map(([k, n]) => (
              <tr key={k}>
                <td className="truncate py-0.5 pr-2 font-mono">{k}</td>
                <td className="py-0.5 text-right tabular-nums">{n}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

/** Active sessions, their claims and heartbeat, and the runs in progress (ADR-038 Decision 9). */
export function SessionsView() {
  const { m } = useLocale();
  const s = m.sessions;
  const [data, setData] = useState<SessionsData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [bySession, setBySession] = useState<Counts>({});
  const [byRun, setByRun] = useState<Counts>({});
  const [bySkill, setBySkill] = useState<Counts>({});

  const load = useCallback(async () => {
    try {
      const d = await call<SessionsData>("GET", "/v1/views/sessions");
      setData(d);
      setError(null);
      const sess: Counts = {};
      const run: Counts = {};
      const skill: Counts = {};
      const labels = new Map(d.sessions.map((x) => [x.id, x.label || x.id]));
      for (const r of d.active_runs) {
        const detail = await call<{ spans: Span[] }>(
          "GET",
          `/v1/telemetry/runs/${encodeURIComponent(r.run_id)}`
        );
        for (const sp of detail.spans) {
          const sid = sp["popsicle.session"];
          bump(sess, sid ? labels.get(sid) ?? sid : undefined);
          bump(run, r.issue_key);
          bump(skill, sp["popsicle.skill"]);
        }
      }
      setBySession(sess);
      setByRun(run);
      setBySkill(skill);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);
  useRefresh(load);

  if (error) return <div className="page text-[13px] text-[var(--accent-red)]">{error}</div>;
  if (!data) return <div className="page text-[13px] text-[var(--text-muted)]">…</div>;

  return (
    <div className="page space-y-6">
      <header>
        <h1 className="page-title">{s.title}</h1>
        <p className="page-subtitle">{s.subtitle}</p>
      </header>
      <section>
        <h2 className="section-title">{s.label}</h2>
        {data.sessions.length === 0 ? (
          <div className="card empty">{s.empty}</div>
        ) : (
          <div className="grid gap-3 lg:grid-cols-2">
            {data.sessions.map((x) => (
              <div key={x.id} className="card p-4">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="truncate text-[14px] font-medium">{x.label || x.id}</div>
                    <div className="mt-0.5 font-mono text-[11px] text-[var(--text-muted)]">{x.id}</div>
                  </div>
                  <span className="pill">
                    {x.owner}@{x.host}
                  </span>
                </div>
                <div className="mt-3 text-[12px] text-[var(--text-secondary)]">
                  {s.lastSeen} <span className="tabular-nums text-[var(--text-primary)]">{formatTime(x.last_seen_at)}</span>
                </div>
                <div className="mt-3 space-y-1.5">
                  {x.claims.length === 0 ? (
                    <div className="text-[12px] text-[var(--text-muted)]">{s.noClaims}</div>
                  ) : (
                    x.claims.map((c) => (
                      <div key={`${c.run_id}:${c.stage}`} className="note">
                        <span className="font-medium text-[var(--text-primary)]">{c.stage}</span> · {c.run_id.slice(-8)} · {s.until} {formatTime(c.expires_at)}
                      </div>
                    ))
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
      <section>
        <h2 className="section-title">{s.runs}</h2>
        {data.active_runs.length === 0 ? (
          <div className="card empty">{s.noRuns}</div>
        ) : (
          <div className="card divide-y divide-[var(--border)]">
            {data.active_runs.map((r) => (
              <div key={r.run_id} className="px-4 py-3">
                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0 truncate text-[13px]">
                    <span className="font-mono text-[var(--accent)]">{r.issue_key}</span> <span className="font-medium">{r.title}</span>
                  </div>
                  <span className="pill">
                    {r.stage} · {r.stage_index + 1}/{r.total_stages}
                  </span>
                </div>
                <div className="mt-1 text-[12px] text-[var(--text-secondary)]">
                  {r.pipeline}
                  {r.claimed_by ? ` · ${s.claimedBy} ${r.claimed_by} ${s.until} ${formatTime(r.lease_expires_at)}` : ` · ${s.unclaimed}`}
                </div>
                {r.worktree_path && <div className="mt-1 font-mono text-[11px] text-[var(--text-muted)]">{r.worktree_path}</div>}
                {r.last_note && <div className="note mt-2">{r.last_note}</div>}
              </div>
            ))}
          </div>
        )}
      </section>
      <section>
        <h2 className="section-title">{s.telemetry}</h2>
        <div className="grid gap-3 md:grid-cols-3">
          <CountTable title={s.bySession} counts={bySession} />
          <CountTable title={s.byRun} counts={byRun} />
          <CountTable title={s.bySkill} counts={bySkill} />
        </div>
      </section>
    </div>
  );
}
