import type { BadgeVariant } from "@/components/ui/badge";
import type { Reason } from "./reason";

/** `GET /v1/machines`. */
export interface Machine {
  id: string;
  name: string;
  local: boolean;
  system: { os: string; arch: string; cpus: number | null; memory_total_bytes: number | null; disk_total_bytes: number | null };
  capacity: { slots: number; slots_used: number; roles: string[]; tools: string[] };
  executors: { name: string; kind: string }[];
  pools: string[];
  in_use: { id: string; holder: string; slots: number; exclusive: string[]; since: string }[];
  registered_at: string;
  online: boolean;
  last_seen_at: string;
  observation: { at: string; stale: boolean; memory_available_bytes: number | null; disk_available_bytes: number | null };
  acceptance: { state: "accepting" | "paused" | "retired"; reason: string | null; changed_at: string };
  projects: { workspace_id: string; name: string }[];
  can_accept: boolean;
  refusals: { code: string; message: string }[];
}

export interface Attempt {
  id: string;
  number: number;
  machine: string;
  machine_id: string;
  queued_secs: number;
  run_secs: number;
  started_at: string;
  outcome: string | null;
  detail: string | null;
  log: string | null;
}

/** `GET /v1/queue`. */
export interface Job {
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
  note: string | null;
  submitted_at: string;
  finished_at: string | null;
  waiting_secs: number | null;
  waiting_for: { message: string; reasons?: Reason[]; lasting: boolean }[];
  no_compatible_machine: boolean;
  attempts: Attempt[];
}

type T = (zh: string, en: string) => string;

const GB = 2 ** 30;
export const gb = (bytes: number | null) => (bytes === null ? "—" : `${Math.round(bytes / GB)} GB`);

/** How much of something is taken, 0 to 1; null when it was not measured. */
export const taken = (available: number | null, total: number | null) => (available === null || !total ? null : 1 - available / total);

/** Above this, memory or disk is short. */
const TIGHT = 0.9;
export const isTight = (share: number | null) => share !== null && share > TIGHT;

export const memory = (m: Machine) => taken(m.observation.memory_available_bytes, m.system.memory_total_bytes);
export const disk = (m: Machine) => taken(m.observation.disk_available_bytes, m.system.disk_total_bytes);

export type Standing = "refuses" | "tight" | "full" | "working" | "idle" | "retired";

/** What needs somebody comes first. */
const ORDER: Standing[] = ["refuses", "tight", "full", "working", "idle", "retired"];

export function standing(m: Machine): Standing {
  if (m.acceptance.state === "retired") return "retired";
  if (!m.can_accept) return "refuses";
  if (isTight(memory(m)) || isTight(disk(m))) return "tight";
  if (m.capacity.slots_used >= m.capacity.slots) return "full";
  return m.capacity.slots_used > 0 ? "working" : "idle";
}

export const rank = (m: Machine) => ORDER.indexOf(standing(m));
export const needsSomebody = (m: Machine) => standing(m) === "refuses" || standing(m) === "tight";

export function standingWords(t: T, m: Machine): [string, BadgeVariant] {
  switch (standing(m)) {
    case "refuses":
      return m.online ? [t("不接单", "not accepting"), "warning"] : [t("没有消息", "not heard from"), "danger"];
    case "tight":
      return [t("资源紧", "short of resources"), "warning"];
    case "full":
      return [t("满了", "full"), "info"];
    case "working":
      return [t("在跑", "working"), "info"];
    case "idle":
      return [t("空闲", "idle"), "success"];
    case "retired":
      return [t("已停用", "retired"), "neutral"];
  }
}

/** One word for where a job is: its state, or how it ended. */
export const standingOf = (j: Job) => (j.state === "done" ? (j.outcome ?? "unknown") : j.state);

const JOB: Record<string, [string, string, BadgeVariant]> = {
  queued: ["排队", "queued", "neutral"],
  running: ["在跑", "running", "info"],
  passed: ["通过", "passed", "success"],
  failed: ["代码没过", "failed", "danger"],
  environment: ["环境问题", "environment", "warning"],
  interrupted: ["中断", "interrupted", "warning"],
  timed_out: ["超时", "timed out", "warning"],
  canceled: ["已取消", "canceled", "neutral"],
  unknown: ["未知", "unknown", "warning"],
};

export function jobWords(t: T, standing: string): [string, BadgeVariant] {
  const look = JOB[standing];
  return look ? [t(look[0], look[1]), look[2]] : [standing, "neutral"];
}

/**
 * Ended badly with nothing later of the same stage and check to say otherwise,
 * or waiting for a machine that does not exist. Newest first in `jobs`.
 */
export function unsettled(jobs: Job[]): Set<string> {
  const seen = new Set<string>();
  const out = new Set<string>();
  for (const j of jobs) {
    const what = `${j.run_id} ${j.stage} ${j.check}`;
    if (!seen.has(what) && ((j.state === "done" && j.outcome !== "passed") || j.no_compatible_machine)) out.add(j.id);
    seen.add(what);
  }
  return out;
}

export function duration(secs: number): string {
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m ${secs % 60}s`;
  return `${Math.floor(secs / 3600)}h ${Math.floor((secs % 3600) / 60)}m`;
}
