import { useState } from "react";
import type { Page } from "../app/router";
import { useAction, useLoad } from "../hooks/useLoad";
import { Loading } from "../components/Loading";
import { NextWork, type Next } from "../components/NextWork";
import { reasonText, type Reason } from "../lib/reason";
import { AddIssue, NewTopic } from "../components/TopicForms";
import { useT } from "../i18n/t";

interface Topic {
  id: string;
  title: string;
  description: string;
  closed: boolean;
  branch: string;
  place: { machine_name: string; path: string } | null;
  members: { issue: string; title: string; product: string; state: string; stage: string | null; run_id: string | null; alone: boolean; returned: string[]; depends_on: string[] }[];
  ready_to_verify: boolean;
  waits_for: { issue: string; why: string; reason?: Reason }[];
  last_verification?: { status: string; commit: string | null; at: string; detail: string } | null;
  pull_request?: { state: string; url: string | null };
}

const STATE: Record<string, [string, string, string]> = {
  open: ["未开始", "open", "badge badge-neutral"],
  in_progress: ["进行中", "in progress", "badge badge-accent"],
  awaiting: ["待合验", "awaiting", "badge badge-warning"],
  returned: ["退回", "sent back", "badge badge-danger"],
  completed: ["阶段已完成", "stages done", "badge badge-success"],
  closed: ["已关闭", "closed", "badge badge-success"],
};

/** What can be done now, who waits for whom, and how far each topic is. */
export function Topics({ selected, navigate }: { selected?: string; navigate: (p: Page) => void }) {
  const t = useT();
  const { data: next, error: nextError } = useLoad<{ next_work: Next }>("/v1/next");
  const { data, error, reload } = useLoad<{ topics: Topic[] }>("/v1/topics");
  const work = next?.next_work;
  const issue = (key: string) => (
    <button type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: key })}>
      {key}
    </button>
  );
  return (
    <div className="page space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="page-title">{t("议题", "Topics")}</h1>
        <NewTopic key={data?.topics.length} done={reload} />
      </div>
      <section className="card p-4">
        <h2 className="mb-1 text-[14px] font-semibold">{t("下一步", "Next")}</h2>
        {nextError && <div className="error-box">{nextError}</div>}
        {!work && !nextError && <Loading />}
        {work && <NextWork work={work} few={5} navigate={navigate} />}
      </section>
      {error && <div className="error-box">{error}</div>}
      {!data && !error && <div className="card"><Loading /></div>}
      {data?.topics.length === 0 && (
        <div className="card empty">
          {t("还没有议题。几个 issue 要一起交付时，新建一个。", "No topics yet. Create one to deliver several issues together.")}
        </div>
      )}
      {data?.topics
        .slice()
        .sort((a, b) => Number(a.closed) - Number(b.closed))
        .map((topic) => <TopicCard key={topic.id} topic={topic} open={topic.id === selected} navigate={navigate} issue={issue} />)}
    </div>
  );
}

interface WrapupView {
  finished: boolean;
  items: { what: string; answer: "good" | "bad" | "unknown"; detail: string }[];
  self_answered: string[];
}

const WHAT: Record<string, [string, string]> = {
  stages: ["阶段都完成", "stages"],
  committed: ["没有未提交的改动", "committed"],
  pushed: ["提交都已推送", "pushed"],
  merged: ["PR 已合并", "merged"],
  permission: ["有合并权限", "permission"],
  decided: ["没有未决定的问题", "decided"],
  reviewed: ["独立复查", "reviewed"],
};

/** Asked on demand: it looks at directories and at GitHub. */
function Wrapup({ target }: { target: string }) {
  const t = useT();
  const [asked, setAsked] = useState(false);
  const { data, error } = useLoad<{ wrapup: WrapupView }>(asked ? `/v1/wrapup/${encodeURIComponent(target)}` : null, undefined, true);
  if (!asked) {
    return (
      <button type="button" className="btn btn-secondary" onClick={() => setAsked(true)}>
        {t("收尾核对", "Is it finished?")}
      </button>
    );
  }
  const w = data?.wrapup;
  const word = { good: t("好", "good"), bad: t("没好", "not yet"), unknown: t("不知道", "unknown") };
  const look = { good: "badge badge-success", bad: "badge badge-danger", unknown: "badge badge-warning" };
  return (
    <div className="space-y-1">
      {error && <div className="error-box">{error}</div>}
      {!w && !error && <Loading rows={3} />}
      {w && <p className="font-medium">{w.finished ? t("真的结束了。", "It is finished.") : t("还没有结束：", "It is not finished:")}</p>}
      {w?.items.map((i) => (
        <p key={i.what} className="flex flex-wrap items-center gap-2">
          <span className={look[i.answer]}>{word[i.answer]}</span>
          {t(...(WHAT[i.what] ?? [i.what, i.what]))}
          <span className="break-all text-[12px] text-[var(--text-muted)]">{i.detail}</span>
        </p>
      ))}
      {w?.self_answered.map((d) => (
        <p key={d} className="text-[var(--accent-yellow)]">
          {t("自问自答，请人看一眼：", "Answered by the session that asked: ")}
          {d}
        </p>
      ))}
    </div>
  );
}

