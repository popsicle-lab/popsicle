import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import type { Page } from "../app/router";
import { CountsBar, stateText, VerdictBadge } from "../components/Verdict";
import { useT } from "../i18n/t";
import type { Capability, Clause, Pair, ProductMap, Promise_, Rule } from "../lib/productMap";
import { formatTime } from "../lib/time";

interface Props {
  map: ProductMap;
  selected?: string;
  onSelect: (rule: string) => void;
  setPage: (p: Page) => void;
}

const isCurrent = (clauses: Clause[]) => clauses.every((c) => c.current || c.shown === "no_evidence");
const areCurrent = (map: ProductMap, rules: string[]) => rules.every((id) => isCurrent(map.rules[id].clauses));

/** Capability → promise → rule on the left, the rule's evidence on the right. */
export function ProductMapView({ map, selected, onSelect, setPage }: Props) {
  const t = useT();
  const [layout, setLayout] = useState<"cards" | "table">("cards");
  const rule = selected ? map.rules[selected] : undefined;
  const grouped = map.capabilities.some((c) => c.name);
  return (
    <div className="space-y-3">
      <div className="flex justify-end">
        <div className="segmented">
          <button type="button" className={layout === "cards" ? "on" : ""} onClick={() => setLayout("cards")}>
            {t("卡片", "Cards")}
          </button>
          <button type="button" className={layout === "table" ? "on" : ""} onClick={() => setLayout("table")}>
            {t("表格", "Table")}
          </button>
        </div>
      </div>
      <div className={rule ? "grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]" : ""}>
        <div className="min-w-0 space-y-3">
          {layout === "table" ? (
            <RuleTable map={map} selected={selected} onSelect={onSelect} />
          ) : (
            <>
              {map.capabilities.map((c, i) => (
                <CapabilityCard key={c.name ?? `flat-${i}`} capability={c} map={map} titled={grouped} selected={selected} onSelect={onSelect} />
              ))}
              {map.unclassified.length > 0 && (
                <section className="card p-4">
                  <h3 className="text-[14px] font-semibold">{t("未归类", "Unclassified")}</h3>
                  <p className="mb-2 text-[12px] text-[var(--text-muted)]">{t("没有任何承诺引用这些规则。", "No promise refers to these rules.")}</p>
                  {map.unclassified.map((id) => (
                    <RuleRow key={id} rule={map.rules[id]} on={id === selected} onSelect={onSelect} />
                  ))}
                </section>
              )}
            </>
          )}
        </div>
        {rule && <RuleDetail rule={rule} map={map} setPage={setPage} />}
      </div>
    </div>
  );
}

type ListProps = { map: ProductMap; selected?: string; onSelect: (rule: string) => void };

function CapabilityCard({ capability, titled, ...rest }: ListProps & { capability: Capability; titled: boolean }) {
  const t = useT();
  return (
    <section className="card space-y-3 p-4">
      {titled && (
        <div>
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-[14px] font-semibold">{capability.name ?? t("没有归入能力的承诺", "Promises without a capability")}</h3>
            <VerdictBadge shown={capability.verdict} current={areCurrent(rest.map, capability.promises.flatMap((p) => p.rules))} />
          </div>
          {capability.description && <p className="text-[12.5px] text-[var(--text-secondary)]">{capability.description}</p>}
          <div className="mt-2">
            <CountsBar counts={capability.counts} />
          </div>
        </div>
      )}
      {capability.promises.length === 0 && <p className="text-[12.5px] text-[var(--text-muted)]">{t("还没有承诺。", "Nothing is promised yet.")}</p>}
      {capability.promises.map((p) => (
        <PromiseRow key={p.name} promise={p} {...rest} />
      ))}
    </section>
  );
}

