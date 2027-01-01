import { useMemo, useState } from "react";
import { ArrowLeft, Search } from "lucide-react";
import { Background, Controls, MarkerType, ReactFlow, type Edge, type Node } from "@xyflow/react";
import type { Navigate, Page, ProductTab } from "../../app/router";
import { DataTable } from "../../components/DataTable";
import { Facts } from "../../components/Facts";
import { Loading } from "../../components/Loading";
import { SearchHits } from "../../components/SearchHits";
import { Segmented } from "../../components/Segmented";
import { CountsBar, VerdictBadge } from "../../components/Verdict";
import type { ProductHealthReport, TaskNode } from "../../hooks/useApi";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { reasonText } from "../../lib/reason";
import type { ProductMap, ProductSummary } from "../../lib/productMap";
import { useDark } from "../../lib/theme";
import { ProductCards } from "./CapabilityCards";
import { LifecycleView } from "./LifecycleView";
import { PromiseMap } from "./PromiseMap";
import { Records } from "./Records";
import { SpecChangesView } from "./SpecChangesView";
import { TracesView } from "./TracesView";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";

type At = Extract<Page, { kind: "products" }>;

const JOURNEY_ORDER = ["onboarding", "daily-ops", "troubleshooting", "admin", "lifecycle"];

const JOURNEY_LABELS: Record<string, [string, string]> = {
  onboarding: ["上手", "Onboarding"],
  "daily-ops": ["日常", "Daily ops"],
  troubleshooting: ["排障", "Troubleshooting"],
  admin: ["管理", "Admin"],
  lifecycle: ["生命周期", "Lifecycle"],
};

function groupByJourney(nodes: TaskNode[]): Map<string, TaskNode[]> {
  const map = new Map<string, TaskNode[]>();
  for (const n of nodes) {
    const stage = n.journey_stage || "other";
    map.set(stage, [...(map.get(stage) ?? []), n]);
  }
  return map;
}

function layoutProductTasks(nodes: TaskNode[]): { nodes: Node[]; edges: Edge[] } {
  const byStage = groupByJourney(nodes);
  const stages = [
    ...JOURNEY_ORDER.filter((s) => byStage.has(s)),
    ...[...byStage.keys()].filter((s) => !JOURNEY_ORDER.includes(s)),
  ];
  const flowNodes: Node[] = [];
  stages.forEach((stage, si) => {
    (byStage.get(stage) ?? []).forEach((task, i) => {
      flowNodes.push({
        id: task.task_id,
        position: { x: si * 220, y: i * 90 },
        data: { label: `${task.task_id}\n${task.title}`, task },
        style: {
          width: 180,
          padding: 8,
          fontSize: 10,
          borderRadius: 8,
          border: "2px solid var(--primary)",
          background: "var(--sidebar)",
          color: "var(--foreground)",
          whiteSpace: "pre-wrap",
        },
      });
    });
  });
  const edges: Edge[] = [];
  for (const task of nodes) {
    for (const next of task.related_next_tasks) {
      edges.push({
        id: `${task.task_id}->${next}`,
        source: task.task_id,
        target: next,
        markerEnd: { type: MarkerType.ArrowClosed },
      });
    }
  }
  return { nodes: flowNodes, edges };
}

/** Every product, or one: what it promises and what of it is verified. */
export function Products({ page, navigate }: { page: At; navigate: Navigate }) {
  return page.product ? <Product key={page.product} at={page} product={page.product} navigate={navigate} /> : <All at={page} navigate={navigate} />;
}