function TopicCard({ topic, open, navigate, issue }: { topic: Topic; open: boolean; navigate: (p: Page) => void; issue: (key: string) => React.ReactNode }) {
  const t = useT();
  // The pull request is asked of the hosting service: only for the open card.
  const { data, reload } = useLoad<{ topic: Topic }>(open ? `/v1/topics/${encodeURIComponent(topic.id)}` : null);
  const { act, busy, failure } = useAction(reload);
  const detail = data?.topic;
  const pr = detail?.pull_request;
  return (
    <section className="card p-4">
      <button type="button" className="flex w-full items-center gap-2 text-left" aria-expanded={open} onClick={() => navigate({ kind: "topics", topic: open ? undefined : topic.id })}>
        <span className="font-mono text-[12px] text-[var(--text-muted)]">{topic.id}</span>
        <span className="min-w-0 flex-1 text-[14px] font-semibold">{topic.title}</span>
        {topic.closed ? <span className="badge badge-success">{t("已关闭", "closed")}</span> : topic.ready_to_verify && <span className="badge badge-warning">{t("可以合验", "ready to verify")}</span>}
      </button>
      {topic.description && <p className="text-[12.5px] text-[var(--text-secondary)]">{topic.description}</p>}
      <p className="mt-1 break-all text-[12px] text-[var(--text-muted)]">
        {topic.place ? (
          <>
            {topic.place.machine_name} · {topic.place.path} · <span className="font-mono">{topic.branch}</span>
          </>
        ) : (
          t("还没有开始，目录在第一个成员开始时建立", "not started; the first member creates the directory")
        )}
      </p>
      <div className="mt-2 divide-y divide-[var(--border)]">
        {topic.members.map((m) => {
          const state = STATE[m.state] ?? [m.state, m.state, "badge badge-neutral"];
          return (
            <div key={m.issue} className="py-1.5 text-[13px]">
              <div className="flex flex-wrap items-center gap-2">
                <span className={state[2]}>{t(state[0], state[1])}</span>
                {issue(m.issue)}
                <span className="min-w-0 flex-1 truncate">{m.title}</span>
                {m.stage && <span className="text-[12px] text-[var(--text-muted)]">{m.stage}</span>}
                {m.alone && <span className="badge">{t("先单验", "alone first")}</span>}
                {m.depends_on.length > 0 && <span className="text-[12px] text-[var(--text-muted)]">{t(`在 ${m.depends_on.join("、")} 之后`, `after ${m.depends_on.join(", ")}`)}</span>}
              </div>
              {m.returned.map((why) => (
                <p key={why} className="break-all text-[12px] text-[var(--accent-red)]">
                  {why}
                </p>
              ))}
            </div>
          );
        })}
      </div>
      {open && detail && (
        <div className="mt-3 space-y-2 border-t border-[var(--border)] pt-3 text-[12.5px]">
          <p>
            {t("合验：", "Joint acceptance: ")}
            {detail.last_verification ? (
              <>
                <span className={detail.last_verification.status === "passed" ? "text-[var(--accent-green)]" : "text-[var(--accent-red)]"}>{detail.last_verification.status}</span> · <span className="font-mono">{detail.last_verification.commit?.slice(0, 10)}</span>
              </>
            ) : (
              t("还没有", "none yet")
            )}
          </p>
          <p>
            PR：
            {pr?.url ? (
              <a className="underline" href={pr.url} target="_blank" rel="noreferrer">
                {pr.state}
              </a>
            ) : pr?.state === "none" ? (
              t("还没有", "none yet")
            ) : (
              t("未知（问不到托管服务）", "unknown (the hosting service could not be asked)")
            )}
          </p>
          {!topic.closed && (
            <>
              <AddIssue topic={topic.id} done={reload} />
              {detail.waits_for.map((w) => (
                <p key={w.issue} className="text-[var(--text-muted)]">
                  {t("还差 ", "still to come: ")}
                  {w.issue}{t("：", ": ")}
                  {reasonText(t, w.reason, w.why)}
                </p>
              ))}
              <button type="button" className="btn btn-primary" disabled={busy || !detail.ready_to_verify} onClick={() => void act("POST", `/v1/topics/${encodeURIComponent(topic.id)}/verify`, {})}>
                {busy ? t("合验中…", "Verifying…") : t("合验一次", "Verify once")}
              </button>
              {failure && <div className="error-box">{failure}</div>}
            </>
          )}
          <Wrapup target={topic.id} />
        </div>
      )}
    </section>
  );
}
