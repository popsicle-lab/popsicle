import { useState } from "react";
import { AlertTriangle, CheckCircle2, Clock, GitPullRequestArrow, ShieldCheck, Sparkles, Users, HelpCircle } from "lucide-react";
import type { Page } from "../app/router";
import { formatTime, minutesSince } from "../lib/time";
import type { ActivityRow, InboxItem } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { Loading } from "../components/Loading";
import { NextWork, type Next } from "../components/NextWork";
import { StageBar } from "../components/StageBar";
import { useT } from "../i18n/t";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";

interface ActiveRun {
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

interface SessionView {
  id: string;
  label: string;
  owner: string;
  host: string;
  last_seen_at: string;
  claims: { run_id: string; stage: string; expires_at: string }[];
}

interface Props {
  navigate: (p: Page) => void;
  onApprove: (item: InboxItem) => void;
}

const KIND: Record<InboxItem["kind"], { icon: typeof ShieldCheck; tone: string }> = {
  approval: { icon: ShieldCheck, tone: "var(--primary)" },
  gate_failed: { icon: AlertTriangle, tone: "var(--destructive)" },
  rebase_required: { icon: GitPullRequestArrow, tone: "var(--warning)" },
  claim_expired: { icon: Clock, tone: "var(--muted-foreground)" },
  decision: { icon: HelpCircle, tone: "var(--primary)" },
};

/** Home: what needs me, and what every session is doing (PDR-009, T-CU-0023). */
export function Home({ navigate, onApprove }: Props) {
  const t = useT();
  const waiting = useLoad<{ items: InboxItem[] }>("/v1/views/inbox");
  const views = useLoad<{ sessions: SessionView[]; active_runs: ActiveRun[] }>("/v1/views/sessions");
  const feed = useLoad<{ activity: ActivityRow[] }>("/v1/activity?limit=40");
  const next = useLoad<{ next_work: Next }>("/v1/next");
  const [allSessions, setAllSessions] = useState(false);
  const inbox = waiting.data?.items ?? null;
  const active = views.data?.active_runs ?? [];
  const sessions = views.data?.sessions ?? [];
  const activity = feed.data?.activity ?? [];
  const error = waiting.error ?? views.error ?? feed.error ?? next.error;

  const sessionLabel = (id: string) => sessions.find((x) => x.id === id)?.label || (id.length > 12 ? `…${id.slice(-6)}` : id);
  const actionLabel = (a: string) =>
    ({
      "session.start": t("会话开始", "session started"),
      "session.end": t("会话结束", "session ended"),
      "stage.claim": t("认领阶段", "claimed"),
      "stage.release": t("放开阶段", "released"),
    })[a] ?? a.replace(/[._]/g, " ");
  const label = (k: InboxItem["kind"]) =>
    ({
      approval: t("待审批", "Needs approval"),
      gate_failed: t("门禁失败", "Gate failed"),
      rebase_required: t("需要 rebase", "Rebase required"),
      claim_expired: t("认领过期", "Claim expired"),
      decision: t("等你决定", "Needs a decision"),
    })[k];

  const pageOf = (item: InboxItem): Page => (item.kind === "decision" ? { kind: "decisions" } : { kind: "pipeline", runId: item.run_id });

  // A session is not told when its terminal is closed, so they pile up.
  const quiet = (s: SessionView) => minutesSince(s.last_seen_at);
  const lately = sessions.filter((s) => s.claims.length > 0 || quiet(s) < 24 * 60).sort((a, b) => b.last_seen_at.localeCompare(a.last_seen_at));
  const shown = allSessions ? [...sessions].sort((a, b) => b.last_seen_at.localeCompare(a.last_seen_at)) : lately;
  const forgotten = sessions.length - lately.length;

  // One answer is missing: say so once, and show what there is.
  if (error && !inbox && !views.data) return <div className="page"><div className="error-box">{error}</div></div>;

  return (
    <div className="page grid gap-8 xl:grid-cols-[minmax(0,1fr)_20rem]">
      <div className="min-w-0 space-y-8">
        {error && <div className="error-box">{error}</div>}
        <section>
          <div className="mb-3 flex items-baseline justify-between">
            <h1 className="page-title">{t("待我处理", "Needs you")}</h1>
            {inbox && <span className="text-xs text-muted-foreground">{inbox.length}</span>}
          </div>
          {inbox === null ? (
            <div className="card"><Loading rows={2} /></div>
          ) : inbox.length === 0 ? (
            <div className="card flex items-center gap-3 px-5 py-6">
              <CheckCircle2 className="h-5 w-5 text-success" />
              <div>
                <div className="text-base font-medium">{t("没有等你处理的事", "Nothing waiting on you")}</div>
                <div className="text-xs text-muted-foreground">
                  {t("审批、门禁失败、需要 rebase、认领过期会出现在这里。", "Approvals, failed gates, rebases and expired claims show up here.")}
                </div>
              </div>
            </div>
          ) : (
            <div className="card divide-y divide-border">
              {inbox.map((item) => {
                const { icon: Icon, tone } = KIND[item.kind];
                return (
                  <div key={`${item.kind}-${item.run_id}-${item.stage}-${item.detail}`} className="flex items-center gap-3 px-4 py-3">
                    <Icon className="h-4 w-4 shrink-0" style={{ color: tone }} />
                    <button type="button" className="min-w-0 flex-1 text-left" onClick={() => navigate(pageOf(item))}>
                      <div className="flex items-center gap-2 text-xs">
                        <span className="font-medium" style={{ color: tone }}>{label(item.kind)}</span>
                        <span className="text-muted-foreground">·</span>
                        <span className="font-mono text-muted-foreground">{item.issue_key}</span>
                        <span className="text-muted-foreground">·</span>
                        <span className="text-muted-foreground">{item.stage}</span>
                      </div>
                      <div className="truncate text-sm font-medium">{item.title}</div>
                      {item.kind !== "approval" && item.detail && (
                        <div className="truncate font-mono text-xs text-muted-foreground">{item.detail}</div>
                      )}
                    </button>
                    {item.kind === "approval" ? (
                      <Button type="button" size="sm" className="shrink-0" onClick={() => onApprove(item)}>
                        {t("审批", "Approve")}
                      </Button>
                    ) : (
                      <Button type="button" variant="outline" size="sm" className="shrink-0" onClick={() => navigate(pageOf(item))}>
                        {t("查看", "Open")}
                      </Button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section>
          <h2 className="section-title">{t("进行中", "In progress")}</h2>
          {!views.data ? (
            <div className="card"><Loading rows={2} /></div>
          ) : active.length === 0 ? (
            <div className="card empty">{t("没有进行中的 run", "No runs in progress")}</div>
          ) : (
            <div className="grid gap-3 lg:grid-cols-2">
              {active.map((r) => (
                <button key={r.run_id} type="button" onClick={() => navigate({ kind: "pipeline", runId: r.run_id })} className="card card-interactive p-4 text-left">
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    <span className="font-mono text-primary">{r.issue_key}</span>
                    <span>{r.product}</span>
                    <Badge variant="outline" className="ml-auto">{r.pipeline}</Badge>
                  </div>
                  <div className="mt-1 truncate text-base font-medium">{r.title}</div>
                  <div className="mt-3 flex items-center justify-between text-xs text-muted-foreground">
                    <span>
                      {r.stage}
                      {r.claimed_by && (
                        <span className="ml-2 inline-flex items-center gap-1 text-muted-foreground">
                          <Users className="h-3 w-3" /> <span title={r.claimed_by}>{r.claimed_by.replace(/ \([0-9A-Z]{26}\)$/, "")}</span>
                        </span>
                      )}
                    </span>
                    <span className="tabular-nums">{r.stage_index + 1}/{r.total_stages}</span>
                  </div>
                  <StageBar index={r.stage_index} total={r.total_stages} className="mt-1.5" />
                  {r.last_note && <div className="note mt-3 line-clamp-2">{r.last_note}</div>}
                </button>
              ))}
            </div>
          )}
        </section>

        <section>
          <h2 className="section-title">{t("接下来做什么", "What to do next")}</h2>
          <div className="card px-4 py-2.5">
            {next.data ? <NextWork work={next.data.next_work} few={3} navigate={navigate} /> : <Loading rows={3} />}
          </div>
        </section>
      </div>

      <aside className="space-y-8">
        <section>
          <h2 className="section-title">{t("会话", "Sessions")}</h2>
          <div className="card divide-y divide-border">
            {!views.data && <Loading rows={3} />}
            {views.data && shown.length === 0 && <div className="empty">{t("最近没有会话", "No recent sessions")}</div>}
            {shown.map((s) => (
              <div key={s.id} className="px-3.5 py-2.5">
                <div className="flex items-center gap-2">
                  <span className={quiet(s) < 10 ? "live-dot" : "live-dot live-dot-quiet"} title={quiet(s) < 10 ? t("正在工作", "at work") : t("有一阵没有动静", "quiet for a while")} />
                  <span className="truncate text-sm font-medium">{s.label || s.id.slice(-8)}</span>
                  <span className="ml-auto shrink-0 whitespace-nowrap text-xs text-muted-foreground">{formatTime(s.last_seen_at)}</span>
                </div>
                {s.claims.map((c) => (
                  <div key={`${c.run_id}-${c.stage}`} className="mt-1 truncate pl-4 text-xs text-muted-foreground">
                    {c.stage} · {t("至", "until")} {formatTime(c.expires_at)}
                  </div>
                ))}
                <div className="truncate pl-4 text-xs text-muted-foreground">{s.host}</div>
              </div>
            ))}
            {(forgotten > 0 || allSessions) && (
              <Button type="button" variant="ghost" size="sm" className="w-full" onClick={() => setAllSessions(!allSessions)}>
                {allSessions ? t("只看最近的", "Only recent ones") : t(`另有 ${forgotten} 个一天以上没动静`, `${forgotten} more, quiet for over a day`)}
              </Button>
            )}
          </div>
        </section>
        <section>
          <h2 className="section-title flex items-center gap-1.5">
            <Sparkles className="h-3.5 w-3.5" /> {t("动态", "Activity")}
          </h2>
          <ol className="ml-1 border-l [&>li]:relative [&>li]:pb-2.5 [&>li]:pl-3.5 [&>li]:before:absolute [&>li]:before:top-2 [&>li]:before:-left-[3.5px] [&>li]:before:size-1.5 [&>li]:before:rounded-full [&>li]:before:bg-input">
            {!feed.data && <Loading rows={5} />}
            {feed.data && activity.length === 0 && <li className="empty">{t("还没有动态", "Nothing yet")}</li>}
            {activity.map((a) => (
              <li key={a.id}>
                <button
                  type="button"
                  disabled={!a.run_id}
                  onClick={() => a.run_id && navigate({ kind: "pipeline", runId: a.run_id })}
                  className="w-full text-left"
                >
                  <div className="text-sm">
                    <span className="font-medium">{actionLabel(a.action)}</span>
                    {a.stage && <span className="text-muted-foreground"> · {a.stage}</span>}
                  </div>
                  <div className="text-xs text-muted-foreground">
                    {a.issue_key && <span className="font-mono">{a.issue_key} · </span>}
                    {a.actor && <span title={a.actor}>{sessionLabel(a.actor)} · </span>}
                    {formatTime(a.at)}
                  </div>
                </button>
              </li>
            ))}
          </ol>
        </section>
      </aside>
    </div>
  );
}
