import { useMemo, useState } from "react";
import { Background, Controls, MarkerType, Position, ReactFlow, type Edge, type Node } from "@xyflow/react";
import type { Page } from "../app/router";
import { useT } from "../i18n/t";
import type { Lifecycle, ProductMap, Transition } from "../lib/productMap";
import { ClauseList } from "./ProductMapView";

const ENTRY = "·entry";

/** States left to right by how many transitions they are from the start. */
function layout(l: Lifecycle, picked: string | null): { nodes: Node[]; edges: Edge[] } {
  const depth = new Map<string, number>();
  let open = l.states.filter((s) => s.initial).map((s) => s.name);
  if (!open.length && l.states[0]) open = [l.states[0].name];
  for (let d = 0; open.length; d++) {
    open.forEach((s) => depth.set(s, d));
    open = [...new Set(l.transitions.filter((t) => t.from && open.includes(t.from) && t.to && !depth.has(t.to)).map((t) => t.to as string))];
  }
  const last = Math.max(0, ...depth.values()) + 1;
  const rows = new Map<number, number>();
  const nodes: Node[] = l.states.map((s) => {
    const x = depth.get(s.name) ?? last;
    const y = rows.get(x) ?? 0;
    rows.set(x, y + 1);
    return {
      id: s.name,
      position: { x: 140 + x * 230, y: y * 110 + (x % 2) * 30 },
      data: { label: s.name },
      sourcePosition: Position.Right,
      targetPosition: Position.Left,
      style: {
        width: 130,
        padding: 8,
        fontSize: 12,
        borderRadius: s.initial ? 20 : 8,
        border: `${s.terminal ? 3 : 1.5}px ${s.reachable ? "solid" : "dashed"} ${s.reachable ? "var(--accent)" : "var(--text-muted)"}`,
        background: "var(--bg-secondary)",
        color: "var(--text-primary)",
      },
    };
  });
  if (l.transitions.some((t) => t.kind === "entry")) {
    nodes.push({ id: ENTRY, position: { x: 0, y: 12 }, data: { label: "" }, sourcePosition: Position.Right, style: { width: 14, height: 14, padding: 0, borderRadius: 7, background: "var(--text-muted)", border: "none" } });
  }
  const edges = l.transitions
    .map((t, i): Edge | null => {
      const source = t.kind === "entry" ? ENTRY : t.from;
      if (!source || !t.to) return null;
      const on = picked === String(i);
      return {
        id: String(i),
        source,
        target: t.to,
        label: t.condition ? `${t.operation} [${t.condition}]` : t.operation,
        markerEnd: { type: MarkerType.ArrowClosed },
        style: on ? { stroke: "var(--accent)", strokeWidth: 2 } : undefined,
        labelStyle: { fontSize: 10.5, fill: "var(--text-primary)" },
        labelBgStyle: { fill: "var(--bg-primary)" },
      };
    })
    .filter((e): e is Edge => e !== null);
  return { nodes, edges };
}

export function LifecycleView({ map, setPage }: { map: ProductMap; setPage: (p: Page) => void }) {
  const t = useT();
  const missing = map.missing.find((m) => m.what === "lifecycles");
  if (missing) return <div className="card empty">{missing.why}</div>;
  if (!map.lifecycles.length) return <div className="card empty">{t("需求里没有声明生命周期。", "The requirements declare no lifecycle.")}</div>;
  return (
    <div className="space-y-4">
      {map.lifecycles.map((l) => (
        <LifecycleCard key={l.id} lifecycle={l} map={map} setPage={setPage} />
      ))}
    </div>
  );
}

function LifecycleCard({ lifecycle, map, setPage }: { lifecycle: Lifecycle; map: ProductMap; setPage: (p: Page) => void }) {
  const t = useT();
  const [picked, setPicked] = useState<string | null>(null);
  const flow = useMemo(() => layout(lifecycle, picked), [lifecycle, picked]);
  const transition: Transition | undefined = picked === null ? undefined : lifecycle.transitions[Number(picked)];
  const stuck = lifecycle.states.filter((s) => !s.reachable).map((s) => s.name);
  return (
    <section className="card p-4">
      <h3 className="font-mono text-[13.5px] font-semibold">{lifecycle.id}</h3>
      <p className="text-[12px] text-[var(--text-muted)]">
        {t("圆角为初态，粗框为终态；点一条转移看条件与证据。", "Rounded: initial. Thick: terminal. Pick a transition for its conditions and evidence.")}
        {stuck.length > 0 && ` ${t("到不了：", "Unreachable: ")}${stuck.join(", ")}`}
      </p>
      <div className="mt-2 h-[300px] rounded-md border border-[var(--border)]">
        <ReactFlow nodes={flow.nodes} edges={flow.edges} onEdgeClick={(_, e) => setPicked(e.id)} fitView fitViewOptions={{ maxZoom: 1 }} colorMode="dark" nodesDraggable={false} nodesConnectable={false} proOptions={{ hideAttribution: true }}>
          <Background color="var(--border)" gap={16} />
          <Controls showInteractive={false} position="bottom-right" className="graph-flow-controls" />
        </ReactFlow>
      </div>
      <div className="mt-3 grid gap-4 lg:grid-cols-2">
        <div className="divide-y divide-[var(--border)]">
          {lifecycle.transitions.map((tr, i) => (
            <button key={i} type="button" onClick={() => setPicked(String(i))} className={`row-interactive flex w-full items-center gap-2 px-2 py-1.5 text-left text-[12.5px] ${picked === String(i) ? "bg-[var(--bg-hover)]" : ""}`}>
              <span className="w-44 shrink-0">
                {tr.from ?? (tr.kind === "entry" ? t("新建", "new") : t("任意", "any"))} → {tr.to ?? t("说不清", "not said")}
              </span>
              <span className="min-w-0 flex-1 truncate font-mono text-[11.5px]">{tr.operation}</span>
              {tr.condition && <span className="truncate text-[11px] text-[var(--text-muted)]">{tr.condition}</span>}
            </button>
          ))}
        </div>
        {transition && (
          <div>
            <button type="button" className="font-mono text-[12.5px] underline" onClick={() => setPage({ kind: "products", product: map.product, tab: "map", rule: transition.rule })}>
              {transition.operation}
            </button>
            {transition.condition && (
              <p className="text-[12px]">
                {t("条件：", "When: ")}
                <code>{transition.condition}</code>
              </p>
            )}
            {transition.reason && <p className="text-[12px] text-[var(--text-muted)]">{transition.reason}</p>}
            <ClauseList clauses={transition.evidence.map((c) => map.rules[transition.rule]?.clauses.find((full) => full.id === c.id) ?? c)} />
          </div>
        )}
      </div>
    </section>
  );
}
