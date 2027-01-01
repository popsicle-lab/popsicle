import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ChevronRight, Search } from "lucide-react";
import type { Navigate, Page } from "../../app/router";
import { DataTable } from "../../components/DataTable";
import { Segmented } from "../../components/Segmented";
import { CountsBar, Misfits, stateText, VerdictBadge, VerdictIcon, verdictWords } from "../../components/Verdict";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import type { Capability, Clause, Pair, ProductMap, Promise_, Rule, Shown } from "../../lib/productMap";
import { recordsIn } from "../../lib/specs";
import { formatTime } from "../../lib/time";
import { CapabilityCards, CapabilityView } from "./CapabilityCards";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";

type At = Extract<Page, { kind: "products" }>;

/** In a table that is sorted by it, what needs a look comes first. */
const WORST: (Shown | null)[] = ["violated", "unproven", "no_evidence", "held_before", "holds", null];

/** A promise may name a rule twice. */
const rulesOf = (p: Promise_, map: ProductMap) => [...new Set(p.rules)].map((id) => map.rules[id]);

const isCurrent = (clauses: Clause[]) => clauses.every((c) => c.current || c.shown === "no_evidence");

/** Which findings to mark as old: none when all are, for then the page says so once. */
export function useMark(map: ProductMap): (clauses: Clause[]) => boolean {
  const verified = map.evidence.filter((e) => e.acceptance);
  const mixed = verified.some((e) => e.acceptance?.current) && verified.some((e) => !e.acceptance?.current);
  return (clauses) => mixed && !isCurrent(clauses);
}

