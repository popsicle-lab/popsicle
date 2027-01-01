import type { BoardColumn, IssueInfo } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import type { Reason } from "./reason";

/** `GET /v1/views/sessions`. */
export interface ActiveRun {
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

export interface SessionView {
  id: string;
  label: string;
  owner: string;
  host: string;
  last_seen_at: string;
  claims: { run_id: string; stage: string; expires_at: string }[];
}

export interface WorkView {
  sessions: SessionView[];
  active_runs: ActiveRun[];
  recently_closed: { key: string; title: string; conclusion?: string | null }[];
  acceptance: {
    issue_key: string;
    run_id: string;
    status: string;
    detail: string;
    commit: string | null;
    /** Why it is not about what is there now. */
    misfits: Reason[];
    /** Let through by the project's policy, not proven. */
    unproven: number | null;
  } | null;
}

export const useWork = () => useLoad<WorkView>("/v1/views/sessions");

/** `ui-redesign (01MB…)` → `ui-redesign`. */
export const who = (claimedBy: string) => claimedBy.replace(/ \([0-9A-Z]{26}\)$/, "");

type T = (zh: string, en: string) => string;

/** From what can begin to what is done. */
export const COLUMNS: BoardColumn[] = ["ready", "waiting", "under_way", "awaiting_joint", "needs_person", "done"];
/** In a list what needs somebody comes first. */
export const URGENCY: BoardColumn[] = ["needs_person", "under_way", "awaiting_joint", "ready", "waiting", "done"];

export function columnWords(t: T, c: BoardColumn): string {
  return {
    ready: t("可以做", "Ready"),
    waiting: t("等别的 issue", "Waiting for others"),
    under_way: t("进行中", "Under way"),
    awaiting_joint: t("待合验", "Awaiting joint acceptance"),
    needs_person: t("要人处理", "Needs a person"),
    done: t("已完成", "Done"),
  }[c];
}

export const columnOf = (i: IssueInfo): BoardColumn => i.column ?? (i.status === "done" ? "done" : i.active_run_id ? "under_way" : "ready");

export const keyNumber = (key: string) => Number(key.split("-").pop()) || 0;
