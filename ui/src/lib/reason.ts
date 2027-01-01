/** Why something waits, as the engine reports it (PDR-029). */
export interface Reason {
  code: string;
  args: Record<string, unknown>;
}

type T = (zh: string, en: string) => string;

const s = (v: unknown): string => (Array.isArray(v) ? v.join("、") : v === null || v === undefined ? "" : String(v));
const e = (v: unknown): string => (Array.isArray(v) ? v.join(", ") : s(v));

/** `[Chinese, English]` for each code; what is not known here is shown as the engine wrote it. */
const WORDS: Record<string, (a: Record<string, unknown>) => [string, string]> = {
  ready: () => ["可以开始", "ready to start"],
  stages_done: () => ["阶段都完成了，可以关闭", "every stage is completed"],
  members_ready: () => ["成员都到齐了", "every member is ready"],
  under_way: (a) => [`进行中，阶段 ${s(a.stage)}`, `under way, stage ${s(a.stage)}`],
  sent_back: (a) => [`合验退回：${s(a.clauses)}`, `sent back by joint acceptance: ${e(a.clauses)}`],
  not_started: () => ["还没开始", "not started"],
  open: (a) => [`${s(a.title)}，还没完成`, `${s(a.title)}, not done yet`],
  unknown_issue: () => ["没有这个 issue", "it does not exist"],
  issues: (a) => [`等 ${s(a.issues)} 完成`, `after ${e(a.issues)}`],
  decision: (a) => [`等人决定：${s(a.questions)}`, `a decision: ${e(a.questions)}`],
  writing: (a) => [`${s(a.issue)} 正在 ${s(a.path)} 里写`, `${s(a.issue)} is writing in ${s(a.path)}`],
  claimed: (a) => [`阶段 ${s(a.stage)} 由 ${s(a.who)} 认领`, `stage ${s(a.stage)} is claimed by ${s(a.who)}`],
  joint: (a) => [`已就绪，等 ${s(a.issues)} 到齐后合验`, `ready; joint acceptance waits for ${e(a.issues)}`],
  elsewhere: (a) =>
    a.machine
      ? [`在另一台机器 ${s(a.machine)} 上做：${s(a.path)}`, `worked on at ${s(a.machine)}: ${s(a.path)}`]
      : [`目录不在这台机器上：${s(a.path)}`, `its directory is not on this machine: ${s(a.path)}`],
  // machines and the queue
  no_machine: () => ["还没有登记机器", "no machine is registered"],
  kept_for: (a) => [`留给排在前面的任务 ${s(a.job)}`, `kept for the older job ${s(a.job)}`],
  same_check: (a) => [`同一项检查已经在前面：${s(a.job)}`, `the same check is already ahead: ${s(a.job)}`],
  retired: () => ["已停用", "retired"],
  paused: () => ["已暂停接单", "paused"],
  offline: () => ["很久没有消息", "not heard from"],
  not_linked: () => ["没有关联这个项目", "the project is not linked"],
  wrong_os: (a) => [`需要 ${s(a.needs)}`, `needs ${s(a.needs)}`],
  wrong_arch: (a) => [`需要 ${s(a.needs)}`, `needs ${s(a.needs)}`],
  missing_role: (a) => [`需要角色 ${s(a.role)}`, `needs the role ${s(a.role)}`],
  missing_tools: (a) => [`缺少工具 ${s(a.tools)}`, `needs ${e(a.tools)}`],
  not_in_pool: (a) => [`不在资源池 ${s(a.pool)} 里`, `not in the pool ${s(a.pool)}`],
  no_executor: () => ["没有能接活的执行器", "no executor popsicle hands work to"],
  too_large: (a) => [`需要 ${s(a.needs)} 个名额，整台机器只有 ${s(a.slots)} 个`, `needs ${s(a.needs)} slots, the machine has ${s(a.slots)}`],
  slots_full: (a) => [`需要 ${s(a.needs)} 个名额，空闲 ${s(a.free)} 个`, `needs ${s(a.needs)} slots, ${s(a.free)} free`],
  exclusive_in_use: (a) => [`${s(a.name)} 正被 ${s(a.holder)} 独占`, `${s(a.name)} is in use by ${s(a.holder)}`],
  low_disk: (a) => [`需要 ${s(a.needs)} GB 磁盘，可用 ${s(a.free)} GB`, `needs ${s(a.needs)} GB of disk, ${s(a.free)} GB free`],
};

export function reasonText(t: T, reason: Reason | undefined, fallback: string): string {
  const words = reason && WORDS[reason.code]?.(reason.args ?? {});
  if (!words) return fallback;
  const machine = reason.code !== "elsewhere" && typeof reason.args?.machine === "string" ? `${reason.args.machine}: ` : "";
  return machine + t(...words);
}
