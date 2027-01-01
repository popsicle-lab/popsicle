import { Loading } from "../../components/Loading";
import type { Page } from "../../app/router";
import { useLoad } from "../../hooks/useLoad";
import { reasonText, type Reason } from "../../lib/reason";
import { useT } from "../../i18n/t";
import { formatTime } from "../../lib/time";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

interface Source {
  run_id: string;
  check: string;
  commit: string;
  at: string;
  current: boolean;
  reasons: Reason[];
}

interface Step {
  n: number;
  kind: string;
  operation: string | null;
  channel: string | null;
  message: { label: string } | null;
  sent: { label: string } | null;
  rejected_by: string[];
  changes: { path: string; pre: string | null; post: string | null }[];
}

interface Counterexample {
  kind: string;
  rule: string;
  text: string | null;
  steps: Step[];
}

interface Replayed {
  binding: string;
  adapter: string;
  same_model?: boolean;
  source: Source;
  file: string;
  replays: { rule: string; verdict: string; reason: string | null; violated_at: number | null; first_divergence: { step: number; path: string; expected: string; observed: string } | null }[];
}

interface Search {
  file: string;
  config: string;
  verdict: string;
  reason: string | null;
  complete: boolean;
  bounds: Record<string, number>;
  limits_hit: string[];
  faults_off: string[];
  not_modeled: string[];
  without: string[];
  counterexamples: Counterexample[];
  stats: { states: number; depth: number };
  source: Source;
  replayed: Replayed[];
}

const VERDICT: Record<string, [string, string, BadgeVariant]> = {
  "none-found": ["界内没有找到反例", "none found within bounds", "neutral"],
  violated: ["找到反例", "counterexample found", "danger"],
  "resource-exhausted": ["没有搜完", "search not finished", "warning"],
  unsupported: ["不支持", "unsupported", "warning"],
  reproduced: ["实现也会坏", "the implementation breaks, too", "danger"],
  "not-reproduced": ["实现走完没有坏", "the implementation held", "neutral"],
  error: ["回放出错", "replay failed", "warning"],
};

const KIND: Record<string, [string, string]> = {
  action: ["发起", "action"],
  deliver: ["送达", "delivered"],
  drop: ["丢失", "lost"],
  disconnect: ["断线", "disconnected"],
  reconnect: ["重连", "reconnected"],
  resync: ["重连后同步", "resync"],
};