function PromiseRow({ promise, map, selected, onSelect }: ListProps & { promise: Promise_ }) {
  const t = useT();
  const [open, setOpen] = useState(promise.verdict === "violated" || promise.rules.includes(selected ?? ""));
  const Arrow = open ? ChevronDown : ChevronRight;
  return (
    <div className="border-t border-[var(--border)] pt-2">
      <button type="button" className="flex w-full items-start gap-2 text-left" aria-expanded={open} onClick={() => setOpen((v) => !v)}>
        <Arrow className="mt-0.5 h-4 w-4 shrink-0 text-[var(--text-muted)]" />
        <span className="min-w-0 flex-1 text-[13.5px]">
          {promise.name}
          {promise.kind === "guardrail" && <span className="ml-2 text-[11px] text-[var(--text-muted)]">{t("护栏", "guardrail")}</span>}
        </span>
        <VerdictBadge shown={promise.verdict} current={areCurrent(map, promise.rules)} />
      </button>
      {open && (
        <div className="ml-6 mt-1 space-y-1">
          {promise.rationale && (
            <p className="text-[12px] text-[var(--text-secondary)]">
              <span className="text-[var(--text-muted)]">{t("为什么：", "Why: ")}</span>
              {promise.rationale}
            </p>
          )}
          {promise.measure && (
            <p className="text-[12px] text-[var(--text-secondary)]">
              <span className="text-[var(--text-muted)]">{t("怎么算做到：", "Measure: ")}</span>
              {promise.measure}
            </p>
          )}
          {promise.rules.map((id) => (
            <RuleRow key={id} rule={map.rules[id]} on={id === selected} onSelect={onSelect} />
          ))}
          {promise.unknown_rules.map((name) => (
            <p key={name} className="text-[12px] text-[var(--accent-red)]">
              {t(`引用的规则 ${name} 不存在`, `it refers to ${name}, which does not exist`)}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

function RuleRow({ rule, on, onSelect }: { rule: Rule; on: boolean; onSelect: (id: string) => void }) {
  return (
    <button type="button" onClick={() => onSelect(rule.id)} className={`row-interactive flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left ${on ? "bg-[var(--bg-hover)]" : ""}`}>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[13px]">{rule.doc ?? rule.name}</span>
        {rule.doc && <span className="block truncate font-mono text-[11px] text-[var(--text-muted)]">{rule.name}</span>}
      </span>
      <VerdictBadge shown={rule.verdict} current={isCurrent(rule.clauses)} />
    </button>
  );
}

function RuleTable({ map, selected, onSelect }: ListProps) {
  const t = useT();
  const rows = [
    ...map.capabilities.flatMap((c) => c.promises.flatMap((p) => p.rules.map((id) => ({ capability: c.name, promise: p.name, id })))),
    ...map.unclassified.map((id) => ({ capability: null, promise: null, id })),
  ];
  return (
    <div className="card overflow-x-auto">
      <table className="w-full text-left text-[12.5px]">
        <thead className="text-[11px] text-[var(--text-muted)]">
          <tr>
            {[t("能力", "Capability"), t("承诺", "Promise"), t("规则", "Rule"), t("结论", "Verdict"), t("子句", "Clauses")].map((h) => (
              <th key={h} className="px-3 py-2 font-medium">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--border)]">
          {rows.map(({ capability, promise, id }) => {
            const rule = map.rules[id];
            return (
              <tr key={`${promise}-${id}`} className={`row-interactive cursor-pointer ${id === selected ? "bg-[var(--bg-hover)]" : ""}`} onClick={() => onSelect(id)}>
                <td className="px-3 py-1.5">{capability ?? "—"}</td>
                <td className="px-3 py-1.5">{promise ?? t("未归类", "Unclassified")}</td>
                <td className="px-3 py-1.5 font-mono text-[11.5px]">{rule.name}</td>
                <td className="whitespace-nowrap px-3 py-1.5">
                  <VerdictBadge shown={rule.verdict} current={isCurrent(rule.clauses)} />
                </td>
                <td className="whitespace-nowrap px-3 py-1.5 text-[var(--text-muted)]">
                  {rule.counts.holds}/{rule.clauses.length}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

const KIND: Record<string, [string, string]> = {
  require: ["前提", "requires"],
  ensure: ["保证", "ensures"],
};

function clauseTitle(c: Clause, t: (zh: string, en: string) => string): string {
  const label = c.id.split("/").slice(1).join("/");
  if (label === "frame") return t("其余状态不变", "nothing else changes");
  if (label.startsWith("example[")) return t("例子", "example");
  const kind = KIND[c.kind ?? ""];
  return kind ? t(kind[0], kind[1]) : t("不变量", "invariant");
}

const pairs = (list?: Pair[]) => (list ?? []).map((p) => `${p.path} = ${String(p.value)}`).join(", ");

export function ClauseList({ clauses }: { clauses: Clause[] }) {
  const t = useT();
  return (
    <ul className="divide-y divide-[var(--border)]">
      {clauses.map((c) => (
        <li key={c.id} className="flex items-start gap-3 py-2">
          <div className="min-w-0 flex-1">
            <div className="text-[12px]">
              {clauseTitle(c, t)} <span className="font-mono text-[11px] text-[var(--text-muted)]">{c.id}</span>
              {c.else_reject && <span className="ml-1 text-[11px] text-[var(--text-muted)]">{t("不满足就拒绝", "else refused")}</span>}
            </div>
            {c.text && <code className="block break-words text-[11.5px] text-[var(--text-secondary)]">{c.text}</code>}
            {stateText(c.state, t) && <div className="text-[11px] text-[var(--text-muted)]">{stateText(c.state, t)}</div>}
          </div>
          <VerdictBadge shown={c.shown} current={c.current} />
        </li>
      ))}
    </ul>
  );
}

function RuleDetail({ rule, map, setPage }: { rule: Rule; map: ProductMap; setPage: (p: Page) => void }) {
  const t = useT();
  const acceptance = map.evidence.find((e) => e.file === rule.file)?.acceptance;
  const file = rule.file.split("/intents/")[1] ?? rule.file;
  const promises = map.capabilities.flatMap((c) => c.promises.filter((p) => p.rules.includes(rule.id)).map((p) => ({ c, p })));
  return (
    <aside className="card h-fit min-w-0 space-y-4 p-4 lg:sticky lg:top-4">
      <div>
        <div className="flex items-start justify-between gap-2">
          <h3 className="break-words font-mono text-[13.5px] font-semibold">{rule.name}</h3>
          <VerdictBadge shown={rule.verdict} current={isCurrent(rule.clauses)} />
        </div>
        {rule.doc && <p className="mt-1 text-[13px]">{rule.doc}</p>}
        <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">
          <button type="button" className="underline" onClick={() => setPage({ kind: "intent", product: map.product, file, block: rule.name })}>
            {file}
            {rule.line ? `:${rule.line}` : ""}
          </button>
          {rule.source && ` · ${rule.source}`}
        </p>
      </div>
      {promises.length > 0 && (
        <div>
          <div className="section-label mb-1">{t("影响的承诺", "Promises it carries")}</div>
          {promises.map(({ c, p }) => (
            <p key={p.name} className="text-[12.5px]">
              {c.name && <span className="text-[var(--text-muted)]">{c.name} › </span>}
              {p.name}
            </p>
          ))}
        </div>
      )}
      <div>
        <div className="section-label mb-1">{t("证据", "Evidence")}</div>
        {acceptance ? (
          <p className="text-[12px] text-[var(--text-secondary)]">
            <button type="button" className="font-mono underline" onClick={() => setPage({ kind: "pipeline", runId: acceptance.run_id })} disabled={acceptance.run_id.startsWith("t-")}>
              {acceptance.run_id}
            </button>{" "}
            · {acceptance.check} · {t("提交", "commit")} <span className="font-mono">{acceptance.commit.slice(0, 10)}</span>
            {acceptance.dirty && t("（工作区有改动）", " (with changes)")} · {formatTime(acceptance.at)}
            {!acceptance.current && <span className="text-[var(--accent-yellow)]"> · {t("不是当前提交", "not the current commit")}</span>}
          </p>
        ) : (
          <p className="text-[12px] text-[var(--text-muted)]">{t("还没有验收过这个需求文件。", "This requirement file was never verified.")}</p>
        )}
        {rule.kind !== "intent" && <p className="text-[12px] text-[var(--text-muted)]">{t("安全规则与定理由 intent check 在模型上证明，验收不执行它们。", "Safety rules and theorems are proved on the model by intent check; acceptance does not run them.")}</p>}
        <ClauseList clauses={rule.clauses} />
      </div>
      {rule.examples.length > 0 && (
        <div>
          <div className="section-label mb-1">{t("例子", "Examples")}</div>
          {rule.examples.map((e, i) => (
            <div key={i} className="mb-2 text-[12.5px]">
              {e.title ?? rule.name}
              {e.given && (
                <code className="block break-words text-[11.5px] text-[var(--text-secondary)]">
                  {pairs(e.given)} → {pairs(e.expect)}
                </code>
              )}
            </div>
          ))}
        </div>
      )}
      {rule.tasks.length > 0 && (
        <div>
          <div className="section-label mb-1">{t("相关任务", "Tasks")}</div>
          {rule.tasks.map((task) => (
            <button key={task.id} type="button" className="block text-left text-[12.5px] underline" onClick={() => setPage({ kind: "products", product: map.product, tab: "tasks", taskId: task.id })}>
              {task.id} {task.title}
            </button>
          ))}
        </div>
      )}
    </aside>
  );
}
