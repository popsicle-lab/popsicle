import { useState } from "react";
import type { Page } from "../app/router";
import { useAction, useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { formatTime } from "../lib/time";

interface Decision {
  id: string;
  question: string;
  context?: string;
  options: string[];
  issues: string[];
  blocking: boolean;
  asked_at: string;
  asked_by?: string;
  standing: "asked" | "shelved" | "decided";
  shelved?: { at: string; reason: string; until: string };
  due: boolean;
  choice: number | null;
  chosen: string | null;
  decided_by?: string;
  reason?: string;
  decided_at?: string;
  self_answered: boolean;
  supersedes?: string;
}

/** Questions a person has to answer, and what was decided. */
export function Decisions({ navigate }: { navigate: (p: Page) => void }) {
  const t = useT();
  const { data, error, reload } = useLoad<{ decisions: Decision[] }>("/v1/decisions");
  const all = data?.decisions ?? [];
  const groups: { title: string; list: Decision[] }[] = [
    { title: t("等人决定", "Waiting for an answer"), list: all.filter((d) => d.standing === "asked") },
    { title: t("先放着", "Put off"), list: all.filter((d) => d.standing === "shelved") },
    { title: t("已决定", "Decided"), list: all.filter((d) => d.standing === "decided").reverse() },
  ];
  return (
    <div className="page space-y-5">
      <h1 className="page-title">{t("决定", "Decisions")}</h1>
      {error && <div className="error-box">{error}</div>}
      {data && all.length === 0 && (
        <div className="card empty">
          {t("没有要人决定的问题。提问用 ", "No questions. Ask one with ")}
          <code>popsicle decision ask</code>
        </div>
      )}
      {groups
        .filter((g) => g.list.length > 0)
        .map((g) => (
          <section key={g.title} className="space-y-2">
            <h2 className="text-[17px] font-semibold">{g.title}</h2>
            {g.list.map((d) => (
              <DecisionCard key={d.id} decision={d} reload={reload} navigate={navigate} />
            ))}
          </section>
        ))}
    </div>
  );
}

function DecisionCard({ decision: d, reload, navigate }: { decision: Decision; reload: () => void; navigate: (p: Page) => void }) {
  const t = useT();
  const { act, busy, failure } = useAction(reload);
  const [by, setBy] = useState("");
  const [reason, setReason] = useState("");
  const [picked, setPicked] = useState<number | "other" | null>(null);
  const [other, setOther] = useState("");
  const path = `/v1/decisions/${encodeURIComponent(d.id)}`;
  const ready = by.trim() && (picked === "other" ? other.trim() : picked);
  return (
    <div className="card space-y-2 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 text-[14.5px] font-semibold">{d.question}</span>
        {d.due && <span className="badge badge-warning">{t("条件已满足，可以重提", "due")}</span>}
        {d.self_answered && <span className="badge badge-warning">{t("自问自答", "answered by who asked")}</span>}
        {d.standing !== "decided" && d.blocking && d.issues.length > 0 && <span className="badge badge-danger">{t("挡住", "holds up")}</span>}
        {d.issues.map((i) => (
          <button key={i} type="button" className="font-mono text-[12px] underline" onClick={() => navigate({ kind: "issues", selectedKey: i })}>
            {i}
          </button>
        ))}
      </div>
      {d.context && <p className="whitespace-pre-wrap text-[13px] text-[var(--text-secondary)]">{d.context}</p>}
      <p className="text-[12px] text-[var(--text-muted)]">
        <span className="font-mono">{d.id}</span> · {t("提于 ", "asked ")}
        {formatTime(d.asked_at)}
        {d.supersedes && ` · ${t("取代 ", "replaces ")}${d.supersedes}`}
      </p>
      {d.standing === "decided" ? (
        <p className="text-[13.5px]">
          <strong>{d.chosen}</strong> · {d.decided_by} · {formatTime(d.decided_at)}
          {d.reason && <span className="block text-[12.5px] text-[var(--text-secondary)]">{d.reason}</span>}
        </p>
      ) : (
        <>
          {d.standing === "shelved" && d.shelved && (
            <p className="text-[13px]">
              {t(`先放着：${d.shelved.reason}。恢复条件：${d.shelved.until}`, `Put off: ${d.shelved.reason}. Until: ${d.shelved.until}`)}{" "}
              <button type="button" className="underline" disabled={busy} onClick={() => void act("POST", `${path}/resume`, {})}>
                {t("重提", "Ask again")}
              </button>
            </p>
          )}
          <fieldset className="space-y-1">
            {d.options.map((o, i) => (
              <label key={i} className="flex items-start gap-2 text-[13.5px]">
                <input type="radio" name={d.id} checked={picked === i + 1} onChange={() => setPicked(i + 1)} />
                {o}
              </label>
            ))}
            <label className="flex items-center gap-2 text-[13.5px]">
              <input type="radio" name={d.id} checked={picked === "other"} onChange={() => setPicked("other")} />
              <input className="input" value={other} placeholder={t("其他", "something else")} onFocus={() => setPicked("other")} onChange={(e) => setOther(e.target.value)} />
            </label>
          </fieldset>
          <div className="flex flex-wrap items-center gap-2">
            <input className="input max-w-40" value={by} placeholder={t("谁定的", "who decides")} aria-label={t("谁定的", "who decides")} onChange={(e) => setBy(e.target.value)} />
            <input className="input max-w-md flex-1" value={reason} placeholder={t("理由（可不写）", "why (optional)")} aria-label={t("理由", "why")} onChange={(e) => setReason(e.target.value)} />
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy || !ready}
              onClick={() => void act("POST", `${path}/answer`, { ...(picked === "other" ? { other } : { option: picked }), by, reason })}
            >
              {t("决定", "Decide")}
            </button>
          </div>
        </>
      )}
      {failure && <div className="error-box">{failure}</div>}
    </div>
  );
}