/** Capabilities, promises and rules on the left; the one picked, and what it rests on, beside it (PDR-031). */
export function PromiseMap({ map, at, navigate }: { map: ProductMap; at: At; navigate: Navigate }) {
  const t = useT();
  const go = (change: Partial<At>, replace = false) => navigate({ ...at, ...change }, replace);
  const find = (at.find ?? "").trim().toLowerCase();
  const narrowed = !!find || !!at.verdict;
  const fits = useMemo(() => {
    const words = find.split(/\s+/).filter(Boolean);
    return (r: Rule) => {
      const text = `${r.name} ${r.doc ?? ""} ${r.source ?? ""} ${r.clauses.map((c) => `${c.id} ${c.text ?? ""}`).join(" ")}`.toLowerCase();
      return (!at.verdict || r.verdict === at.verdict) && words.every((w) => text.includes(w));
    };
  }, [find, at.verdict]);
  const rule = at.rule ? map.rules[at.rule] : undefined;
  const promises = map.capabilities.flatMap((c) => c.promises.map((p) => ({ c, p })));
  const promise = !rule && at.promise ? promises.find(({ p }) => p.name === at.promise) : undefined;
  const shown = Object.values(map.rules).filter(fits).length;
  const capability = !rule && !promise && at.capability ? map.capabilities.find((c) => (c.name ?? "-") === at.capability) : undefined;
  const picked = !!rule || !!promise || !!capability;
  const view = at.view ?? "cards";
  const clear = { rule: undefined, promise: undefined, capability: undefined };
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative w-full sm:w-72">
          <Search aria-hidden className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input type="search" value={at.find ?? ""} onChange={(e) => go({ find: e.target.value || undefined }, true)} placeholder={t("在规则与子句里找…", "Find in rules and clauses…")} aria-label={t("在规则与子句里找", "Find in rules and clauses")} className="pl-8" />
        </div>
        <NativeSelect value={at.verdict ?? ""} onChange={(e) => go({ verdict: e.target.value || undefined }, true)} aria-label={t("按结论筛选", "Filter by verdict")}>
          <option value="">{t("全部结论", "Any verdict")}</option>
          {(["violated", "unproven", "no_evidence", "held_before", "holds"] as const).map((v) => (
            <option key={v} value={v}>
              {verdictWords(v, t)}
            </option>
          ))}
        </NativeSelect>
        {narrowed && (
          <span className="text-xs text-muted-foreground tabular-nums" aria-live="polite">
            {t(`${shown} / ${Object.keys(map.rules).length} 条规则`, `${shown} of ${Object.keys(map.rules).length} rules`)}
          </span>
        )}
        <div className="ml-auto">
          <Segmented
            label={t("显示方式", "Layout")}
            value={picked && view === "cards" ? "tree" : view}
            onChange={(v) => go({ ...clear, view: v === "cards" ? undefined : v })}
            options={[
              { value: "cards", label: t("卡片", "Cards") },
              { value: "tree", label: t("目录", "Outline") },
              { value: "table", label: t("表格", "Table") },
            ]}
          />
        </div>
      </div>
      {view === "table" && !picked ? (
        <RuleTable map={map} fits={fits} onOpen={(id) => go({ rule: id })} />
      ) : view === "cards" && !picked ? (
        <CapabilityCards map={map} fits={fits} narrowed={narrowed} go={go} />
      ) : (
        <div className="grid items-start gap-4 lg:grid-cols-[19rem_minmax(0,1fr)]">
          <nav aria-label={t("承诺与规则", "Promises and rules")} className={`card p-2 lg:sticky lg:top-4 lg:max-h-[calc(100vh-2rem)] lg:overflow-y-auto ${picked ? "max-lg:hidden" : ""}`}>
            {map.capabilities.map((c, i) => (
              <CapabilityBranch key={c.name ?? `flat-${i}`} capability={c} map={map} fits={fits} narrowed={narrowed} at={at} go={go} />
            ))}
            <Loose map={map} fits={fits} at={at} go={go} />
            {narrowed && shown === 0 && <p className="empty">{t("没有符合的规则。换个词，或清掉结论筛选。", "No rule matches. Try another word or any verdict.")}</p>}
          </nav>
          <div className="min-w-0">
            {picked && (
              <Button variant="ghost" size="sm" className="mb-2 -ml-2.5 lg:hidden" onClick={() => go(clear)}>
                <ArrowLeft /> {view === "cards" ? t("回到能力卡片", "Back to the cards") : t("回到目录", "Back to the outline")}
              </Button>
            )}
            {rule ? (
              <RuleView rule={rule} map={map} at={at} navigate={navigate} />
            ) : promise ? (
              <PromiseView promise={promise.p} capability={promise.c} map={map} go={go} navigate={navigate} />
            ) : capability ? (
              <CapabilityView capability={capability} map={map} go={go} />
            ) : (
              <Overview map={map} go={go} />
            )}
          </div>
        </div>
      )}
    </div>
  );
}

type Go = (change: Partial<At>, replace?: boolean) => void;
interface BranchProps {
  map: ProductMap;
  fits: (r: Rule) => boolean;
  at: At;
  go: Go;
}

function CapabilityBranch({ capability: c, narrowed, ...rest }: BranchProps & { capability: Capability; narrowed: boolean }) {
  const t = useT();
  const promises = c.promises.filter((p) => !narrowed || p.rules.some((id) => rest.fits(rest.map.rules[id])));
  const [closed, setClosed] = useState(false);
  if (narrowed && promises.length === 0) return null;
  return (
    <section className="mb-2">
      <button type="button" className="flex w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-left text-sm font-semibold hover:bg-muted" aria-expanded={!closed} onClick={() => setClosed(!closed)}>
        <ChevronRight className={`size-3.5 shrink-0 text-muted-foreground transition-transform ${closed ? "" : "rotate-90"}`} />
        <span className="min-w-0 flex-1 truncate">{c.name ?? t("没有归入能力", "Without a capability")}</span>
        {c.promises.length === 0 && <span className="text-xs font-normal text-muted-foreground">{t("还没有承诺", "nothing promised")}</span>}
      </button>
      {!closed && promises.map((p) => <PromiseBranch key={`${p.name} ${narrowed}`} promise={p} narrowed={narrowed} {...rest} />)}
    </section>
  );
}

