import { useState } from "react";
import { Loading } from "../components/Loading";
import type { Page } from "../app/router";
import { useLoad } from "../hooks/useLoad";
import { DataTable } from "../components/DataTable";
import { Segmented } from "../components/Segmented";
import { reasonText, type Reason } from "../lib/reason";
import { useT } from "../i18n/t";

interface Rate {
  count: number;
  of: number;
  share: number | null;
}

interface Retries {
  rework: number;
  unstable: number;
  unclear: number;
}

interface Repeats {
  count: number;
  secs: number;
  approximate: number;
}

interface MetricsView {
  runs: number;
  issues: number;
  checks: { executions: number; reused: number; joint: number; red: number; run_secs: number; saved_secs: number; queued_secs: number; queued_known: number };
  first_pass: Rate;
  retries: Retries;
  repeats: Repeats;
  queue_attempts: { attempts: number; interrupted: number; environment: number; timed_out: number; canceled: number } | null;
  by_check: { check: string; executions: number; failed: number; reused: number; run_secs: number; first_pass: Rate; retries: Retries; repeats: Repeats }[];
  machine_time: { issues: number; median_secs: number | null; p90_secs: number | null; most: { issue: string; title: string; secs: number }[] };
  merged_but_open: { why_not?: string; branch?: string; as_of?: string; issues?: { issue: string; title: string; run_id: string }[] };
  perhaps_missed: { bugs: number; list: { tasks: string[]; delivered_by: string; bug: string }[] };
}

interface Version {
  /** `name@version` of a fixed content; two contents may share it. */
  pack: string | null;
  /** One content, the repository's own, or a run from before it was recorded. */
  content: { source: "fixed"; name: string; version: string; digest: string } | { source: "live"; name: string } | { source: "unrecorded" };
  runs: number;
  first_pass: Rate;
  rework_per_run: number;
  perhaps_missed: number;
  machine_secs: number | null;
  elapsed_secs: number | null;
}

interface Difference {
  first_pass: number | null;
  rework_per_run: number;
  machine_secs: number | null;
  elapsed_secs: number | null;
}

interface PackMetrics {
  enough_runs: number;
  kinds: { pipeline: string; issue_type: string; versions: Version[]; changes: { from: string; to: string; from_digest: string; to_digest: string; difference?: Difference; why_not?: string; reason?: Reason }[] }[];
}

function duration(secs: number): string {
  const s = Math.abs(secs);
  const sign = secs < 0 ? "-" : "";
  if (s < 60) return `${sign}${s}s`;
  if (s < 3600) return `${sign}${Math.floor(s / 60)}m${String(s % 60).padStart(2, "0")}s`;
  return `${sign}${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}m`;
}

const signed = (n: number, digits: number) => `${n > 0 ? "+" : ""}${n.toFixed(digits)}`;

