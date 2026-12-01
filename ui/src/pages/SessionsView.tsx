import { useCallback, useEffect, useState } from "react";
import { call } from "../lib/api";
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
    <div className="rounded-[var(--radius-md)] border border-[var(--border)] p-3">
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

  if (error) return <div className="p-6 text-[13px] text-[var(--danger)]">{error}</div>;
  if (!data) return <div className="p-6 text-[13px] text-[var(--text-tertiary)]">…</div>;

  return (
    <div className="space-y-6 p-6">
      <section>
        <h2 className="mb-3 text-[15px] font-semibold">{s.title}</h2>
        {data.sessions.length === 0 ? (
          <div className="text-[13px] text-[var(--text-tertiary)]">{s.empty}</div>
        ) : (
          <table className="w-full text-[13px]">
            <thead className="text-left text-[12px] text-[var(--text-secondary)]">
              <tr>
                <th className="py-1 pr-3">{s.label}</th>
                <th className="py-1 pr-3">{s.owner}</th>
                <th className="py-1 pr-3">{s.lastSeen}</th>
                <th className="py-1">{s.claims}</th>
              </tr>
            </thead>
            <tbody>
              {data.sessions.map((x) => (
                <tr key={x.id} className="border-t border-[var(--border)]">
                  <td className="py-1.5 pr-3">
                    <div>{x.label || "—"}</div>
                    <div className="font-mono text-[11px] text-[var(--text-tertiary)]">{x.id}</div>
                  </td>
                  <td className="py-1.5 pr-3">
                    {x.owner}@{x.host}
                  </td>
                  <td className="py-1.5 pr-3 tabular-nums">{x.last_seen_at}</td>
                  <td className="py-1.5">
                    {x.claims.length === 0
                      ? "—"
                      : x.claims.map((c) => (
                          <div key={`${c.run_id}:${c.stage}`} className="font-mono text-[12px]">
                            {c.stage} · {c.run_id.slice(-6)} · {s.until} {c.expires_at}
                          </div>
                        ))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
      <section>
        <h2 className="mb-3 text-[15px] font-semibold">{s.runs}</h2>
        {data.active_runs.length === 0 ? (
          <div className="text-[13px] text-[var(--text-tertiary)]">{s.noRuns}</div>
        ) : (
          <ul className="space-y-2 text-[13px]">
            {data.active_runs.map((r) => (
              <li key={r.run_id} className="rounded-[var(--radius-md)] border border-[var(--border)] p-3">
                <div className="font-medium">
                  {r.issue_key} {r.title}
                </div>
                <div className="text-[12px] text-[var(--text-secondary)]">
                  {r.pipeline} · {r.stage} ({r.stage_index + 1}/{r.total_stages})
                  {r.claimed_by ? ` · ${s.claimedBy} ${r.claimed_by} ${s.until} ${r.lease_expires_at}` : ""}
                </div>
                {r.worktree_path && (
                  <div className="font-mono text-[11px] text-[var(--text-tertiary)]">{r.worktree_path}</div>
                )}
                {r.last_note && <div className="mt-1 text-[12px]">{r.last_note}</div>}
              </li>
            ))}
          </ul>
        )}
      </section>
      <section>
        <h2 className="mb-3 text-[15px] font-semibold">{s.telemetry}</h2>
        <div className="grid grid-cols-3 gap-3">
          <CountTable title={s.bySession} counts={bySession} />
          <CountTable title={s.byRun} counts={byRun} />
          <CountTable title={s.bySkill} counts={bySkill} />
        </div>
      </section>
    </div>
  );
}