/** Bounded searches, their shortest counterexamples and the replays. */
export function TracesView({ product, setPage }: { product: string; setPage: (p: Page) => void }) {
  const t = useT();
  const { data, error } = useLoad<{ traces: { searches: Search[]; replays: Replayed[] } }>(`/v1/products/${encodeURIComponent(product)}/traces`);
  const word = (v: string) => {
    const look = VERDICT[v] ?? [v, v, "neutral"];
    return <Badge variant={look[2]}>{t(look[0], look[1])}</Badge>;
  };
  const from = (s: Source) => (
    <span className="text-xs text-muted-foreground">
      <button type="button" className="underline" onClick={() => setPage({ kind: "pipeline", runId: s.run_id })}>
        {s.check}
      </button>{" "}
      · <span className="font-mono">{s.commit.slice(0, 10)}</span> · {formatTime(s.at)}
      {!s.current && ` · ${t("旧证据：", "old evidence: ")}${s.reasons.map((r) => reasonText(t, r, r.code)).join(t("；", "; "))}`}
    </span>
  );
  const facts = (title: string, list: string[]) =>
    list.length > 0 && (
      <p className="text-sm text-muted-foreground">
        <span className="text-muted-foreground">{title}</span> {list.join("、")}
      </p>
    );
  if (error) return <div className="error-box">{error}</div>;
  if (!data) return <div className="card"><Loading /></div>;
  const { searches, replays } = data.traces;
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        {t(
          "三种证据分开看，这里的都不算验收：推演只说明这份模型在界内的情况；回放只说明实现走这几步的情况；真实验收在“承诺与证据”里。",
          "Three kinds of evidence, and nothing here is acceptance: a search is about the model within its bounds, a replay about these steps on the implementation; acceptance is under “Promises”."
        )}
      </p>
      {searches.length === 0 && replays.length === 0 && (
        <div className="card empty">{t("还没有检查写出推演或回放的结果。把 intent explore 与 intent replay 绑定成检查即可。", "No check has reported a search or replay. Bind intent explore and intent replay as checks.")}</div>
      )}
      {searches.map((s, i) => (
        <section key={i} className="card space-y-2 p-4">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="font-mono text-sm font-semibold">{s.file.split("/intents/")[1] ?? s.file}</h3>
            {s.verdict === "violated" && s.without.length > 0 ? <Badge variant="warning">{t("去掉规则后有反例", "counterexample without the rule")}</Badge> : word(s.verdict)}
            {from(s.source)}
          </div>
          {s.reason && <p className="text-sm">{s.reason}</p>}
          {facts(t("故意去掉的规则：", "Left out on purpose:"), s.without)}
          <p className="text-sm text-muted-foreground">
            <span className="text-muted-foreground">{t("范围：", "Scope:")}</span> {t(`${s.stats.states} 个状态，最深 ${s.stats.depth} 步`, `${s.stats.states} states, ${s.stats.depth} steps deep`)}
            {Object.entries(s.bounds).map(([k, v]) => ` · ${k} ${v}`)}
            {!s.complete && t(" · 没有走完", " · not all of it")}
          </p>
          {facts(t("碰到的上限：", "Limits reached:"), s.limits_hit)}
          {facts(t("没有试的故障：", "Faults not tried:"), s.faults_off)}
          {facts(t("没有进入模型的操作：", "Not in the model:"), s.not_modeled)}
          {s.counterexamples.map((c) => (
            <div key={c.rule} className="border-t pt-2">
              <p className="text-sm font-medium">
                {t(`${c.steps.length} 步之后违反 `, `After ${c.steps.length} steps it breaks `)}
                <span className="font-mono">{c.rule}</span>
              </p>
              {c.text && <code className="text-xs text-muted-foreground">{c.text}</code>}
              <ol className="mt-1 space-y-1">
                {c.steps.map((step) => (
                  <li key={step.n} className="flex gap-2 text-sm">
                    <span className="w-5 shrink-0 text-right text-muted-foreground">{step.n}</span>
                    <span className="w-20 shrink-0">{t(...(KIND[step.kind] ?? [step.kind, step.kind]))}</span>
                    <span className="min-w-0 flex-1">
                      <span className="font-mono">{step.operation ?? step.channel}</span> {step.message?.label ?? step.sent?.label}
                      {step.rejected_by.length > 0 && t(` 被拒绝（${step.rejected_by.join("、")}）`, ` refused (${step.rejected_by.join(", ")})`)}
                      <span className="block font-mono text-xs text-muted-foreground">{step.changes.map((x) => `${x.path}: ${x.pre ?? "?"} → ${x.post ?? "?"}`).join(", ")}</span>
                    </span>
                  </li>
                ))}
              </ol>
              {s.replayed.flatMap((r) =>
                r.replays
                  .filter((x) => x.rule === c.rule)
                  .map((x) => (
                    <div key={`${r.source.check}-${r.binding}-${x.rule}`} className="mt-2 flex flex-wrap items-center gap-2 text-sm">
                      {word(x.verdict)}
                      <span className="font-mono">{r.adapter}</span>
                      {from(r.source)}
                      {r.same_model === false && <span className="text-warning">{t("回放的是另一份模型", "of another model")}</span>}
                      {x.reason && <span>{x.reason}</span>}
                      {x.violated_at !== null && <span className="text-muted-foreground">{t(`第 ${x.violated_at} 步起违反`, `broken from step ${x.violated_at} on`)}</span>}
                      {x.first_divergence && (
                        <span className="text-muted-foreground">
                          {t(
                            `从第 ${x.first_divergence.step} 步开始不同：${x.first_divergence.path} 是 ${x.first_divergence.observed}，模型里是 ${x.first_divergence.expected}`,
                            `differs from step ${x.first_divergence.step}: ${x.first_divergence.path} is ${x.first_divergence.observed}, not ${x.first_divergence.expected}`
                          )}
                        </span>
                      )}
                    </div>
                  ))
              )}
            </div>
          ))}
        </section>
      ))}
      {replays.map((r, i) => (
        <section key={i} className="card space-y-1 p-4 text-sm">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="font-mono text-sm font-semibold">{r.file.split("/intents/")[1] ?? r.file}</h3>
            {from(r.source)}
          </div>
          {r.replays.map((x) => (
            <p key={x.rule} className="flex items-center gap-2">
              {word(x.verdict)} <span className="font-mono">{x.rule}</span> {x.reason && <span>{x.reason}</span>}
            </p>
          ))}
        </section>
      ))}
    </div>
  );
}