function PromiseBranch({ promise: p, narrowed, map, fits, at, go }: BranchProps & { promise: Promise_; narrowed: boolean }) {
  const t = useT();
  // Open where there is something to see, until one says otherwise.
  const [said, setSaid] = useState<boolean | null>(null);
  const open = said ?? (narrowed || p.verdict === "violated" || p.verdict === "unproven" || p.rules.includes(at.rule ?? "") || at.promise === p.name);
  const rules = rulesOf(p, map).filter(fits);
  const on = at.promise === p.name && !at.rule;
  return (
    <div>
      <div className={`flex items-start gap-1 rounded-md pr-1.5 pl-3 hover:bg-muted ${on ? "bg-primary/10" : ""}`}>
        <button type="button" className="mt-1.5 shrink-0 text-muted-foreground" aria-expanded={open} aria-label={t(`展开 ${p.name}`, `Show the rules of ${p.name}`)} onClick={() => setSaid(!open)}>
          <ChevronRight className={`size-3.5 transition-transform ${open ? "rotate-90" : ""}`} />
        </button>
        <button type="button" aria-current={on ? "true" : undefined} className="line-clamp-2 min-w-0 flex-1 py-1 text-left text-sm" title={p.name} onClick={() => go({ promise: p.name, rule: undefined, capability: undefined })}>
          {p.name}
        </button>
        <span className="pt-1.5">
          <VerdictIcon shown={p.verdict} />
        </span>
      </div>
      {open && rules.map((r) => <RuleLeaf key={r.id} rule={r} on={r.id === at.rule} go={go} />)}
    </div>
  );
}

function RuleLeaf({ rule, on, go }: { rule: Rule; on: boolean; go: Go }) {
  const line = useRef<HTMLButtonElement>(null);
  // Come to from elsewhere, it may be far down in the outline; the page itself stays.
  useEffect(() => {
    const list = line.current?.closest("nav");
    if (!on || !line.current || !list) return;
    const [a, b] = [line.current.getBoundingClientRect(), list.getBoundingClientRect()];
    if (a.top < b.top || a.bottom > b.bottom) list.scrollTop += a.top - b.top - b.height / 3;
  }, [on]);
  return (
    <button ref={line} type="button" aria-current={on ? "true" : undefined} className={`flex w-full items-center gap-2 rounded-md py-1 pr-1.5 pl-8 text-left hover:bg-muted ${on ? "bg-primary/10" : ""}`} title={rule.doc ?? rule.name} onClick={() => go({ rule: rule.id })}>
      <span className={`min-w-0 flex-1 truncate font-mono text-xs ${on ? "text-foreground" : "text-muted-foreground"}`}>{rule.name}</span>
      <VerdictIcon shown={rule.verdict} />
    </button>
  );
}

function Loose({ map, fits, at, go }: BranchProps) {
  const t = useT();
  const rules = map.unclassified.map((id) => map.rules[id]).filter(fits);
  if (rules.length === 0) return null;
  return (
    <section>
      <h3 className="px-1.5 py-1 text-sm font-semibold" title={t("没有任何承诺引用这些规则。", "No promise refers to these rules.")}>
        {t("未归类", "Unclassified")}
      </h3>
      {rules.map((r) => (
        <RuleLeaf key={r.id} rule={r} on={r.id === at.rule} go={go} />
      ))}
    </section>
  );
}