function All({ at, navigate }: { at: At; navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ products: ProductSummary[] }>("/v1/views/products");
  const order = ["violated", "unproven", "no_evidence", "held_before", "holds"];
  return (
    <div className="page space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="page-title">{t("产品", "Products")}</h1>
        <Segmented
          label={t("显示方式", "Layout")}
          value={at.view === "table" ? "table" : "cards"}
          onChange={(v) => navigate({ ...at, view: v === "table" ? "table" : undefined }, true)}
          options={[
            { value: "cards", label: t("卡片", "Cards") },
            { value: "table", label: t("表格", "Table") },
          ]}
        />
      </div>
      <div className="relative">
        <Search aria-hidden className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
        <Input
          type="search"
          className="h-10 bg-card pl-9"
          value={at.find ?? ""}
          onChange={(e) => navigate({ ...at, find: e.target.value || undefined }, true)}
          placeholder={t("在全部产品里搜规则、承诺、任务、决策…", "Search rules, promises, tasks and decisions of every product…")}
          aria-label={t("搜索规格", "Search the specs")}
        />
      </div>
      {at.find?.trim() ? (
        <SearchHits query={at.find} navigate={navigate} />
      ) : (
        <>
          {error && <div className="error-box">{error}</div>}
          {!data && !error && (
            <div className="card">
              <Loading />
            </div>
          )}
          {data && at.view !== "table" && <ProductCards products={data.products} navigate={navigate} />}
          {data && at.view === "table" && (
            <div className="card">
              <DataTable
                label={t("产品", "Products")}
                rows={data.products}
                rowKey={(p) => p.product}
                onOpen={(p) => navigate({ kind: "products", product: p.product })}
                empty={t("还没有产品。", "No products yet.")}
                columns={[
                  {
                    id: "product",
                    header: t("产品", "Product"),
                    sort: (p) => p.name ?? p.product,
                    className: "whitespace-normal",
                    cell: (p) => (
                      <>
                        <span className="block text-base font-medium">{p.name ?? p.product}</span>
                        <span className="block max-w-[60ch] text-xs text-muted-foreground">{p.why ?? p.summary ?? (p.capabilities.map((c) => c.name).join(" · ") || p.product)}</span>
                      </>
                    ),
                  },
                  { id: "verdict", header: t("结论", "Verdict"), sort: (p) => order.indexOf(p.verdict ?? ""), cell: (p) => (p.why ? "—" : <VerdictBadge shown={p.verdict} current={p.current} />) },
                  { id: "clauses", header: t("子句", "Clauses"), className: "min-w-72", cell: (p) => (p.why ? "—" : <CountsBar counts={p.counts} />) },
                  { id: "promises", header: t("承诺", "Promises"), sort: (p) => p.promises ?? 0, className: "text-right", cell: (p) => <span className="tabular-nums">{p.promises ?? "—"}</span> },
                  { id: "rules", header: t("规则", "Rules"), sort: (p) => p.rules ?? 0, className: "text-right", cell: (p) => <span className="tabular-nums">{p.rules ?? "—"}</span> },
                ]}
              />
            </div>
          )}
        </>
      )}
    </div>
  );
}

