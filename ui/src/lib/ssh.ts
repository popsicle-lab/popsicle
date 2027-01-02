import type { BadgeVariant } from "@/components/ui/badge";
import { duration, jobWords, standingOf, type Job } from "./machines";
import type { Reason } from "./reason";
import { formatTime } from "./time";

type T = (zh: string, en: string) => string;

export interface SshProblem extends Reason {
  message: string;
  next: string;
}

/** What is known of a machine looked at over SSH (PDR-037), in both lists. */
export interface SshSight {
  alias: string;
  identity: string;
  /** What follows holds now; else it is how it was at `seen_at`. */
  current: boolean;
  seen_at: string;
  problem: SshProblem | null;
  name?: string;
  version?: string;
  open_jobs?: { queued: number; running: number; other_projects: { queued: number; running: number } };
}

/** `ssh_machines` of `GET /v1/machines`. */
export interface SshMachine extends SshSight {
  system?: { os: string; arch: string; cpus: number | null; memory_total_bytes: number | null; memory_available_bytes: number | null };
  disk?: { total_bytes: number | null; available_bytes: number | null };
  capacity?: { slots: number; slots_used: number };
  acceptance?: { state: string; reason: string | null };
  project_linked?: boolean | null;
}

export interface SshJob extends Pick<Job, "id" | "project" | "issue_key" | "stage" | "check" | "commit" | "state" | "outcome" | "submitted_at" | "finished_at" | "waiting_secs" | "waiting_for" | "no_compatible_machine"> {
  ref: string;
  started_at: string | null;
  queued_secs: number;
  run_secs: number | null;
  attempt: number | null;
  process_gone: boolean;
}

/** `ssh_machines` of `GET /v1/queue`. */
export interface SshQueue extends SshSight {
  jobs?: SshJob[];
  more?: number;
}

/** What a reader has to know before the numbers: `[what is the matter, what to do]`. */
export function problemWords(t: T, m: SshSight): [string, string] {
  const p = m.problem;
  if (!p) return [t("超过两分钟没有看到它", "not seen for more than two minutes"), t("打开这个页面时会再去看", "it is looked at again while this page is open")];
  const a = m.alias;
  const arg = (k: string) => String(p.args[k] ?? "");
  const again = t(`终端里 ssh ${a} 能登录之后，这里会自动更新`, `once ssh ${a} works in a terminal, this page follows`);
  const upgrade = t(`在 ${a} 上升级 Popsicle`, `upgrade Popsicle on ${a}`);
  switch (p.code) {
    case "timeout":
      return [t(`${arg("secs")} 秒内没有答复`, `no answer within ${arg("secs")} seconds`), again];
    case "unknown_host":
      return [t("SSH 找不到它的地址", "ssh finds no address for it"), t("检查 SSH 设置里的这个别名，以及网络", "check the alias in your SSH configuration, and the network")];
    case "refused":
      return [t("它拒绝了连接", "it refused the connection"), again];
    case "unreachable":
      return [t("网络到不了它", "there is no network route to it"), again];
    case "disconnected":
      return [t("没答完就断开了", "the connection ended before it answered"), again];
    case "auth_failed":
      return [t("它没有接受登录", "it did not accept the login"), t(`让 ssh ${a} 不用输入就能登录，例如把密钥加进 ssh-agent`, `make ssh ${a} work without a question, for example with ssh-agent`)];
    case "host_key_unknown":
      return [t("还不认识它的主机密钥", "its host key is not known here yet"), t(`在终端里运行 ssh ${a}，核对它给出的密钥；Popsicle 不替你放行`, `run ssh ${a} in a terminal and compare the key; Popsicle does not accept one for you`)];
    case "host_key_changed":
      return [t("它的主机密钥和以前的不一样", "its host key is not the one known here"), t("先查清它是不是被换过，再用 ssh 接受新密钥；Popsicle 不替你放行", "find out whether it was replaced before you accept its new key with ssh; Popsicle does not do it for you")];
    case "ssh_missing":
      return [t("这台电脑上没有 ssh", "there is no ssh on this computer"), t("安装 OpenSSH", "install OpenSSH")];
    case "ssh_config":
      return [t("SSH 设置有错", "ssh does not accept its configuration"), t(`ssh -G ${a} 会说哪里不对`, `ssh -G ${a} says what is wrong`)];
    case "not_installed":
      return [t("它上面没有装 Popsicle，或者非交互的 shell 找不到", "Popsicle is not installed there, or its shell does not find it"), t(`在 ${a} 上安装到 ~/.local/bin`, `install it on ${a} into ~/.local/bin`)];
    case "remote_too_old":
      return [t("它上面的 Popsicle 太旧，看不了：0.15.0 及更早没有这个命令", "the Popsicle there cannot be looked at: 0.15.0 and older have no command for it"), upgrade];
    case "remote_older":
      return [t(`它上面的 Popsicle（${arg("version")}）格式太旧`, `the Popsicle there (${arg("version")}) answers in an older format`), upgrade];
    case "here_too_old":
      return [t(`它上面的 Popsicle（${arg("version")}）比这里的新，读不懂`, `the Popsicle there (${arg("version")}) is newer than this one can read`), t("在这台电脑上升级 Popsicle", "upgrade Popsicle on this computer")];
    case "not_registered":
      return [t("它在自己那边没有登记", "it is not registered there"), t(`在 ${a} 上运行 popsicle machine register`, `on ${a}, run popsicle machine register`)];
    case "registry_format":
      return [t("它的登记库属于另一个版本的 Popsicle", "its registry belongs to another version of Popsicle"), t(`在 ${a} 上用最新的那个版本运行一次 popsicle machine list`, `on ${a}, run popsicle machine list once with the newest version there`)];
    case "registry_unreadable":
      return [t("登录的账号读不了它的登记库", "the login cannot read the registry there"), t(`在 ${a} 上看 ~/.popsicle 属于谁`, `on ${a}, see who owns ~/.popsicle`)];
    case "identity_changed":
      return [t(`答话的是另一台机器：${arg("name")}（${arg("now")}），原来是 ${arg("was")}`, `another machine answers: ${arg("name")} (${arg("now")}); it was ${arg("was")}`), t("核实之后在终端里确认：", "find out whether that is right, then confirm it in a terminal:")];
    default:
      return [p.message, p.next];
  }
}

