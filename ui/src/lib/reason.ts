import { formatTime } from "./time";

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
  members_ready: () => ["成员都到齐了，还没有合验过", "every member is ready, never verified"],
  // where a delivery is (PDR-032)
  outdated: (a) => {
    const commit = s(a.commit).slice(0, 10);
    const n = Number(a.commits ?? 0);
    const why = (Array.isArray(a.why) ? (a.why as Reason[]) : []).filter((r) => n === 0 || r.code !== "other_commit");
    const list = (at: 0 | 1) => why.map((r) => WORDS[r.code]?.(r.args ?? {})[at] ?? r.code).join(at ? "; " : "；");
    const zh = [n > 0 && `之后又有 ${n} 个提交`, list(0)].filter(Boolean).join("；");
    const en = [n > 0 && `${n} commit(s) came after it`, list(1)].filter(Boolean).join("; ");
    const passed = a.status === "passed";
    return [`上次合验在 ${commit} 上${passed ? "通过" : "没过"}，不适用于现在：${zh}`, `the joint acceptance ${passed ? "passed" : "failed"} on ${commit}, not on what is there now: ${en}`];
  },
  other_commit: (a) => [`证据来自 ${s(a.commit).slice(0, 10)}`, `it is of ${s(a.commit).slice(0, 10)}`],
  changed_then: () => ["当时目录里有没提交的改动", "the checkout had changes of its own then"],
  changed_now: () => ["现在目录里有没提交的改动", "the checkout has changes that are not committed"],
  other_config: (a) => [`检查 ${s(a.check)} 的配置改过`, `the check ${s(a.check)} is configured differently now`],
  other_environment: () => ["工具版本或机器不同", "found with other tools or on another machine"],
  environment_unknown: () => ["说不清环境是否相同", "it cannot be told whether the environment is the same"],
  evidence_gone: () => ["报告不在了或被改过", "its report is gone or was changed"],
  other_products: () => ["不是每个产品都验过", "not every product was verified"],
  members: (a) => [`${s(a.issues)} 是后来加入的`, `${e(a.issues)} came after it`],
  joint_failed: (a) => [`合验在现在的提交 ${s(a.commit).slice(0, 10)} 上没过：${s(a.detail)}`, `the joint acceptance failed on ${s(a.commit).slice(0, 10)}: ${s(a.detail)}`],
  uncommitted: () => ["目录里有没提交的改动", "there are changes that are not committed"],
  unpushed: (a) => [`${s(a.commits)} 个提交只在本机`, `${s(a.commits)} commit(s) are only here`],
  no_pull: (a) => [`还没有 PR（问于 ${formatTime(s(a.at))}）`, `no pull request (asked ${formatTime(s(a.at))})`],
  after_merge: (a) => [`PR 合并之后又有 ${s(a.commits)} 个提交`, `${s(a.commits)} commit(s) came after the merge`],
  pull_closed: () => ["PR 没合并就关闭了", "the pull request was closed without being merged"],
  checks_running: (a) => [`等检查跑完：${s(a.checks)}（问于 ${formatTime(s(a.at))}）`, `waits for ${e(a.checks)} (asked ${formatTime(s(a.at))})`],
  checks_failed: (a) => [`PR 的检查没过：${s(a.checks)}`, `checks failed: ${e(a.checks)}`],
  checks_unknown: () => ["读不到 PR 的检查结果", "the checks could not be read"],
  needs_review: (a) => [`等独立复查（问于 ${formatTime(s(a.at))}）`, `needs an independent review (asked ${formatTime(s(a.at))})`],
  blocked: (a) => [`GitHub 还不让合并，缺审批或别的分支规则（问于 ${formatTime(s(a.at))}）`, `GitHub does not let it be merged yet: a review or another rule (asked ${formatTime(s(a.at))})`],
  draft: () => ["PR 还是草稿", "the pull request is a draft"],
  conflicts: () => ["PR 与目标分支有冲突：先并入目标分支，再重新合验", "conflicts with the base: bring it in, then verify again"],
  behind: () => ["PR 落后于目标分支：先并入，再重新合验", "behind the base: bring it in, then verify again"],
  may_merge: (a) => [`可以合并，你有权限（问于 ${formatTime(s(a.at))}）`, `can be merged, and you may (asked ${formatTime(s(a.at))})`],
  may_not_merge: (a) => [`可以合并，但你没有权限，请有权限的人来（问于 ${formatTime(s(a.at))}）`, `can be merged, but not by you (asked ${formatTime(s(a.at))})`],
  merge: () => ["可以合并；你有没有权限不知道", "can be merged; whether you may is not known"],
  not_asked: () => ["还没问过 GitHub 这个提交", "GitHub was not asked about this commit yet"],
  asked_before: (a) => [`上次问 GitHub（${formatTime(s(a.at))}）之后又有新提交`, `the branch moved since GitHub was asked (${formatTime(s(a.at))})`],
  remote_unknown: (a) => [`问不到 GitHub：${s(a.why)}。不用 PR 的项目写 workflow.delivery`, `GitHub could not be asked: ${s(a.why)}. A project without pull requests sets workflow.delivery`],
  no_branch: (a) => [`这里没有分支 ${s(a.branch)}`, `there is no branch ${s(a.branch)} here`],
  to_close: () => ["都交付了，只差关闭", "delivered; only closing it is left"],
  unfinished: (a) => [`还没做完：${s(a.stages)}`, `not finished: ${e(a.stages)}`],
  delivered: () => ["已交付", "delivered"],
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
  // packs side by side (PDR-035)
  too_few_runs: (a) => [`样本不够：${s(a.older)} 个与 ${s(a.newer)} 个，各要 ${s(a.needs)} 个`, `too few runs: ${s(a.older)} and ${s(a.newer)}, it takes ${s(a.needs)} of each`],
  other_work: () => ["做的不是同一类事", "the runs are of different kinds of work"],
  not_one_content: () => ["有一边不是一份固定内容", "one side is not one fixed content"],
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