/** In the outline, before anything is picked: what is violated, then each capability as it is declared. */
function Overview({ map, go }: { map: ProductMap; go: Go }) {
  const t = useT();
  const mark = useMark(map);
  const broken = Object.values(map.rules).filter((r) => r.verdict === "violated");
  return (
    <div className="space-y-4">
      {broken.length > 0 && (
        <section className="card border-destructive/40 p-4">
          <h2 className="mb-1 text-base font-semibold text-destructive">{t(`${broken.length} 条规则被违反`, `${broken.length} rule(s) violated`)}</h2>
          <RuleList rules={broken} mark={mark} go={go} />
        </section>
      )}
      <div className="card divide-y">
        {map.capabilities.map((c, i) => (
          <section key={c.name ?? i} className="space-y-1.5 px-4 py-3">
            <h2 className="text-base font-semibold">{c.name ?? t("没有归入能力的承诺", "Promises without a capability")}</h2>
            {c.description && <p className="text-sm text-muted-foreground">{c.description}</p>}
            {c.promises.map((p) => (
              <button key={p.name} type="button" className="flex w-full items-start gap-2 text-left text-sm hover:text-primary" onClick={() => go({ promise: p.name })}>
                <span className="pt-0.5">
                  <VerdictIcon shown={p.verdict} />
                </span>
                <span className="min-w-0 flex-1">{p.name}</span>
                <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{t(`${p.rules.length} 条规则`, `${p.rules.length} rules`)}</span>
              </button>
            ))}
            {c.promises.length === 0 && <p className="text-sm text-muted-foreground">{t("还没有承诺。", "Nothing is promised yet.")}</p>}
          </section>
        ))}
      </div>
    </div>
  );
}

function RuleList({ rules, mark, go }: { rules: Rule[]; mark: (c: Clause[]) => boolean; go: Go }) {
  return (
    <ul className="divide-y">
      {rules.map((r) => (
        <li key={r.id}>
          <button type="button" className="flex w-full items-center gap-3 py-2 text-left hover:text-primary" onClick={() => go({ rule: r.id })}>
            <span className="min-w-0 flex-1">
              <span className="block text-sm">{r.doc ?? r.name}</span>
              {r.doc && <span className="block font-mono text-xs text-muted-foreground">{r.name}</span>}
            </span>
            <VerdictBadge shown={r.verdict} current={!mark(r.clauses)} />
          </button>
        </li>
      ))}
    </ul>
  );
}

function PromiseView({ promise: p, capability, map, go, navigate }: { promise: Promise_; capability: Capability; map: ProductMap; go: Go; navigate: Navigate }) {
  const t = useT();
  const mark = useMark(map);
  return (
    <article className="card space-y-4 p-5">
      <header className="space-y-2">
        {capability.name && (
          <button type="button" className="text-xs text-primary hover:underline" onClick={() => go({ capability: capability.name ?? undefined, promise: undefined, rule: undefined })}>
            {capability.name}
          </button>
        )}
        <div className="flex items-start gap-3">
          <h2 className="min-w-0 flex-1 text-lg font-semibold">{p.name}</h2>
          <VerdictBadge shown={p.verdict} />
        </div>
        <CountsBar counts={p.counts} />
      </header>
      <dl className="grid max-w-[78ch] gap-x-4 gap-y-2 text-sm sm:grid-cols-[6rem_1fr]">
        {p.rationale && (
          <>
            <dt className="text-muted-foreground">{t("为什么", "Why")}</dt>
            <dd>{p.rationale}</dd>
          </>
        )}
        {p.measure && (
          <>
            <dt className="text-muted-foreground">{t("怎么算做到", "Measure")}</dt>
            <dd>{p.measure}</dd>
          </>
        )}
        {!!p.stakeholders?.length && (
          <>
            <dt className="text-muted-foreground">{t("对谁", "For whom")}</dt>
            <dd>{p.stakeholders.join(t("、", ", "))}</dd>
          </>
        )}
      </dl>
      <section>
        <h3 className="section-title">{t("靠这些规则做到", "Kept by these rules")}</h3>
        <RuleList rules={rulesOf(p, map)} mark={mark} go={go} />
        {p.unknown_rules.map((name) => (
          <p key={name} className="text-sm text-destructive">
            {t(`引用的规则 ${name} 不存在`, `it refers to ${name}, which does not exist`)}
          </p>
        ))}
      </section>
      <InTraces product={map.product} rules={rulesOf(p, map).map((r) => r.name)} navigate={navigate} />
    </article>
  );
}