/** Where the time goes, what was run for nothing, and what came of it. */
export function Metrics({ navigate }: { navigate: (p: Page) => void }) {
  const t = useT();
  const [days, setDays] = useState<number | null>(30);
  const { data, error } = useLoad<{ metrics: MetricsView }>(`/v1/metrics${days ? `?days=${days}` : ""}`);
  const packs = useLoad<{ pack_metrics: PackMetrics }>("/v1/metrics/packs");
  const m = data?.metrics;
  const none = t("没有数据", "no data");
  const time = (secs: number | null) => (secs === null ? none : duration(secs));
  const rate = (r: Rate) => (r.share === null ? none : `${Math.round(r.share * 100)}%（${r.count}/${r.of}）`);
  const issue = (key: string) => (
    <button type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: key })}>
      {key}
    </button>
  );
  const heads = (list: string[]) => (
    <thead className="text-xs text-muted-foreground">
      <tr>
        {list.map((h) => (
          <th key={h} className="whitespace-nowrap px-3 py-2 font-medium">
            {h}
          </th>
        ))}
      </tr>
    </thead>
  );
  const facts: { title: string; value: string; note: string }[] = m
    ? [
        {
          title: t("第一次就通过", "First pass"),
          value: rate(m.first_pass),
          note: t(`之后才过的：改了代码 ${m.retries.rework}，同一提交 ${m.retries.unstable}，说不清 ${m.retries.unclear}`, `later: after a change ${m.retries.rework}, same commit ${m.retries.unstable}, unclear ${m.retries.unclear}`),
        },
        {
          title: t("执行", "Executed"),
          value: t(`${m.checks.executions} 次，${duration(m.checks.run_secs)}`, `${m.checks.executions}, ${duration(m.checks.run_secs)}`),
          note: m.checks.queued_known
            ? t(`另排队 ${duration(m.checks.queued_secs)}（${m.checks.queued_known} 次有记录）`, `queued ${duration(m.checks.queued_secs)} (known for ${m.checks.queued_known})`)
            : t("排队时间没有数据；命令自己在里面排队的算在执行里", "queue time: no data; waiting inside a command counts as executing"),
        },
        {
          title: t("重复执行", "Repeated"),
          value: t(`${m.repeats.count} 次，${duration(m.repeats.secs)}`, `${m.repeats.count}, ${duration(m.repeats.secs)}`),
          note: m.repeats.approximate ? t(`同一提交已经通过又跑；${m.repeats.approximate} 次没有配置指纹，是近似比较`, `had passed on that commit; ${m.repeats.approximate} compared without the configuration`) : t("同一提交已经通过又跑", "had passed on that commit"),
        },
        {
          title: t("沿用", "Reused"),
          value: t(`${m.checks.reused} 次，省下 ${duration(m.checks.saved_secs)}`, `${m.checks.reused}, ${duration(m.checks.saved_secs)} saved`),
          note: t(`其中 ${m.checks.joint} 次来自议题合验`, `${m.checks.joint} from a joint acceptance`),
        },
        {
          title: t("每个 issue 的机器时间", "Machine time per issue"),
          value: time(m.machine_time.median_secs),
          note: t(`中位数；九成在 ${time(m.machine_time.p90_secs)} 以内，共 ${m.machine_time.issues} 个`, `median; 9 of 10 within ${time(m.machine_time.p90_secs)}, ${m.machine_time.issues} issues`),
        },
        {
          title: t("中断与环境失败", "Interrupted, environment"),
          value: m.queue_attempts ? `${m.queue_attempts.interrupted} / ${m.queue_attempts.environment}` : none,
          note: m.queue_attempts ? t(`后台任务 ${m.queue_attempts.attempts} 次尝试`, `${m.queue_attempts.attempts} background attempts`) : t("只有后台任务能区分", "only background jobs tell them apart"),
        },
      ]
    : [];
  return (
    <div className="page space-y-5">
      <div className="flex items-center justify-between">
        <h1 className="page-title">{t("度量", "Metrics")}</h1>
        <Segmented
          label={t("时间范围", "Period")}
          value={String(days ?? "all")}
          onChange={(v) => setDays(v === "all" ? null : Number(v))}
          options={[7, 30, 90, null].map((d) => ({ value: String(d ?? "all"), label: d ? t(`${d} 天`, `${d} days`) : t("全部", "All") }))}
        />
      </div>
      {error && <div className="error-box">{error}</div>}
      {!m && !error && <div className="card"><Loading /></div>}
      {m && (
        <p className="text-sm text-muted-foreground">
          {t(`${m.runs} 个 run，${m.issues} 个 issue。`, `${m.runs} runs of ${m.issues} issues.`)}
        </p>
      )}
      <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        {facts.map((f) => (
          <div key={f.title} className="card p-4">
            <div className="text-xs text-muted-foreground">{f.title}</div>
            <div className="text-lg font-semibold">{f.value}</div>
            <div className="text-xs text-muted-foreground">{f.note}</div>
          </div>
        ))}
      </div>
      {m && m.by_check.length > 0 && (
        <section className="card">
          <DataTable
            label={t("每项检查", "By check")}
            rows={m.by_check}
            rowKey={(c) => c.check}
            columns={[
              { id: "check", header: t("检查", "Check"), cell: (c) => <span className="font-mono">{c.check}</span>, sort: (c) => c.check },
              { id: "executions", header: t("执行", "Executed"), cell: (c) => c.executions, sort: (c) => c.executions },
              { id: "failed", header: t("失败", "Failed"), cell: (c) => c.failed, sort: (c) => c.failed },
              { id: "first", header: t("第一次就过", "First pass"), cell: (c) => rate(c.first_pass), sort: (c) => c.first_pass.share ?? -1 },
              { id: "rework", header: t("改后才过", "Rework"), cell: (c) => c.retries.rework, sort: (c) => c.retries.rework },
              { id: "unstable", header: t("不稳定", "Unstable"), cell: (c) => c.retries.unstable, sort: (c) => c.retries.unstable },
              { id: "repeated", header: t("重复", "Repeated"), cell: (c) => (c.repeats.count ? `${c.repeats.count} · ${duration(c.repeats.secs)}` : 0), sort: (c) => c.repeats.count },
              { id: "reused", header: t("沿用", "Reused"), cell: (c) => c.reused, sort: (c) => c.reused },
              { id: "time", header: t("用时", "Time"), cell: (c) => duration(c.run_secs), sort: (c) => c.run_secs },
            ]}
          />
        </section>
      )}
      {m && (
        <div className="grid gap-3 lg:grid-cols-2">
          <section className="card p-4 text-sm">
            <h2 className="mb-1 text-base font-semibold">{t("用时最多的 issue", "Most machine time")}</h2>
            {m.machine_time.most.length === 0 && none}
            {m.machine_time.most.map((i) => (
              <p key={i.issue} className="flex gap-2 py-0.5">
                <span className="w-16 shrink-0 text-right">{duration(i.secs)}</span>
                {issue(i.issue)}
                <span className="min-w-0 truncate">{i.title}</span>
              </p>
            ))}
          </section>
          <section className="card space-y-3 p-4 text-sm">
            <div>
              <h2 className="text-base font-semibold">{t("合并了还没关", "Merged but not closed")}</h2>
              <p className="text-xs text-muted-foreground">
                {m.merged_but_open.why_not ?? t(`按本地的 ${m.merged_but_open.branch}（${m.merged_but_open.as_of?.slice(0, 16)}）`, `by the local ${m.merged_but_open.branch} (${m.merged_but_open.as_of?.slice(0, 16)})`)}
              </p>
              {m.merged_but_open.issues?.length === 0 && t("没有。", "None.")}
              {m.merged_but_open.issues?.map((i) => (
                <p key={i.issue}>
                  {issue(i.issue)} {i.title}
                </p>
              ))}
            </div>
            <div>
              <h2 className="text-base font-semibold">{t("可能漏检", "Perhaps missed")}</h2>
              <p className="text-xs text-muted-foreground">{t("任务交付之后又有缺陷关联到它，要人判断。", "A later bug about a delivered task; for a person to judge.")}</p>
              {m.perhaps_missed.bugs === 0 ? t("没有。", "None.") : t(`${m.perhaps_missed.bugs} 个缺陷：`, `${m.perhaps_missed.bugs} bug(s):`)}
              {m.perhaps_missed.list.map((e) => (
                <p key={`${e.bug}-${e.delivered_by}`}>
                  {issue(e.bug)} ← {issue(e.delivered_by)} · <span className="font-mono text-xs">{e.tasks.join(" ")}</span>
                </p>
              ))}
            </div>
          </section>
        </div>
      )}
      <section className="space-y-2">
        <h2 className="text-lg font-semibold">{t("技能包内容对照", "Packs by content")}</h2>
        <p className="text-sm text-muted-foreground">
          {t(
            `只比同一条流水线、同一类 issue，两边各是一份固定内容，各有至少 ${packs.data?.pack_metrics.enough_runs ?? 5} 个完成的 run。版本号相同而内容不同的分开算。任务难度不同，差值不一定来自版本。`,
            `Only runs of the same pipeline and issue type, each side one fixed content with at least ${packs.data?.pack_metrics.enough_runs ?? 5} completed. Two contents under one version are two. The work differs, so a difference need not come from the version.`
          )}
        </p>
        {packs.error && <div className="error-box">{packs.error}</div>}
        {packs.data?.pack_metrics.kinds.map((k) => (
          <div key={`${k.pipeline}-${k.issue_type}`} className="card overflow-x-auto">
            <h3 className="px-3 pt-3 text-sm font-semibold">
              {k.pipeline} · {k.issue_type}
            </h3>
            <table className="w-full text-left text-sm">
              {heads([t("版本", "Version"), "run", t("第一次就过", "First pass"), t("每 run 返工", "Rework per run"), t("可能漏检", "Perhaps missed"), t("机器时间", "Machine time"), t("历时", "Elapsed")])}
              <tbody className="divide-y divide-border">
                {k.versions.map((v) => (
                  <tr key={v.content.source === "fixed" ? v.content.digest : v.content.source}>
                    <td className="px-3 py-1.5">
                      {v.content.source === "fixed" && (
                        <>
                          <span className="font-mono">{v.pack}</span>{" "}
                          <span className="font-mono text-xs text-muted-foreground" title={v.content.digest}>
                            {v.content.digest.slice(0, 12)}
                          </span>
                        </>
                      )}
                      {v.content.source === "live" && (
                        <>
                          <span className="font-mono">{v.content.name}</span> <span className="text-xs text-muted-foreground">{t("仓库里的内容，随提交变化", "in this repository, changes with its commits")}</span>
                        </>
                      )}
                      {v.content.source === "unrecorded" && <span className="text-muted-foreground">{t("当时没有记录", "not recorded then")}</span>}
                    </td>
                    <td className="px-3 py-1.5">{v.runs}</td>
                    <td className="whitespace-nowrap px-3 py-1.5">{rate(v.first_pass)}</td>
                    <td className="px-3 py-1.5">{v.rework_per_run.toFixed(2)}</td>
                    <td className="px-3 py-1.5">{v.perhaps_missed}</td>
                    <td className="px-3 py-1.5">{time(v.machine_secs)}</td>
                    <td className="px-3 py-1.5">{time(v.elapsed_secs)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {k.changes.map((c) => (
              <p key={`${c.from_digest}-${c.to_digest}`} className="px-3 py-2 text-sm text-muted-foreground">
                <span className="font-mono">
                  {c.from} ({c.from_digest.slice(0, 12)}) → {c.to} ({c.to_digest.slice(0, 12)})
                </span>
                ：
                {c.difference
                  ? t(
                      `第一次就过 ${c.difference.first_pass === null ? none : `${signed(c.difference.first_pass * 100, 0)} 个百分点`}，每 run 返工 ${signed(c.difference.rework_per_run, 2)}，机器时间 ${time(c.difference.machine_secs)}，历时 ${time(c.difference.elapsed_secs)}`,
                      `first pass ${c.difference.first_pass === null ? none : `${signed(c.difference.first_pass * 100, 0)} points`}, rework ${signed(c.difference.rework_per_run, 2)} per run, machine time ${time(c.difference.machine_secs)}, elapsed ${time(c.difference.elapsed_secs)}`
                    )
                  : t("不比：", "no comparison: ") + reasonText(t, c.reason, c.why_not ?? "")}
              </p>
            ))}
          </div>
        ))}
      </section>
    </div>
  );
}