/** The command that settles a problem, when there is one to run here. */
export const settling = (m: SshSight) => (m.problem?.code === "identity_changed" ? `popsicle machine confirm --ssh ${m.alias} --identity ${String(m.problem.args.now)}` : null);

/** Never "idle": what else runs there is not seen. */
export function sshStanding(t: T, m: SshSight & Pick<SshMachine, "acceptance">): [string, BadgeVariant] {
  if (m.problem?.code === "identity_changed") return [t("待确认", "to be confirmed"), "warning"];
  if (!m.current) return m.problem ? [t("看不到", "out of sight"), "danger"] : [t("已过期", "out of date"), "warning"];
  if (m.acceptance && m.acceptance.state !== "accepting") return [m.acceptance.state === "paused" ? t("那边已暂停", "paused there") : t("那边已停用", "retired there"), "warning"];
  const open = m.open_jobs;
  if (!open) return [t("未知", "unknown"), "warning"];
  const running = open.running + open.other_projects.running;
  if (running > 0) return [t("在跑", "working"), "info"];
  if (open.queued + open.other_projects.queued > 0) return [t("有排队", "jobs waiting"), "info"];
  return [t("没有 Popsicle 任务", "no Popsicle jobs"), "neutral"];
}

/** `[running, queued]` of the jobs without details: of projects that are not on this computer. */
export const withoutDetails = (m: SshSight): [number, number] => [m.open_jobs?.other_projects.running ?? 0, m.open_jobs?.other_projects.queued ?? 0];

export function openWords(t: T, m: SshSight): string {
  const open = m.open_jobs;
  if (!open) return "—";
  const count = (n: { running: number; queued: number }) => [n.running > 0 && t(`${n.running} 个在跑`, `${n.running} running`), n.queued > 0 && t(`${n.queued} 个排队`, `${n.queued} queued`)].filter(Boolean).join(t("、", ", "));
  const [mine, others] = [count(open), count(open.other_projects)];
  return [mine, others && t(`其他项目 ${others}`, `other projects: ${others}`)].filter(Boolean).join(t("；", "; ")) || "—";
}

/** A job of the queue, here or on a machine over SSH. */
export interface AnyJob extends Job {
  over?: SshQueue;
  processGone?: boolean;
}

/** In the shape of a job here, so that one table shows both; `id` says where it is. */
export const fromSsh = (over: SshQueue): AnyJob[] =>
  (over.jobs ?? []).map((j) => ({
    ...j,
    id: j.ref,
    over,
    processGone: j.process_gone,
    run_id: "",
    product: "",
    note: null,
    needs: { slots: 0 },
    attempts: j.attempt === null ? [] : [{ id: "", number: j.attempt, machine: over.alias, machine_id: "", queued_secs: j.queued_secs, run_secs: j.run_secs ?? 0, started_at: j.started_at ?? "", outcome: j.outcome, detail: null, log: null }],
  }));

/** Its state; for what is out of date, as what it was. */
export function anyJobWords(t: T, j: AnyJob): [string, BadgeVariant] {
  const [words, tone] = jobWords(t, standingOf(j));
  if (j.over && !j.over.current) return [t(`上次看到：${words}`, `last seen: ${words}`), "neutral"];
  if (j.processGone) return [t("进程已不在", "process gone"), "warning"];
  return [words, tone];
}

export const seenWords = (t: T, m: SshSight) => (m.current ? t(`${formatTime(m.seen_at)}看到`, `seen ${formatTime(m.seen_at)}`) : t(`最近一次看到：${formatTime(m.seen_at)}`, `last seen ${formatTime(m.seen_at)}`));

export const waited = (j: AnyJob) => {
  const secs = j.waiting_secs ?? j.attempts.at(-1)?.queued_secs;
  return secs === undefined ? "—" : duration(secs);
};