/** Bounded searches these rules have a part in: another kind of evidence, which changes no verdict (PDR-026). */
function InTraces({ product, rules, navigate }: { product: string; rules: string[]; navigate: Navigate }) {
  const t = useT();
  const { data } = useLoad<{ traces: { searches: { file: string; verdict: string; without: string[]; properties?: { rule: string }[]; counterexamples: { rule: string }[] }[] } }>(`/v1/products/${encodeURIComponent(product)}/traces`);
  const of = (clause: string) => rules.includes(clause.split("/")[0]);
  const found = (data?.traces.searches ?? []).filter((s) => s.without.some(of) || s.counterexamples.some((c) => of(c.rule)) || s.properties?.some((p) => of(p.rule)));
  if (found.length === 0) return null;
  const broken = found.flatMap((s) => s.counterexamples).filter((c) => of(c.rule)).length;
  const left = found.filter((s) => s.without.some(of)).length;
  return (
    <section>
      <h3 className="section-title mb-1">{t("推演", "Traces")}</h3>
      <button type="button" className="text-left text-sm text-primary hover:underline" onClick={() => navigate({ kind: "products", product, tab: "traces" })}>
        {t(`${found.length} 次有界推演用到它`, `${found.length} bounded search(es) have a part of it`)}
        {left > 0 && t(`，其中 ${left} 次故意去掉了它`, `, ${left} with it left out on purpose`)}
        {broken > 0 && t(`；${broken} 个反例`, `; ${broken} counterexample(s)`)}
      </button>
      <p className="text-xs text-muted-foreground">{t("只说明模型在界内的情况，不算验收。", "About the model within its bounds; no acceptance.")}</p>
    </section>
  );
}