function Product({ at, product, navigate }: { at: At; product: string; navigate: Navigate }) {
  const t = useT();
  const tab = at.tab ?? "map";
  const { data, error } = useLoad<{ map: ProductMap }>(`/v1/products/${encodeURIComponent(product)}/map`);
  const map = data?.map;
  const tabs: { id: ProductTab; label: string }[] = [
    { id: "map", label: t("承诺与证据", "Promises") },
    { id: "records", label: t("决策", "Decisions") },
    { id: "tasks", label: t("任务", "Tasks") },
    { id: "states", label: t("状态", "States") },
    { id: "traces", label: t("推演", "Traces") },
    { id: "changes", label: t("规格变更", "Changes") },
  ];
  const stale = map?.evidence.flatMap((e) => (e.acceptance && !e.acceptance.current ? [e.acceptance] : [])) ?? [];
  const old = stale.length;
  // The same few reasons for most files: each once.
  const why = [...new Set(stale.flatMap((a) => a.reasons).map((r) => reasonText(t, r, r.code)))];
  const never = map?.evidence.filter((e) => !e.acceptance).length ?? 0;
  const mapped = tab === "map" || tab === "states";
  return (
    <div className="page space-y-4">
      <header className="space-y-2">
        <Button variant="ghost" size="sm" className="-ml-2.5" onClick={() => navigate({ kind: "products" })}>
          <ArrowLeft /> {t("全部产品", "All products")}
        </Button>
        <div className="flex flex-wrap items-center gap-3">
          <h1 className="page-title">{map?.name ?? product}</h1>
          {map && <VerdictBadge shown={map.verdict} />}
          {map && (
            <div className="min-w-72 flex-1 sm:max-w-lg">
              <CountsBar counts={map.counts} />
            </div>
          )}
        </div>
        {map && (map.counts.violated > 0 || map.counts.unproven > 0) && (
          <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
            {(["violated", "unproven"] as const).map((v) => {
              const n = Object.values(map.rules).filter((x) => x.verdict === v).length;
              const words = v === "violated" ? t(`${n} 条规则被违反`, `${n} rule(s) violated`) : t(`${n} 条规则未证明`, `${n} rule(s) unproven`);
              return (
                n > 0 && (
                  <button key={v} type="button" className={`hover:underline ${v === "violated" ? "text-destructive" : "text-warning"}`} onClick={() => navigate({ kind: "products", product, verdict: v })}>
                    {words}
                  </button>
                )
              );
            })}
          </p>
        )}
        {map?.summary && <p className="max-w-[78ch] text-sm text-muted-foreground">{map.summary}</p>}
        {map && (old > 0 || never > 0 || map.head.dirty) && (
          <p className="text-xs text-muted-foreground">
            {old > 0 && t(`${old} 个需求文件的证据不适用于现在的 ${map.head.commit?.slice(0, 7)}：${why.slice(0, 3).join("；")}。通过的显示为“曾经成立”，重新验收后才算成立。`, `The evidence of ${old} file(s) is not about the current ${map.head.commit?.slice(0, 7)}: ${why.slice(0, 3).join("; ")}. What passed is shown as “held before” until it is verified again. `)}
            {never > 0 && t(`${never} 个从未验收。`, `${never} were never verified. `)}
            {map.head.dirty && t("工作区有没提交的改动。", "The checkout has changes that are not committed.")}
          </p>
        )}
        {map?.missing.map((m) => (
          <p key={m.what} className="text-xs text-warning">
            {m.what === "product" ? t("看不到产品名称与摘要：", "No product name and summary: ") : t("看不到生命周期：", "No lifecycles: ")}
            {m.why}
          </p>
        ))}
        {map && map.errors.length > 0 && <div className="error-box">{map.errors.map((e) => `${e.file}: ${JSON.stringify(e.error)}`).join("\n")}</div>}
      </header>
      <Tabs value={tab} onValueChange={(v) => navigate({ kind: "products", product, tab: v as ProductTab })}>
        <div className="overflow-x-auto">
          <TabsList>
            {tabs.map((x) => (
              <TabsTrigger key={x.id} value={x.id} className="px-3">
                {x.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </div>
      </Tabs>
      {mapped && error && <div className="error-box">{error}</div>}
      {mapped && !map && !error && (
        <div className="card">
          <Loading rows={8} />
        </div>
      )}
      {tab === "map" && map && <PromiseMap map={map} at={at} navigate={navigate} />}
      {tab === "records" && <Records product={product} navigate={navigate} />}
      {tab === "tasks" && <Tasks product={product} navigate={navigate} />}
      {tab === "states" && map && <LifecycleView map={map} setPage={navigate} />}
      {tab === "traces" && <TracesView product={product} setPage={navigate} />}
      {tab === "changes" && <SpecChangesView product={product} setPage={navigate} />}
    </div>
  );
}

function Tasks({ product, navigate }: { product: string; navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ nodes: TaskNode[] }>(`/v1/graph/tasks?product=${encodeURIComponent(product)}`);
  const { data: health } = useLoad<ProductHealthReport>(`/v1/products/${encodeURIComponent(product)}/health`);
  const [view, setView] = useState<"list" | "graph">("list");
  const dark = useDark();
  const tasks = useMemo(() => data?.nodes ?? [], [data]);
  const groups = useMemo(() => groupByJourney(tasks), [tasks]);
  const flow = useMemo(() => layoutProductTasks(tasks), [tasks]);
  const stages = [...JOURNEY_ORDER.filter((s) => groups.has(s)), ...[...groups.keys()].filter((s) => !JOURNEY_ORDER.includes(s))];
  const open = (taskId: string) => navigate({ kind: "task", product, taskId });
  const broken = health ? health.broken_refs + health.unresolved_intents.length : 0;
  if (error) return <div className="error-box">{error}</div>;
  if (!data) {
    return (
      <div className="card">
        <Loading rows={8} />
      </div>
    );
  }
  return (
    <div className="space-y-4">
      {health && (
        <Facts
          facts={[
            { label: t("任务", "Tasks"), value: health.task_count },
            { label: t("规则", "Rules"), value: health.rule_count ?? "—" },
            { label: t("没核对过的任务", "Tasks never verified"), value: health.unverified_tasks, tone: health.unverified_tasks > 0 ? "warning" : undefined },
            { label: t("断掉的引用", "Broken references"), value: broken, tone: broken > 0 ? "warning" : undefined },
          ]}
        />
      )}
      {!!health?.hints.length && (
        <ul className="list-disc space-y-0.5 pl-5 text-sm text-muted-foreground">
          {health.hints.map((h) => (
            <li key={h}>{h}</li>
          ))}
        </ul>
      )}
      <div className="flex justify-end">
        <Segmented
          label={t("显示方式", "Layout")}
          value={view}
          onChange={setView}
          options={[
            { value: "list", label: t("列表", "List") },
            { value: "graph", label: t("依赖图", "Graph") },
          ]}
        />
      </div>
      {view === "graph" ? (
        <div className="card h-[520px] overflow-hidden">
          <ReactFlow nodes={flow.nodes} edges={flow.edges} onNodeClick={(_, n) => open(n.id)} colorMode={dark ? "dark" : "light"} fitView fitViewOptions={{ padding: 0.2 }} proOptions={{ hideAttribution: true }}>
            <Background color="var(--border)" gap={16} />
            <Controls showInteractive={false} position="bottom-right" />
          </ReactFlow>
        </div>
      ) : (
        <div className="grid items-start gap-4 md:grid-cols-2">
          {stages.map((stage) => (
            <section key={stage} className="card p-3">
              <h2 className="px-2 pb-1 text-base font-semibold">
                {t(...(JOURNEY_LABELS[stage] ?? [stage, stage]))} <span className="text-sm font-normal text-muted-foreground tabular-nums">{groups.get(stage)?.length}</span>
              </h2>
              {(groups.get(stage) ?? []).map((task) => (
                <button key={task.task_id} type="button" className="menu-item w-full text-left" onClick={() => open(task.task_id)}>
                  <span className="min-w-0 flex-1">{task.title}</span>
                  <span className="shrink-0 font-mono text-xs text-muted-foreground">{task.task_id}</span>
                </button>
              ))}
            </section>
          ))}
          {tasks.length === 0 && <p className="card empty">{t("这个产品还没有任务文档。", "No tasks in this product.")}</p>}
        </div>
      )}
    </div>
  );
}
