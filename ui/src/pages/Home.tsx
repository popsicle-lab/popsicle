import { useState, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, Clock, GitPullRequestArrow, HelpCircle, ShieldCheck } from "lucide-react";
import type { Navigate, Page } from "../app/router";
import { Loading } from "../components/Loading";
import { Meter } from "../components/Meter";
import { NextWork, type Next } from "../components/NextWork";
import { StageBar } from "../components/StageBar";
import { StatusDot } from "../components/StatusBadge";
import type { ActivityRow, InboxItem } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { lastAnswer } from "../lib/api";
import { needsSomebody, standingWords, type Job, type Machine } from "../lib/machines";
import { formatTime, minutesSince } from "../lib/time";
import { useWork, who, type SessionView, type WorkView } from "../lib/work";
import { reasonText } from "../lib/reason";
import { Badge, type BadgeVariant } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

interface Props {
  navigate: Navigate;
  onApprove: (item: InboxItem) => void;
}

const KIND: Record<InboxItem["kind"], { icon: typeof ShieldCheck; tone: string }> = {
  approval: { icon: ShieldCheck, tone: "text-primary" },
  gate_failed: { icon: AlertTriangle, tone: "text-destructive" },
  rebase_required: { icon: GitPullRequestArrow, tone: "text-warning" },
  claim_expired: { icon: Clock, tone: "text-muted-foreground" },
  decision: { icon: HelpCircle, tone: "text-primary" },
};