function RuleTable({ map, fits, onOpen }: { map: ProductMap; fits: (r: Rule) => boolean; onOpen: (rule: string) => void }) {
  const t = useT();
  const mark = useMark(map);
  const under = new Map<string, { capability: string | null; promise: string }>();
  map.capabilities.forEach((c) => c.promises.forEach((p) => p.rules.forEach((id) => under.has(id) || under.set(id, { capability: c.name, promise: p.name }))));
  return (
    <div className="card">
      <DataTable
        label={t("规则", "Rules")}
        rows={Object.values(map.rules).filter(fits)}
        rowKey={(r) => r.id}
        onOpen={(r) => onOpen(r.id)}
        sorted={[{ id: "verdict", desc: false }]}
        empty={t("没有符合的规则。", "No rule matches.")}
        columns={[
          {
            id: "rule",
            header: t("规则", "Rule"),
            sort: (r) => r.name,
            className: "max-w-96 whitespace-normal",
            cell: (r) => (
              <>
                <span className="block font-mono text-xs font-medium">{r.name}</span>
                {r.doc && <span className="block text-xs text-muted-foreground">{r.doc}</span>}
              </>
            ),
          },
          { id: "verdict", header: t("结论", "Verdict"), sort: (r) => WORST.indexOf(r.verdict), cell: (r) => <VerdictBadge shown={r.verdict} current={!mark(r.clauses)} /> },
          { id: "clauses", header: t("成立的子句", "Clauses that hold"), sort: (r) => r.counts.holds / Math.max(1, r.clauses.length), cell: (r) => <span className="tabular-nums">{`${r.counts.holds} / ${r.clauses.length}`}{r.counts.held_before > 0 && <span className="text-muted-foreground">{t(`，${r.counts.held_before} 条曾经成立`, `, ${r.counts.held_before} held before`)}</span>}</span> },
          { id: "capability", header: t("能力", "Capability"), sort: (r) => under.get(r.id)?.capability ?? "", cell: (r) => under.get(r.id)?.capability ?? "—" },
          { id: "source", header: t("来源", "Source"), sort: (r) => r.source ?? "", cell: (r) => <span className="text-muted-foreground">{r.source ?? "—"}</span> },
        ]}
      />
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

const pairs = (list?: Pair[]) => (list ?? []).map((p) => `${p.path} = ${String(p.value)}`).join("\n");

export function ClauseList({ clauses, mark = false }: { clauses: Clause[]; mark?: boolean }) {
  const t = useT();
  return (
    <ul className="divide-y">
      {clauses.map((c) => (
        <li key={c.id} className="flex items-start gap-3 py-2.5">
          <span className="pt-0.5">
            <VerdictIcon shown={c.shown} />
          </span>
          <div className="min-w-0 flex-1 space-y-0.5">
            <div className="text-sm">
              {clauseTitle(c, t)} <span className="font-mono text-xs text-muted-foreground">{c.id.split("/").slice(1).join("/")}</span>
              {c.else_reject && <span className="ml-1.5 text-xs text-muted-foreground">{t("不满足就拒绝", "else refused")}</span>}
            </div>
            {c.text && <code className="block text-xs wrap-anywhere">{c.text}</code>}
            {c.shown !== "holds" && (
              <p className="text-xs text-muted-foreground">
                {verdictWords(c.shown, t)}
                {stateText(c.state, t) && `${t("：", ": ")}${stateText(c.state, t)}`}
              </p>
            )}
          </div>
          {mark && !c.current && (c.shown === "violated" || c.shown === "unproven") && <span className="text-xs text-warning">{t("旧证据", "old evidence")}</span>}
        </li>
      ))}
    </ul>
  );
}

function RuleView({ rule, map, at, navigate }: { rule: Rule; map: ProductMap; at: At; navigate: Navigate }) {
  const t = useT();
  const mark = useMark(map);
  const file = rule.file.split("/intents/")[1] ?? rule.file;
  const promises = map.capabilities.flatMap((c) => c.promises.filter((p) => p.rules.includes(rule.id)).map((p) => ({ c, p })));
  const sources = recordsIn(rule.source ?? "");
  const acceptance = map.evidence.find((e) => e.file === rule.file)?.acceptance;
  const link = "text-left text-primary hover:underline";
  return (
    <article className="card grid xl:grid-cols-[minmax(0,1fr)_17rem]">
      <div className="min-w-0 space-y-5 p-5">
        <header className="space-y-1">
          <div className="flex items-start gap-3">
            <h2 className="min-w-0 flex-1 text-lg font-semibold">{rule.doc ?? rule.name}</h2>
            <VerdictBadge shown={rule.verdict} current={!mark(rule.clauses)} />
          </div>
          <p className="font-mono text-xs text-muted-foreground">{rule.name}</p>
        </header>
        <section>
          <h3 className="section-title">{t("子句", "Clauses")}</h3>
          <ClauseList clauses={rule.clauses} mark={mark(rule.clauses)} />
        </section>
        {rule.examples.length > 0 && (
          <section className="space-y-3">
            <h3 className="section-title">{t("例子", "Examples")}</h3>
            {rule.examples.map((e, i) => (
              <figure key={i} className="text-sm">
                <figcaption className="mb-1">{e.title ?? rule.name}</figcaption>
                {e.given && (
                  <div className="grid gap-px overflow-hidden rounded-md border bg-border font-mono text-xs sm:grid-cols-2">
                    <pre className="bg-background p-2.5 whitespace-pre-wrap wrap-anywhere">{pairs(e.given)}</pre>
                    <pre className="bg-background p-2.5 whitespace-pre-wrap wrap-anywhere">{pairs(e.expect)}</pre>
                  </div>
                )}
              </figure>
            ))}
          </section>
        )}
      </div>
      <aside className="space-y-5 border-t p-5 text-sm xl:border-t-0 xl:border-l">
        <Part title={t("来源", "Source")}>
          {sources.map((id) => (
            <button key={id} type="button" className={`${link} block font-mono text-xs`} onClick={() => navigate({ kind: "record", product: map.product, id })}>
              {id}
            </button>
          ))}
          {rule.source && sources.length === 0 && <p>{rule.source}</p>}
          <button type="button" className={`${link} block font-mono text-xs break-all`} onClick={() => navigate({ kind: "intent", product: map.product, file, block: rule.name })}>
            {file}
            {rule.line ? `:${rule.line}` : ""}
          </button>
        </Part>
        <Part title={t("实现", "Implementation")}>
          {rule.implementation?.map((i) => (
            <div key={`${i.binding} ${i.call}`} className="space-y-0.5">
              <code className="block text-xs wrap-anywhere">{i.call || t("（绑定里没有写调用）", "(the binding names no call)")}</code>
              <p className="font-mono text-xs break-all text-muted-foreground">
                {i.binding}
                {i.adapter && ` · ${i.adapter}`}
              </p>
            </div>
          ))}
          {!rule.implementation?.length && <p className="text-muted-foreground">{rule.kind === "intent" ? t("还没有接到实现上：验收绑定里没有它。", "Not connected to an implementation: no acceptance binding has it.") : t("它说的是状态，不是一个操作，没有单独的入口。", "It is about states, not an operation, and has no entry of its own.")}</p>}
        </Part>
        <Part title={t("证据", "Evidence")}>
          {acceptance ? (
            <>
              <p>
                {acceptance.check} · {formatTime(acceptance.at)}
              </p>
              <p className="text-muted-foreground">
                {t("提交 ", "commit ")}
                <span className="font-mono text-xs">{acceptance.commit.slice(0, 10)}</span>
                {acceptance.dirty && t("（工作区有改动）", " (with changes)")}
              </p>
              {acceptance.reasons.length > 0 && (
                <div className="text-muted-foreground">
                  <p>{t("不适用于现在：", "Not about what is there now:")}</p>
                  <Misfits reasons={acceptance.reasons} />
                </div>
              )}
              {!acceptance.run_id.startsWith("t-") && (
                <button type="button" className={`${link} font-mono text-xs break-all`} onClick={() => navigate({ kind: "pipeline", runId: acceptance.run_id })}>
                  {acceptance.run_id}
                </button>
              )}
            </>
          ) : (
            <p className="text-muted-foreground">{t("还没有验收过这个需求文件。", "This requirement file was never verified.")}</p>
          )}
          {rule.kind !== "intent" && <p className="text-xs text-muted-foreground">{t("安全规则与定理由 intent check 在模型上证明，验收不执行它们。", "Safety rules and theorems are proved on the model by intent check; acceptance does not run them.")}</p>}
        </Part>
        <InTraces product={map.product} rules={[rule.name]} navigate={navigate} />
        {promises.length > 0 && (
          <Part title={t("支撑的承诺", "Promises it carries")}>
            {promises.map(({ p }) => (
              <button key={p.name} type="button" className={`${link} block`} onClick={() => navigate({ ...at, rule: undefined, promise: p.name })}>
                {p.name}
              </button>
            ))}
          </Part>
        )}
        {rule.tasks.length > 0 && (
          <Part title={t("相关任务", "Tasks")}>
            {rule.tasks.map((task) => (
              <button key={task.id} type="button" className={`${link} block`} onClick={() => navigate({ kind: "task", product: map.product, taskId: task.id })}>
                {task.title}
              </button>
            ))}
          </Part>
        )}
      </aside>
    </article>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h3 className="section-title mb-1">{title}</h3>
      <div className="space-y-1.5">{children}</div>
    </section>
  );
}
