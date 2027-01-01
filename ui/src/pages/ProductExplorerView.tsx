import { Loading } from "../components/Loading";
import { useMemo, useState } from "react";
import { Background, Controls, MarkerType, ReactFlow, type Edge, type Node } from "@xyflow/react";
import type { Page, ProductTab } from "../app/router";
import { ProductHealthPanel } from "../components/ProductHealthPanel";
import { TaskDetailPanel } from "../components/TaskDetailPanel";
import { CountsBar, VerdictBadge } from "../components/Verdict";
import type { ProductHealthReport, TaskNode } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { Segmented } from "../components/Segmented";
import { useDark } from "../lib/theme";
import { useT } from "../i18n/t";
import type { ProductMap, ProductSummary } from "../lib/productMap";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { LifecycleView } from "./LifecycleView";
import { ProductMapView } from "./ProductMapView";
import { SpecChangesView } from "./SpecChangesView";
import { TracesView } from "./TracesView";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

const JOURNEY_ORDER = ["onboarding", "daily-ops", "troubleshooting", "admin", "lifecycle"];

const JOURNEY_LABELS: Record<string, [string, string]> = {
  onboarding: ["上手", "Onboarding"],
  "daily-ops": ["日常", "Daily ops"],
  troubleshooting: ["排障", "Troubleshooting"],
  admin: ["管理", "Admin"],
  lifecycle: ["生命周期", "Lifecycle"],
};

interface Props {
  setPage: (p: Page) => void;
  product?: string;
  tab?: ProductTab;
  taskId?: string;
  rule?: string;
}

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
export function ProductExplorerView(props: Props) {
  return props.product ? <Product {...props} product={props.product} /> : <Products setPage={props.setPage} />;
}

