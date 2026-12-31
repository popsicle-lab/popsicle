import { useState } from "react";
import type { Page } from "../app/router";
import { useAction, useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { formatTime } from "../lib/time";
import { reasonText, type Reason } from "../lib/reason";
import { Loading } from "../components/Loading";

interface Machine {
  id: string;
  name: string;
  local: boolean;
  system: { os: string; arch: string; cpus: number | null; memory_total_bytes: number | null };
  capacity: { slots: number; slots_used: number; roles: string[]; tools: string[] };
  executors: { name: string; kind: string }[];
  pools: string[];
  in_use: { id: string; holder: string; slots: number; exclusive: string[]; since: string }[];
  online: boolean;
  last_seen_at: string;
  observation: { at: string; stale: boolean; memory_available_bytes: number | null; disk_available_bytes: number | null };
  acceptance: { state: string; reason: string | null };
  projects: { workspace_id: string; name: string }[];
  can_accept: boolean;
  refusals: { code: string; message: string }[];
}

interface Attempt {
  id: string;
  number: number;
  machine: string;
  queued_secs: number;
  run_secs: number;
  started_at: string;
  outcome: string | null;
  detail: string | null;
  log: string | null;
}

interface Job {
  id: string;
  project: string;
  issue_key: string;
  run_id: string;
  stage: string;
  check: string;
  product: string;
  commit: string;
  needs: { slots: number };
  state: "queued" | "running" | "done" | "canceled";
  outcome: string | null;
  waiting_secs: number | null;
  waiting_for: { message: string; reasons?: Reason[]; lasting: boolean }[];
  attempts: Attempt[];
}

const gb = (bytes: number | null) => (bytes === null ? null : `${(bytes / 2 ** 30).toFixed(0)} GB`);

function duration(secs: number): string {
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m${secs % 60}s`;
  return `${Math.floor(secs / 3600)}h${Math.floor((secs % 3600) / 60)}m`;
}

/** Who has the slots, why a check does not run, and where one ran. */
export function Machines({ navigate }: { navigate: (p: Page) => void }) {
  const t = useT();
  // Machines and the queue are shared by projects; no change feed covers them.
  const machines = useLoad<{ machines: Machine[] }>("/v1/machines", 5000);
  const queue = useLoad<{ jobs: Job[] }>("/v1/queue", 5000);
  return (
    <div className="page space-y-6">
      <section className="space-y-3">
        <h1 className="page-title">{t("机器", "Machines")}</h1>
        {machines.error && <div className="error-box">{machines.error}</div>}
        {!machines.data && !machines.error && <div className="card"><Loading /></div>}
        {machines.data?.machines.length === 0 && (
          <div className="card empty">
            {t("还没有登记机器。在这台机器上运行 ", "No machine is registered. On this machine, run ")}
            <code>popsicle machine register</code>
          </div>
        )}
        {machines.data?.machines.map((m) => <MachineCard key={m.id} machine={m} reload={machines.reload} />)}
      </section>
      <section className="space-y-3">
        <h2 className="text-[17px] font-semibold">{t("队列", "Queue")}</h2>
        {queue.error && <div className="error-box">{queue.error}</div>}
        {queue.data?.jobs.length === 0 && <div className="card empty">{t("没有后台检查。", "No background checks.")}</div>}
        {!!queue.data?.jobs.length && (
          <div className="card divide-y divide-[var(--border)]">
            {queue.data.jobs.map((j) => (
              <JobRow key={j.id} job={j} reload={queue.reload} navigate={navigate} />
            ))}
          </div>
        )}
      </section>
    </div>
  );
}

function MachineCard({ machine: m, reload }: { machine: Machine; reload: () => void }) {
  const t = useT();
  const { act, busy, failure } = useAction(reload);
  const unknown = t("未知", "unknown");
  const paused = m.acceptance.state === "paused";
  const seen = m.observation;
  const facts = [
    `${m.system.os}/${m.system.arch}`,
    m.system.cpus ? t(`${m.system.cpus} 核`, `${m.system.cpus} CPUs`) : null,
    t(`内存 ${gb(m.system.memory_total_bytes) ?? unknown}，可用 ${gb(seen.memory_available_bytes) ?? unknown}`, `memory ${gb(m.system.memory_total_bytes) ?? unknown}, ${gb(seen.memory_available_bytes) ?? unknown} available`),
    t(`磁盘可用 ${gb(seen.disk_available_bytes) ?? unknown}`, `disk ${gb(seen.disk_available_bytes) ?? unknown} available`),
  ].filter(Boolean);
  return (
    <div className="card space-y-2 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[14.5px] font-semibold">{m.name}</span>
        {m.local && <span className="badge">{t("本机", "this machine")}</span>}
        <span className={m.can_accept ? "badge badge-success" : "badge badge-warning"}>{m.can_accept ? t("可接单", "accepting") : t("不可接单", "not accepting")}</span>
        <span className="flex-1" />
        {m.acceptance.state !== "retired" && (
          <button type="button" className="btn btn-secondary" disabled={busy} onClick={() => void act("POST", `/v1/machines/${encodeURIComponent(m.id)}/acceptance`, { state: paused ? "accepting" : "paused" })}>
            {paused ? t("恢复接单", "Resume") : t("暂停接单", "Pause")}
          </button>
        )}
      </div>
      {failure && <div className="error-box">{failure}</div>}
      {m.refusals.map((r) => (
        <p key={r.code} className="text-[12.5px] text-[var(--accent-yellow)]">
          {reasonText(t, { code: r.code, args: {} }, r.message)}
          {r.code === "paused" && m.acceptance.reason && `：${m.acceptance.reason}`}
        </p>
      ))}
      <p className="text-[12px] text-[var(--text-muted)]">
        {facts.join(" · ")} · {t("观测于 ", "observed ")}
        {formatTime(seen.at)}
        {seen.stale && t("（已过期）", " (stale)")}
      </p>
      <div className="flex items-center gap-3 text-[12.5px]">
        <span className="shrink-0">
          {t("名额", "Slots")} {m.capacity.slots_used}/{m.capacity.slots}
        </span>
        <div className="h-1.5 max-w-60 flex-1 overflow-hidden rounded-full bg-[var(--bg-hover)]">
          <div className="h-full bg-[var(--accent)]" style={{ width: `${Math.min(100, (m.capacity.slots_used / Math.max(1, m.capacity.slots)) * 100)}%` }} />
        </div>
      </div>
      {m.in_use.map((r) => (
        <p key={r.id} className="text-[12.5px]">
          {t(`${r.holder} 占 ${r.slots} 个名额`, `${r.holder} has ${r.slots} slot(s)`)}
          {r.exclusive.length > 0 && t(`，独占 ${r.exclusive.join("、")}`, `, alone with ${r.exclusive.join(", ")}`)}
          <span className="text-[var(--text-muted)]"> · {t("从 ", "since ")}{formatTime(r.since)}</span>
        </p>
      ))}
      <p className="text-[12px] text-[var(--text-muted)]">
        {t("可用项目：", "Projects: ")}
        {m.projects.map((p) => p.name).join("、") || t("没有", "none")}
        {m.pools.length > 0 && ` · ${t("资源池：", "Pools: ")}${m.pools.join("、")}`}
        {m.capacity.roles.length > 0 && ` · ${t("角色：", "Roles: ")}${m.capacity.roles.join("、")}`}
        {m.capacity.tools.length > 0 && ` · ${t("工具：", "Tools: ")}${m.capacity.tools.join("、")}`}
        {m.executors.length > 0 && ` · ${t("执行器：", "Executors: ")}${m.executors.map((e) => e.name).join("、")}`}
      </p>
    </div>
  );
}

const LOOK: Record<string, [string, string, string]> = {
  queued: ["排队", "queued", "badge badge-neutral"],
  running: ["在跑", "running", "badge badge-accent"],
  passed: ["通过", "passed", "badge badge-success"],
  failed: ["代码没过", "failed", "badge badge-danger"],
  environment: ["环境问题", "environment", "badge badge-warning"],
  interrupted: ["中断", "interrupted", "badge badge-warning"],
  timed_out: ["超时", "timed out", "badge badge-warning"],
  canceled: ["已取消", "canceled", "badge badge-neutral"],
  unknown: ["未知", "unknown", "badge badge-warning"],
};

function JobRow({ job, reload, navigate }: { job: Job; reload: () => void; navigate: (p: Page) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const { act, busy, failure } = useAction(reload);
  const key = job.state === "done" ? (job.outcome ?? "unknown") : job.state;
  const look = LOOK[key] ?? [key, key, "badge badge-neutral"];
  const path = `/v1/queue/${encodeURIComponent(job.id)}`;
  const going = job.state === "queued" || job.state === "running";
  return (
    <div className="px-4 py-2.5 text-[13px]">
      <div className="flex flex-wrap items-center gap-2">
        <span className={look[2]}>{t(look[0], look[1])}</span>
        <button type="button" className="font-mono text-[12.5px] underline" aria-expanded={open} onClick={() => setOpen((v) => !v)}>
          {job.check}
        </button>
        <span className="text-[var(--text-secondary)]">
          {job.project} · {job.issue_key} · {job.stage}
        </span>
        <span className="font-mono text-[11.5px] text-[var(--text-muted)]">{job.commit.slice(0, 10)}</span>
        <span className="flex-1" />
        {going && (
          <button type="button" className="btn btn-ghost" disabled={busy} onClick={() => void act("POST", `${path}/cancel`, {})}>
            {t("取消", "Cancel")}
          </button>
        )}
        {!going && job.outcome !== "passed" && (
          <button type="button" className="btn btn-ghost" disabled={busy} onClick={() => void act("POST", `${path}/retry`, {})}>
            {t("重试", "Retry")}
          </button>
        )}
      </div>
      {failure && <div className="error-box">{failure}</div>}
      {job.state === "queued" && (
        <p className="text-[12.5px] text-[var(--text-secondary)]">
          {job.waiting_secs !== null && t(`已等 ${duration(job.waiting_secs)}`, `waiting ${duration(job.waiting_secs)}`)}
          {job.waiting_for.map((w) => (
            <span key={w.message} className={w.lasting ? "text-[var(--accent-red)]" : ""}>
              {" · "}
              {w.reasons?.map((r) => reasonText(t, r, w.message)).join(t("；", "; ")) ?? w.message}
              {w.lasting && t("（等下去也没用）", " (waiting will not help)")}
            </span>
          ))}
        </p>
      )}
      {open && (
        <div className="mt-1 space-y-1 text-[12.5px]">
          <button type="button" className="font-mono text-[11.5px] underline" onClick={() => navigate({ kind: "pipeline", runId: job.run_id })}>
            {job.run_id}
          </button>
          {job.attempts.map((a) => (
            <div key={a.id}>
              {t(`第 ${a.number} 次`, `attempt ${a.number}`)} · {a.machine} · {formatTime(a.started_at)} · {t(`排队 ${duration(a.queued_secs)}，执行 ${duration(a.run_secs)}`, `queued ${duration(a.queued_secs)}, ran ${duration(a.run_secs)}`)} · {a.outcome ?? t("在跑", "running")}
              {a.detail && <p className="whitespace-pre-wrap break-words text-[12px] text-[var(--text-secondary)]">{a.detail}</p>}
              {a.log && <p className="break-all font-mono text-[11px] text-[var(--text-muted)]">{a.log}</p>}
            </div>
          ))}
          {job.attempts.length === 0 && <p className="text-[var(--text-muted)]">{t("还没有执行过。", "It has not run yet.")}</p>}
        </div>
      )}
    </div>
  );
}
