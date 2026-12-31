import type { Page } from "../app/router";
import { useLoad } from "../hooks/useLoad";
import { lastAnswer } from "../lib/api";
import { useT } from "../i18n/t";
import { formatTime } from "../lib/time";

type State = "passed" | "failed" | "unknown";

interface Step {
  commit: string;
  title: string;
  at: string;
  pull_request: number | null;
}

interface Health {
  check: string;
  state: State;
  as_of: string | null;
  last_good: string | null;
  first_bad: string | null;
  between: Step[];
  blamed: string | null;
}

interface Open {
  number: number;
  title: string;
  url: string;
  issues: string[];
  can_merge: boolean;
  obstacles: string[];
}

interface MainlineView {
  repository: string;
  branch: string;
  asked_at: string;
  health: Health[];
  steps: Step[];
  open: Open[];
}

const LOOK: Record<State, [string, string, string]> = {
  passed: ["通过", "passed", "badge badge-success"],
  failed: ["失败", "failed", "badge badge-danger"],
  unknown: ["还没有结果", "no result", "badge badge-neutral"],
};

const short = (sha: string | null) => sha?.slice(0, 10) ?? "—";

/** Is the default branch healthy, since when not, and what can be merged. */
export function Mainline({ navigate }: { navigate: (p: Page) => void }) {
  const t = useT();
  const asked = useLoad<{ mainline: MainlineView }>("/v1/mainline", undefined, true);
  const { error, reload } = asked;
  // GitHub takes seconds to answer; until then the last one, which says when it was asked.
  const data = asked.data ?? lastAnswer<{ mainline: MainlineView }>("/v1/mainline");
  const m = data?.mainline;
  const link = (step: Step) => (
    <span>
      <span className="font-mono text-[12px]">{short(step.commit)}</span>{" "}
      {step.pull_request && m ? (
        <a className="underline" href={`https://github.com/${m.repository}/pull/${step.pull_request}`} target="_blank" rel="noreferrer">
          #{step.pull_request}
        </a>
      ) : null}{" "}
      {step.title}
    </span>
  );
  return (
    <div className="page space-y-5">
      <div className="flex items-center justify-between">
        <div>
          <h1 className="page-title">{t("主干", "Mainline")}</h1>
          {m && (
            <p className="text-[12px] text-[var(--text-muted)]">
              {m.repository} · {m.branch} · {t("问于 ", "asked ")}
              {formatTime(m.asked_at)}
            </p>
          )}
        </div>
        <button type="button" className="btn btn-secondary" onClick={reload}>
          {t("重新查询", "Ask again")}
        </button>
      </div>
      {error && <div className="error-box">{error}</div>}
      {!m && !error && <div className="card empty">{t("正在问 GitHub…", "Asking GitHub…")}</div>}
      {m && (
        <section className="card divide-y divide-[var(--border)]">
          {m.health.length === 0 && <div className="empty">{t("还没有检查跑过。", "Nothing has checked it.")}</div>}
          {m.health.map((h) => {
            const look = LOOK[h.state];
            return (
              <div key={h.check} className="px-4 py-2.5 text-[13px]">
                <div className="flex flex-wrap items-center gap-2">
                  <span className={look[2]}>{t(look[0], look[1])}</span>
                  <span className="font-medium">{h.check}</span>
                  {h.as_of && (
                    <span className="text-[12px] text-[var(--text-muted)]">
                      {t("结论来自 ", "as of ")}
                      <span className="font-mono">{short(h.as_of)}</span>
                    </span>
                  )}
                </div>
                {h.state === "failed" && (
                  <div className="mt-1 text-[12.5px] text-[var(--text-secondary)]">
                    <p>
                      {h.last_good
                        ? t(`最后通过 ${short(h.last_good)}，从 ${short(h.first_bad)} 开始失败。`, `Good at ${short(h.last_good)}, failing since ${short(h.first_bad)}.`)
                        : t(`至少从 ${short(h.first_bad)} 起一直失败，没有更早的通过记录。`, `Failing at least since ${short(h.first_bad)}; no earlier success is known.`)}
                    </p>
                    {h.between.length > 0 && (
                      <>
                        <p>{h.blamed ? t("是这次合并弄坏的：", "Broken by:") : t("说不清是哪一次，下面都有可能：", "One of these broke it; which one is not known:")}</p>
                        <ul className="ml-4 list-disc">
                          {h.between.map((s) => (
                            <li key={s.commit}>{link(s)}</li>
                          ))}
                        </ul>
                      </>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </section>
      )}
      {m && (
        <section className="space-y-2">
          <h2 className="text-[17px] font-semibold">{t("打开的 PR，按建议的合并顺序", "Open pull requests, in the order to merge them")}</h2>
          <p className="text-[12px] text-[var(--text-muted)]">{t("popsicle 只给建议，合并在 GitHub 上做。", "popsicle only advises; merge on GitHub.")}</p>
          <div className="card divide-y divide-[var(--border)]">
            {m.open.length === 0 && <div className="empty">{t("没有打开的 PR。", "No open pull requests.")}</div>}
            {m.open.map((pr) => (
              <div key={pr.number} className="px-4 py-2.5 text-[13px]">
                <div className="flex flex-wrap items-center gap-2">
                  <span className={pr.can_merge ? "badge badge-success" : "badge badge-warning"}>{pr.can_merge ? t("可以合并", "ready") : t("先等", "wait")}</span>
                  <a className="underline" href={pr.url} target="_blank" rel="noreferrer">
                    #{pr.number}
                  </a>
                  <span className="min-w-0 flex-1 truncate">{pr.title}</span>
                  {pr.issues.map((i) => (
                    <button key={i} type="button" className="font-mono text-[12px] underline" onClick={() => navigate({ kind: "issues", selectedKey: i })}>
                      {i}
                    </button>
                  ))}
                </div>
                {pr.obstacles.map((o) => (
                  <p key={o} className="text-[12.5px] text-[var(--text-secondary)]">
                    {o}
                  </p>
                ))}
              </div>
            ))}
          </div>
        </section>
      )}
      {m && (
        <section className="space-y-2">
          <h2 className="text-[17px] font-semibold">{t("最近的合并", "Recent merges")}</h2>
          <div className="card divide-y divide-[var(--border)]">
            {m.steps.slice(0, 15).map((s) => (
              <div key={s.commit} className="flex items-center gap-2 px-4 py-2 text-[12.5px]">
                <span className="min-w-0 flex-1 truncate">{link(s)}</span>
                <span className="text-[var(--text-muted)]">{formatTime(s.at)}</span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