function Products({ setPage }: { setPage: (p: Page) => void }) {
  const t = useT();
  const [layout, setLayout] = useState<"cards" | "table">("cards");
  const { data, error } = useLoad<{ products: ProductSummary[] }>("/v1/views/products");
  const open = (product: string) => setPage({ kind: "products", product });
  return (
    <div className="page space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="page-title">{t("产品", "Products")}</h1>
        <Segmented
          label={t("显示方式", "Layout")}
          value={layout}
          onChange={setLayout}
          options={[
            { value: "cards", label: t("卡片", "Cards") },
            { value: "table", label: t("表格", "Table") },
          ]}
        />
      </div>
      {error && <div className="error-box">{error}</div>}
      {!data && !error && <div className="card"><Loading /></div>}
      {data?.products.length === 0 && <div className="card empty">{t("还没有产品。", "No products yet.")}</div>}
      {data && layout === "cards" && (
        <div className="grid gap-3 md:grid-cols-2">
          {data.products.map((p) => (
            <button key={p.product} type="button" onClick={() => open(p.product)} className="card card-interactive flex flex-col items-stretch justify-start gap-2 p-4 text-left">
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="text-base font-semibold">{p.name ?? p.product}</div>
                  {p.name && <div className="font-mono text-xs text-muted-foreground">{p.product}</div>}
                </div>
                {!p.why && <VerdictBadge shown={p.verdict} current={p.current} />}
              </div>
              {p.why ? (
                <p className="text-sm text-muted-foreground">{p.why}</p>
              ) : (
                <>
                  {p.summary && <p className="text-sm text-muted-foreground">{p.summary}</p>}
                  {p.capabilities.length > 0 && (
                    <div className="flex flex-wrap gap-1.5">
                      {p.capabilities.map((c) => (
                        <Badge key={c.name} variant={c.promises ? "outline" : "neutral"} title={t(`${c.promises} 条承诺`, `${c.promises} promise(s)`)}>
                          {c.name}
                          {!c.promises && t(" · 还没有承诺", " · nothing promised")}
                        </Badge>
                      ))}
                    </div>
                  )}
                  <CountsBar counts={p.counts} />
                  <div className="text-xs text-muted-foreground">
                    {t(`${p.promises} 条承诺 · ${p.rules} 条规则`, `${p.promises} promises · ${p.rules} rules`)}
                    {p.unclassified > 0 && t(` · ${p.unclassified} 条未归类`, ` · ${p.unclassified} unclassified`)}
                  </div>
                </>
              )}
            </button>
          ))}
        </div>
      )}
      {data && layout === "table" && (
        <div className="card overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="text-xs text-muted-foreground">
              <tr>
                {[t("产品", "Product"), t("能力", "Capabilities"), t("承诺", "Promises"), t("规则", "Rules"), t("结论", "Verdict"), t("子句", "Clauses")].map((h) => (
                  <th key={h} className="px-3 py-2 font-medium">
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {data.products.map((p) => (
                <tr key={p.product} className="row-interactive cursor-pointer" onClick={() => open(p.product)}>
                  <td className="px-3 py-2">{p.name ?? p.product}</td>
                  {p.why ? (
                    <td className="px-3 py-2 text-muted-foreground" colSpan={5}>
                      {p.why}
                    </td>
                  ) : (
                    <>
                      <td className="px-3 py-2">{p.capabilities.length}</td>
                      <td className="px-3 py-2">{p.promises}</td>
                      <td className="px-3 py-2">{p.rules}</td>
                      <td className="px-3 py-2">
                        <VerdictBadge shown={p.verdict} current={p.current} />
                      </td>
                      <td className="px-3 py-2">
                        <CountsBar counts={p.counts} />
                      </td>
                    </>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function Product({ setPage, product, tab = "map", taskId, rule }: Props & { product: string }) {
  const t = useT();
  const path = `/v1/products/${encodeURIComponent(product)}`;
  const { data, error } = useLoad<{ map: ProductMap }>(`${path}/map`);
  const { data: health } = useLoad<ProductHealthReport>(`${path}/health`);
  const map = data?.map;
  const go = (next: Partial<Extract<Page, { kind: "products" }>>) => setPage({ kind: "products", product, tab, ...next });
  const tabs: { id: ProductTab; label: string }[] = [
    { id: "map", label: t("承诺与证据", "Promises") },
    { id: "states", label: t("状态", "States") },
    { id: "traces", label: t("推演", "Traces") },
    { id: "changes", label: t("规格变更", "Changes") },
    { id: "tasks", label: t("任务", "Tasks") },
  ];
  const old = map?.evidence.filter((e) => e.acceptance && !e.acceptance.current).length ?? 0;
  const never = map?.evidence.filter((e) => !e.acceptance).length ?? 0;
  return (
    <div className="page space-y-4" style={{ maxWidth: 1280 }}>
      <div>
        <Button type="button" variant="ghost" size="sm" className="px-0 text-sm" onClick={() => setPage({ kind: "products" })}>
          ← {t("全部产品", "All products")}
        </Button>
        <div className="flex flex-wrap items-center gap-3">
          <h1 className="page-title">{map?.name ?? product}</h1>
          {map && <VerdictBadge shown={map.verdict} current={!old} />}
        </div>
        {map?.summary && <p className="text-sm text-muted-foreground">{map.summary}</p>}
        {map && (
          <div className="mt-2 max-w-2xl space-y-1">
            <CountsBar counts={map.counts} />
            <p className="text-xs text-muted-foreground">
              {t("当前提交 ", "current commit ")}
              <span className="font-mono">{map.head.commit?.slice(0, 10) ?? "—"}</span>
              {map.head.dirty && t("（工作区有改动）", " (with changes)")} · {map.tool}
              {old > 0 && t(` · ${old} 个需求文件的结论来自别的提交`, ` · ${old} file(s) verified on another commit`)}
              {never > 0 && t(` · ${never} 个从未验收`, ` · ${never} never verified`)}
            </p>
          </div>
        )}
        {map?.missing.map((m) => (
          <p key={m.what} className="mt-1 text-xs text-warning">
            {m.what === "product" ? t("看不到产品名称与摘要：", "No product name and summary: ") : t("看不到生命周期：", "No lifecycles: ")}
            {m.why}
          </p>
        ))}
        {map && map.errors.length > 0 && <div className="error-box mt-2">{map.errors.map((e) => `${e.file}: ${JSON.stringify(e.error)}`).join("; ")}</div>}
      </div>
      <Tabs value={tab} onValueChange={(v) => go({ tab: v as ProductTab, rule: undefined, taskId: undefined })}>
        <TabsList>
          {tabs.map((x) => (
            <TabsTrigger key={x.id} value={x.id} className="px-3">
              {x.label}
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>
      {error && (tab === "map" || tab === "states") && <div className="error-box">{error}</div>}
      {!map && !error && (tab === "map" || tab === "states") && <div className="card"><Loading /></div>}
      {tab === "map" && map && <ProductMapView map={map} selected={rule} onSelect={(id) => go({ rule: id })} setPage={setPage} />}
      {tab === "states" && map && <LifecycleView map={map} setPage={setPage} />}
      {tab === "traces" && <TracesView product={product} setPage={setPage} />}
      {tab === "changes" && <SpecChangesView product={product} setPage={setPage} />}
      {tab === "tasks" && (
        <>
          {health && <ProductHealthPanel health={health} />}
          <Tasks product={product} taskId={taskId} onSelect={(id) => go({ taskId: id })} setPage={setPage} />
        </>
      )}
    </div>
  );
}

function Tasks({ product, taskId: selectedTaskId, onSelect: setSelectedTaskId, setPage }: { product: string; taskId?: string; onSelect: (id: string) => void; setPage: (p: Page) => void }) {
  const t = useT();
  const { data, error } = useLoad<{ nodes: TaskNode[] }>(`/v1/graph/tasks?product=${encodeURIComponent(product)}`);
  const [graph, setGraph] = useState(false);
  const dark = useDark();
  const tasks = useMemo(() => data?.nodes ?? [], [data]);
  const journeyGroups = useMemo(() => groupByJourney(tasks), [tasks]);
  const flow = useMemo(() => layoutProductTasks(tasks), [tasks]);
  const sortedStages = [...JOURNEY_ORDER.filter((s) => journeyGroups.has(s)), ...[...journeyGroups.keys()].filter((s) => !JOURNEY_ORDER.includes(s))];
  if (error) return <div className="error-box">{error}</div>;
  return (
    <>
      <Button type="button" variant="outline" size="sm" onClick={() => setGraph((v) => !v)}>
        {graph ? t("列表", "List") : t("依赖图", "Graph")}
      </Button>
      {graph ? (
        <div className="card h-[520px] overflow-hidden">
          <ReactFlow
            nodes={flow.nodes}
            edges={flow.edges}
            onNodeClick={(_, n) => {
              setGraph(false);
              setSelectedTaskId(n.id);
            }}
            colorMode={dark ? "dark" : "light"}
            fitView
            fitViewOptions={{ padding: 0.2 }}
            proOptions={{ hideAttribution: true }}
          >
            <Background color="var(--border)" gap={16} />
            <Controls showInteractive={false} position="bottom-right" />
          </ReactFlow>
        </div>
      ) : (
        <div className="grid items-start gap-3 min-[900px]:grid-cols-[17rem_minmax(0,1fr)]">
          <div className="card">
            <div className="space-y-3 p-2">
              {sortedStages.map((stage) => (
                <div key={stage}>
                  <p className="section-title px-2 pt-1">
                    {t(...(JOURNEY_LABELS[stage] ?? [stage, stage]))}
                  </p>
                  {(journeyGroups.get(stage) ?? []).map((task) => (
                    <button
                      key={task.task_id}
                      type="button"
                      onClick={() => setSelectedTaskId(task.task_id)}
                      className={`block w-full rounded-md px-2 py-1.5 text-left text-sm hover:bg-muted ${selectedTaskId === task.task_id ? "bg-primary/10" : ""}`}
                    >
                      <span className="font-mono text-xs text-primary">
                        {task.task_id}
                      </span>
                      <span className="mt-0.5 line-clamp-2 block text-foreground">
                        {task.title}
                      </span>
                    </button>
                  ))}
                </div>
              ))}
              {tasks.length === 0 && (
                <p className="empty">{t("这个产品还没有任务文档。", "No tasks in this product.")}</p>
              )}
            </div>
          </div>
          <div className="card min-w-0">
            <div className="p-4">
              {selectedTaskId ? (
                <TaskDetailPanel
                  product={product}
                  taskId={selectedTaskId}
                  setPage={setPage}
                />
              ) : (
                <div className="flex h-full flex-col items-center justify-center gap-2 p-8 text-center">
                  <p className="text-sm font-medium text-muted-foreground">
                    {t("选择任务查看详情", "Pick a task")}
                  </p>
                  <p className="max-w-xs text-xs text-muted-foreground">
                    {t("左侧按旅程阶段分组。", "Grouped by journey stage.")}
                  </p>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </>
  );
}
