import type { Counts, Shown } from "../lib/productMap";
import { useT } from "../i18n/t";
import { reasonText, type Reason } from "../lib/reason";
import { Check, CircleDashed, CircleHelp, History, X } from "lucide-react";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

const LOOK: Record<Shown, { zh: string; en: string; tone: BadgeVariant; color: string }> = {
  holds: { zh: "成立", en: "holds", tone: "success", color: "var(--success-fill)" },
  held_before: { zh: "曾经成立", en: "held before", tone: "neutral", color: "var(--muted-foreground)" },
  violated: { zh: "违反", en: "violated", tone: "danger", color: "var(--destructive)" },
  unproven: { zh: "未证明", en: "unproven", tone: "warning", color: "var(--warning-fill)" },
  no_evidence: { zh: "没有证据", en: "no evidence", tone: "neutral", color: "var(--input)" },
};
const ORDER: Shown[] = ["violated", "holds", "held_before", "unproven", "no_evidence"];

const ICON = { holds: Check, held_before: History, violated: X, unproven: CircleHelp, no_evidence: CircleDashed };
const ICON_LOOK: Record<Shown, string> = { holds: "text-success", held_before: "text-muted-foreground", violated: "text-destructive", unproven: "text-warning", no_evidence: "text-muted-foreground" };

export function verdictWords(shown: Shown, t: (zh: string, en: string) => string) {
  return t(LOOK[shown].zh, LOOK[shown].en);
}

/** For lists, where a badge on each line would hide the one that matters. */
export function VerdictIcon({ shown }: { shown: Shown | null }) {
  const t = useT();
  if (!shown) return <span className="block size-4 shrink-0" />;
  const Icon = ICON[shown];
  return <Icon role="img" aria-label={verdictWords(shown, t)} className={`size-4 shrink-0 ${ICON_LOOK[shown]}`} />;
}

/** Why a clause is unproven, in words. */
const STATE: Record<string, [string, string]> = {
  unexercised: ["条件从未触发", "never exercised"],
  manual: ["留给人工", "left to a person"],
  no_evidence: ["没有绑定或观测不到", "not bound or not observable"],
  unknown: ["是否触发未知", "not known whether exercised"],
  violated: ["行为不对", "the behaviour is wrong"],
  failed: ["没过，报告没写原因", "failed, the report does not say why"],
  broken: ["测试没跑成，没有结论", "the test broke and tells nothing"],
  blocked: ["被更早的失败挡住", "blocked by an earlier failure"],
  skipped: ["被跳过", "skipped"],
};

export function VerdictBadge({ shown, current = true }: { shown: Shown | null; current?: boolean }) {
  const t = useT();
  if (!shown) return <Badge variant="neutral">{t("没有规则", "no rules")}</Badge>;
  const look = LOOK[shown];
  // "Held before" says it already.
  const old = (shown === "violated" || shown === "unproven") && !current;
  return (
    <Badge variant={look.tone} className={old ? "border-dashed border-current/40" : undefined} title={old || shown === "held_before" ? t("证据不适用于现在的提交", "the evidence is not about what is there now") : undefined}>
      {t(look.zh, look.en)}
      {old && t(" · 旧证据", " · old evidence")}
    </Badge>
  );
}

/** Why evidence is not about what is there now. */
export function Misfits({ reasons }: { reasons: Reason[] }) {
  const t = useT();
  return (
    <ul className="list-disc pl-4 text-xs">
      {reasons.map((r) => (
        <li key={r.code}>{reasonText(t, r, r.code)}</li>
      ))}
    </ul>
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
      <div className="flex h-1.5 min-w-24 flex-1 overflow-hidden rounded-full bg-muted">
        {ORDER.map((k) => counts[k] > 0 && <span key={k} style={{ width: `${(counts[k] / total) * 100}%`, background: LOOK[k].color }} />)}
      </div>
      <span className="shrink-0 text-xs text-muted-foreground">
        {ORDER.filter((k) => counts[k] > 0)
          .map((k) => `${counts[k]} ${t(LOOK[k].zh, LOOK[k].en)}`)
          .join(" · ")}
      </span>
    </div>
  );
}