/** What needs me, what is under way, what comes next; beside it how the machines and the main line are (PDR-031). */
export function Home({ navigate, onApprove }: Props) {
  const t = useT();
  const waiting = useLoad<{ items: InboxItem[] }>("/v1/views/inbox");
  const work = useWork();
  const next = useLoad<{ next_work: Next }>("/v1/next");
  const inbox = waiting.data?.items;
  const active = work.data?.active_runs ?? [];
  const errors = [...new Set([waiting.error, work.error, next.error].filter(Boolean))];
  const label = (k: InboxItem["kind"]) =>
    ({
      approval: t("待审批", "Needs approval"),
      gate_failed: t("门禁失败", "Gate failed"),
      rebase_required: t("需要 rebase", "Rebase required"),
      claim_expired: t("认领过期", "Claim expired"),
      decision: t("等你决定", "Needs a decision"),
    })[k];
  const pageOf = (item: InboxItem): Page => (item.kind === "decision" ? { kind: "decisions" } : { kind: "pipeline", runId: item.run_id });
  return (
    <div className="page grid gap-x-8 gap-y-8 lg:grid-cols-[minmax(0,1fr)_19rem]">
      <div className="min-w-0 space-y-8">
        {errors.map((e) => (
          <div key={e} className="error-box">
            {e}
          </div>
        ))}
        <section>
          <h1 className="page-title mb-3">{t("待我处理", "Needs you")}</h1>
          {!inbox && !waiting.error && (
            <div className="card">
              <Loading rows={2} />
            </div>
          )}
          {inbox?.length === 0 && (
            <p className="flex items-center gap-2 text-sm text-muted-foreground">
              <CheckCircle2 aria-hidden className="size-4 text-success" /> {t("没有等你处理的事。", "Nothing waits for you.")}
            </p>
          )}
          {!!inbox?.length && (
            <ul className="card divide-y">
              {inbox.map((item) => {
                const { icon: Icon, tone } = KIND[item.kind];
                return (
                  <li key={`${item.kind}-${item.run_id}-${item.stage}-${item.detail}`} className="flex items-center gap-3 px-4 py-3">
                    <Icon aria-hidden className={`size-4 shrink-0 ${tone}`} />
                    <button type="button" className="min-w-0 flex-1 text-left" onClick={() => navigate(pageOf(item))}>
                      <span className="block truncate text-base font-medium">{item.title}</span>
                      <span className="flex flex-wrap gap-x-2 text-xs text-muted-foreground">
                        <span className={tone}>{label(item.kind)}</span>
                        <span className="font-mono">{item.issue_key}</span>
                        <span>{item.stage}</span>
                        {item.kind === "gate_failed" || item.kind === "rebase_required" ? <span className="max-w-full truncate font-mono">{item.detail}</span> : null}
                      </span>
                    </button>
                    {item.kind === "approval" ? (
                      <Button size="sm" onClick={() => onApprove(item)}>
                        {t("审批", "Approve")}
                      </Button>
                    ) : (
                      <Button variant="outline" size="sm" onClick={() => navigate(pageOf(item))}>
                        {item.kind === "decision" ? t("去决定", "Decide") : t("查看", "Open")}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <section>
          <Head title={t("进行中", "Under way")} more={t("全部 issue", "All issues")} go={() => navigate({ kind: "issues", view: "board" })} />
          <div className="card divide-y">
            {!work.data && !work.error && <Loading rows={3} />}
            {work.data && active.length === 0 && <p className="empty">{t("没有进行中的工作。", "Nothing is under way.")}</p>}
            {active.map((r) => (
              <button key={r.run_id} type="button" className="row-interactive block w-full space-y-1.5 px-4 py-3 text-left" onClick={() => navigate({ kind: "pipeline", runId: r.run_id })}>
                <span className="flex items-baseline gap-3">
                  <span className="min-w-0 flex-1 truncate text-base font-medium">{r.title}</span>
                  <span className="shrink-0 font-mono text-xs text-muted-foreground">{r.issue_key}</span>
                </span>
                <span className="flex items-center gap-3 text-xs text-muted-foreground">
                  <StageBar index={r.stage_index} total={r.total_stages} className="w-32 shrink-0" />
                  <span className="shrink-0">
                    {r.stage} {r.stage_index + 1}/{r.total_stages}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{r.last_note}</span>
                  {r.claimed_by && <span className="max-w-32 shrink-0 truncate">{who(r.claimed_by)}</span>}
                </span>
              </button>
            ))}
          </div>
        </section>

        <section>
          <h2 className="section-title">{t("接下来做什么", "What to do next")}</h2>
          <div className="card px-4 py-2">{next.data ? <NextWork work={next.data.next_work} few={3} navigate={navigate} /> : !next.error && <Loading rows={3} />}</div>
        </section>

        {!!work.data?.recently_closed.length && (
          <section>
            <h2 className="section-title">{t("最近完成", "Done lately")}</h2>
            <ul className="card divide-y">
              {work.data.recently_closed.slice(0, 5).map((c) => (
                <li key={c.key}>
                  <button type="button" className="row-interactive block w-full px-4 py-2.5 text-left" onClick={() => navigate({ kind: "issues", selectedKey: c.key })}>
                    <span className="flex items-baseline gap-3 text-sm">
                      <span className="min-w-0 flex-1 truncate">{c.title}</span>
                      <span className="shrink-0 font-mono text-xs text-muted-foreground">{c.key}</span>
                    </span>
                    {c.conclusion && !c.conclusion.startsWith("|") && <span className="line-clamp-1 text-xs text-muted-foreground">{c.conclusion}</span>}
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>

      <aside className="min-w-0 space-y-7">
        <MachinesNow navigate={navigate} />
        <MainlineNow navigate={navigate} />
        {work.data && <LastAcceptance work={work.data} navigate={navigate} />}
        <Sessions sessions={work.data?.sessions} />
        <Activity sessions={work.data?.sessions ?? []} navigate={navigate} />
      </aside>
    </div>
  );
}

function Head({ title, more, go }: { title: ReactNode; more: string; go: () => void }) {
  return (
    <div className="mb-2 flex items-baseline justify-between gap-2">
      <h2 className="section-title mb-0">{title}</h2>
      <button type="button" className="text-xs text-primary hover:underline" onClick={go}>
        {more}
      </button>
    </div>
  );
}

function MachinesNow({ navigate }: { navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ machines: Machine[] }>("/v1/machines", 15000);
  const queue = useLoad<{ jobs: Job[] }>("/v1/queue?limit=1", 15000);
  const list = data?.machines.filter((m) => m.acceptance.state !== "retired") ?? [];
  const slots = list.reduce((n, m) => n + m.capacity.slots, 0);
  const used = list.reduce((n, m) => n + m.capacity.slots_used, 0);
  const queued = queue.data?.jobs.filter((j) => j.state === "queued").length ?? 0;
  return (
    <section>
      <Head title={t("构建机", "Build machines")} more={t("查看", "Open")} go={() => navigate({ kind: "machines" })} />
      <div className="card space-y-2 p-3.5 text-sm">
        {error && <p className="text-destructive">{error}</p>}
        {!data && !error && <Loading rows={2} />}
        {data && list.length === 0 && (
          <p className="text-muted-foreground">
            {t("还没有登记机器：", "None is registered: ")}
            <code className="text-xs">popsicle machine register</code>
          </p>
        )}
        {list.length > 0 && (
          <>
            <p className="flex items-center gap-3">
              <Meter share={used / slots} label={t(`名额用了 ${used} 个，共 ${slots} 个`, `${used} of ${slots} slots in use`)} className="flex-1" />
              <span className="tabular-nums">{t(`名额 ${used}/${slots}`, `${used}/${slots} slots`)}</span>
            </p>
            {queued > 0 && (
              <button type="button" className="text-primary hover:underline" onClick={() => navigate({ kind: "machines", tab: "queue", state: "queued" })}>
                {t(`${queued} 个检查在排队`, `${queued} check(s) queued`)}
              </button>
            )}
            {list.filter(needsSomebody).map((m) => {
              const [words, tone] = standingWords(t, m);
              return (
                <button key={m.id} type="button" className="flex w-full items-center gap-2 text-left hover:text-primary" onClick={() => navigate({ kind: "machines", machine: m.id })}>
                  <span className="min-w-0 flex-1 truncate">{m.name}</span>
                  <Badge variant={tone}>{words}</Badge>
                </button>
              );
            })}
          </>
        )}
      </div>
    </section>
  );
}

interface MainlineView {
  branch: string;
  asked_at: string;
  health: { check: string; state: "passed" | "failed" | "unknown" }[];
}

/** GitHub is asked only when somebody wants to know; until then the last answer, with its time. */
function MainlineNow({ navigate }: { navigate: Navigate }) {
  const t = useT();
  const [asked, setAsked] = useState(false);
  const { data, error, reload } = useLoad<{ mainline: MainlineView }>(asked ? "/v1/mainline" : null, undefined, true);
  const m = (data ?? lastAnswer<{ mainline: MainlineView }>("/v1/mainline"))?.mainline;
  const look = { passed: ["success", t("通过", "passed")], failed: ["danger", t("失败", "failed")], unknown: ["neutral", t("没有结果", "no result")] } as const;
  const busy = asked && !data && !error;
  return (
    <section>
      <Head title={t("主干", "Main line")} more={t("查看", "Open")} go={() => navigate({ kind: "mainline" })} />
      <div className="card space-y-2 p-3.5 text-sm">
        {error && <p className="text-destructive">{error.split("\n")[0]}</p>}
        {m?.health.map((h) => (
          <p key={h.check} className="flex items-center gap-2">
            <span className="min-w-0 flex-1 truncate">{h.check}</span>
            <Badge variant={look[h.state][0]}>{look[h.state][1]}</Badge>
          </p>
        ))}
        {m?.health.length === 0 && <p className="text-muted-foreground">{t("还没有检查跑过。", "Nothing has checked it.")}</p>}
        <p className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
          {m ? t(`问于 ${formatTime(m.asked_at)}`, `asked ${formatTime(m.asked_at)}`) : t("这次打开后还没问过 GitHub", "GitHub was not asked yet")}
          <Button variant="outline" size="xs" disabled={busy} onClick={() => (asked ? reload() : setAsked(true))}>
            {busy ? t("正在问…", "Asking…") : t("问一次", "Ask")}
          </Button>
        </p>
      </div>
    </section>
  );
}

function LastAcceptance({ work, navigate }: { work: WorkView; navigate: Navigate }) {
  const t = useT();
  const a = work.acceptance;
  if (!a) return null;
  const passed = a.status === "passed";
  const old = a.misfits.length > 0;
  const [look, words] = ((): [BadgeVariant, string] => {
    if (!passed) return ["danger", old ? t("上次没过", "did not pass then") : t("没过", "not passed")];
    if (old) return ["neutral", t("曾经通过", "passed before")];
    return a.unproven ? ["warning", t("按策略放行", "let through by policy")] : ["success", t("通过", "passed")];
  })();
  return (
    <section>
      <h2 className="section-title">{t("最近一次验收", "Last acceptance")}</h2>
      <button type="button" className="card row-interactive block w-full space-y-1 p-3.5 text-left text-sm" onClick={() => navigate(a.run_id === a.issue_key ? { kind: "topics", topic: a.run_id } : { kind: "pipeline", runId: a.run_id })}>
        <span className="flex items-center gap-2">
          <span className="flex-1 font-mono text-xs">{a.issue_key}</span>
          <Badge variant={look}>{words}</Badge>
        </span>
        {old && <span className="block text-xs text-muted-foreground">{t("不适用于现在：", "Not about what is there now: ")}{a.misfits.map((m) => reasonText(t, m, m.code)).join(t("；", "; "))}</span>}
        {passed && !!a.unproven && <span className="block text-xs text-warning">{t(`${a.unproven} 条子句没有证明`, `${a.unproven} clause(s) not proven`)}</span>}
        <span className="line-clamp-3 text-xs text-muted-foreground">{a.detail}</span>
      </button>
    </section>
  );
}

function Sessions({ sessions }: { sessions?: SessionView[] }) {
  const t = useT();
  const [all, setAll] = useState(false);
  const latest = [...(sessions ?? [])].sort((a, b) => b.last_seen_at.localeCompare(a.last_seen_at));
  // A session is not told when its terminal is closed, so they pile up.
  const lately = latest.filter((s) => s.claims.length > 0 || minutesSince(s.last_seen_at) < 24 * 60);
  const shown = all ? latest : lately;
  return (
    <section>
      <h2 className="section-title">{t("会话", "Sessions")}</h2>
      <div className="card divide-y text-sm">
        {!sessions && <Loading rows={2} />}
        {sessions && shown.length === 0 && <p className="empty">{t("最近没有会话", "No recent sessions")}</p>}
        {shown.map((s) => (
          <div key={s.id} className="px-3.5 py-2">
            <p className="flex items-center gap-2">
              <StatusDot status={minutesSince(s.last_seen_at) < 15 ? "done" : "open"} />
              <span className="min-w-0 flex-1 truncate">{s.label || s.id.slice(-8)}</span>
              <span className="text-xs text-muted-foreground">{formatTime(s.last_seen_at)}</span>
            </p>
            {s.claims.map((c) => (
              <p key={`${c.run_id}-${c.stage}`} className="truncate pl-4 text-xs text-muted-foreground">
                {c.stage} · {t("认领至 ", "until ")}
                {formatTime(c.expires_at)}
              </p>
            ))}
          </div>
        ))}
        {(latest.length > lately.length || all) && (
          <Button variant="ghost" size="sm" className="w-full" onClick={() => setAll(!all)}>
            {all ? t("只看最近的", "Only recent ones") : t(`另有 ${latest.length - lately.length} 个一天以上没动静`, `${latest.length - lately.length} more, quiet for over a day`)}
          </Button>
        )}
      </div>
    </section>
  );
}

function Activity({ sessions, navigate }: { sessions: SessionView[]; navigate: Navigate }) {
  const t = useT();
  const { data } = useLoad<{ activity: ActivityRow[] }>("/v1/activity?limit=40");
  const [all, setAll] = useState(false);
  const rows = data?.activity ?? [];
  const sessionLabel = (id: string) => sessions.find((x) => x.id === id)?.label || (id.length > 12 ? `…${id.slice(-6)}` : id);
  const words: Record<string, string> = {
    "session.start": t("会话开始", "session started"),
    "session.end": t("会话结束", "session ended"),
    "stage.claim": t("认领阶段", "claimed"),
    "stage.release": t("放开阶段", "released"),
    "stage.complete": t("完成阶段", "completed"),
    "issue.create": t("新建 issue", "issue created"),
    "issue.start": t("开始", "started"),
    "issue.close": t("关闭", "closed"),
  };
  if (rows.length === 0) return null;
  return (
    <section>
      <h2 className="section-title">{t("动态", "Activity")}</h2>
      <ol className="space-y-2.5 border-l pl-3.5 text-sm">
        {(all ? rows : rows.slice(0, 8)).map((a) => (
          <li key={a.id}>
            <button type="button" disabled={!a.run_id} className="w-full text-left enabled:hover:text-primary" onClick={() => a.run_id && navigate({ kind: "pipeline", runId: a.run_id })}>
              <span className="block">
                {words[a.action] ?? a.action.replace(/[._]/g, " ")}
                {a.stage && <span className="text-muted-foreground"> · {a.stage}</span>}
              </span>
              <span className="block truncate text-xs text-muted-foreground">
                {a.issue_key && <span className="font-mono">{a.issue_key} · </span>}
                {a.actor && `${sessionLabel(a.actor)} · `}
                {formatTime(a.at)}
              </span>
            </button>
          </li>
        ))}
      </ol>
      {rows.length > 8 && (
        <Button variant="ghost" size="sm" onClick={() => setAll(!all)}>
          {all ? t("收起", "Show fewer") : t(`再看 ${rows.length - 8} 条`, `${rows.length - 8} more`)}
        </Button>
      )}
    </section>
  );
}
