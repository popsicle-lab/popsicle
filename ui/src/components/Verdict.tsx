import type { Counts, Shown } from "../lib/productMap";
import { useT } from "../i18n/t";

const LOOK: Record<Shown, { zh: string; en: string; badge: string; color: string }> = {
  holds: { zh: "成立", en: "holds", badge: "badge badge-success", color: "var(--accent-green)" },
  violated: { zh: "违反", en: "violated", badge: "badge badge-danger", color: "var(--accent-red)" },
  unproven: { zh: "未证明", en: "unproven", badge: "badge badge-warning", color: "var(--accent-yellow)" },
  no_evidence: { zh: "没有证据", en: "no evidence", badge: "badge badge-neutral", color: "var(--text-muted)" },
};
const ORDER: Shown[] = ["violated", "holds", "unproven", "no_evidence"];

/** Why a clause is unproven, in words. */
const STATE: Record<string, [string, string]> = {
  unexercised: ["条件从未触发", "never exercised"],
  manual: ["留给人工", "left to a person"],
  no_evidence: ["没有绑定或观测不到", "not bound or not observable"],
  unknown: ["是否触发未知", "not known whether exercised"],
  blocked: ["被更早的失败挡住", "blocked by an earlier failure"],
  skipped: ["被跳过", "skipped"],
};

export function VerdictBadge({ shown, current = true }: { shown: Shown | null; current?: boolean }) {
  const t = useT();
  if (!shown) return <span className="badge badge-neutral">{t("没有规则", "no rules")}</span>;
  const look = LOOK[shown];
  const old = shown !== "no_evidence" && !current;
  return (
    <span className={look.badge} style={old ? { borderStyle: "dashed", opacity: 0.8 } : undefined} title={old ? t("结论来自别的提交", "found on another commit") : undefined}>
      {t(look.zh, look.en)}
      {old && t(" · 非当前提交", " · other commit")}
    </span>
  );
}

export function stateText(state: string | null, t: (zh: string, en: string) => string): string | null {
  const words = state ? STATE[state] : undefined;
  return words ? t(words[0], words[1]) : null;
}

/** Clauses by outcome; no evidence takes its own part of the bar. */
export function CountsBar({ counts }: { counts: Counts }) {
  const t = useT();
  const total = ORDER.reduce((n, k) => n + counts[k], 0);
  if (!total) return null;
  return (
    <div className="flex items-center gap-3">
      <div className="flex h-1.5 min-w-24 flex-1 overflow-hidden rounded-full bg-[var(--bg-hover)]">
        {ORDER.map((k) => counts[k] > 0 && <span key={k} style={{ width: `${(counts[k] / total) * 100}%`, background: LOOK[k].color }} />)}
      </div>
      <span className="shrink-0 text-[11.5px] text-[var(--text-muted)]">
        {ORDER.filter((k) => counts[k] > 0)
          .map((k) => `${counts[k]} ${t(LOOK[k].zh, LOOK[k].en)}`)
          .join(" · ")}
      </span>
    </div>
  );
}
