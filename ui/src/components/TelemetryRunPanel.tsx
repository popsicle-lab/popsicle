import { createElement, useMemo, useState, type ReactNode } from "react";
import { Activity, AlertTriangle, Bot, Check, ChevronDown, ChevronRight, FileCheck2, Layers, Sparkles, X } from "lucide-react";
import type { TelemetryRunDetail, TelemetrySpan } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useLocale } from "../i18n/LocaleContext";
import { buildCoverageFlowMermaid, buildSpanSequenceMermaid, formatDurationMs, pickDisplayAttributes, spanKindLabel } from "../lib/telemetryDiagrams";
import { Loading } from "./Loading";
import { MermaidRenderer } from "./MermaidRenderer";
import { Badge } from "@/components/ui/badge";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

function SpanIcon({ span }: { span: string }) {
  const Icon = spanIcon(span);
  return createElement(Icon, { className: "size-3.5 shrink-0 text-muted-foreground" });
}

function spanIcon(span: string) {
  if (span === "gen_ai.chat") return Bot;
  if (span === "popsicle.run.score") return Sparkles;
  if (span === "popsicle.doc.check") return FileCheck2;
  if (span.startsWith("popsicle.stage")) return Layers;
  return Activity;
}

/** What the agents of a run reported: shown closed, it is background. */
export function TelemetryRunPanel({ runId }: { runId: string }) {
  const { m } = useLocale();
  const { data, error } = useLoad<TelemetryRunDetail>(`/v1/telemetry/runs/${encodeURIComponent(runId)}`);
  const [open, setOpen] = useState(false);
  const report = data?.report;
  if (error) return <div className="error-box">{error}</div>;
  if (!report) return <div className="card"><Loading rows={2} /></div>;
  const nothing = report.status === "degraded" || report.span_count === 0;
  const Arrow = open ? ChevronDown : ChevronRight;
  return (
    <section className="card">
      <button type="button" className="flex w-full items-center gap-2 px-4 py-3 text-left text-sm" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Arrow className="size-4 text-muted-foreground" />
        <span className="font-medium">{m.telemetry.title}</span>
        <span className="text-xs text-muted-foreground">{report.span_count} spans</span>
        <Badge variant={nothing ? "warning" : "success"} className="ml-auto">
          {nothing ? m.telemetry.noData : m.telemetry.statusOk}
        </Badge>
      </button>
      {open && <div className="border-t p-4">{nothing ? <p className="text-sm text-muted-foreground">{m.telemetry.emptyHint}</p> : <Detail detail={data} />}</div>}
    </section>
  );
}

function Detail({ detail: { report, spans } }: { detail: TelemetryRunDetail }) {
  const { m } = useLocale();
  const coverage = report.agent_coverage;
  const sequence = useMemo(() => buildSpanSequenceMermaid(spans), [spans]);
  const flow = useMemo(() => buildCoverageFlowMermaid(coverage), [coverage]);
  const longest = Math.max(1, ...report.stages.map((s) => s.duration_ms ?? 0));
  const facts: [string, ReactNode][] = [
    [m.telemetry.spans, report.span_count],
    [m.telemetry.stages, report.stages.length],
    [m.telemetry.docChecks, `${report.doc_checks.passed}/${report.doc_checks.total}`],
    [m.telemetry.gaps, coverage.gaps.length],
  ];
  const skills = Object.entries(report.doc_checks.by_skill);
  return (
    <Tabs defaultValue="overview">
      <TabsList>
        <TabsTrigger value="overview">{m.telemetry.tabOverview}</TabsTrigger>
        <TabsTrigger value="timeline">{m.telemetry.tabTimeline}</TabsTrigger>
        <TabsTrigger value="sequence">{m.telemetry.tabSequence}</TabsTrigger>
        <TabsTrigger value="spans">{m.telemetry.tabSpans}</TabsTrigger>
      </TabsList>
      <TabsContent value="overview" className="space-y-4 pt-2">
        <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          {facts.map(([label, value]) => (
            <div key={label}>
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="text-lg font-semibold tabular-nums">{value}</dd>
            </div>
          ))}
        </dl>
        <div className="grid gap-4 lg:grid-cols-2">
          <div>
            <h4 className="section-title">{m.telemetry.agentCoverage}</h4>
            <MermaidRenderer chart={flow} className="overflow-x-auto" />
            <ul className="mt-2 space-y-1 font-mono text-xs">
              {(
                [
                  ["gen_ai.chat", coverage.gen_ai_chat],
                  ["popsicle.decision", coverage.decision],
                ] as const
              ).map(([name, there]) => (
                <li key={name} className="flex items-center gap-1.5">
                  {there ? <Check className="size-3.5 text-success" /> : <X className="size-3.5 text-muted-foreground" />}
                  {name}
                </li>
              ))}
            </ul>
          </div>
          <div>
            <h4 className="section-title">{m.telemetry.docBySkill}</h4>
            <ul className="space-y-1 text-xs">
              {skills.length === 0 && <li className="text-muted-foreground">—</li>}
              {skills.map(([skill, n]) => (
                <li key={skill} className="flex gap-2">
                  <span className="flex-1 font-mono">{skill}</span>
                  <span className="text-success">✓ {n.passed}</span>
                  {n.failed > 0 && <span className="text-destructive">✗ {n.failed}</span>}
                </li>
              ))}
            </ul>
          </div>
        </div>
        {coverage.gaps.length > 0 && (
          <div>
            <h4 className="section-title flex items-center gap-1.5 text-warning">
              <AlertTriangle className="size-3.5" /> {m.telemetry.gapsTitle}
            </h4>
            <ul className="space-y-1 text-xs">
              {coverage.gaps.map((g) => (
                <li key={g.doc_id} className="flex flex-wrap gap-2">
                  <code>{g.doc_id}</code>
                  <span className="text-muted-foreground">{g.skill}</span>
                  <span className="text-warning">{g.missing.join(", ")}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </TabsContent>
      <TabsContent value="timeline" className="space-y-2 pt-2">
        {report.stages.length === 0 && <p className="text-sm text-muted-foreground">{m.telemetry.noStages}</p>}
        {report.stages.map((s) => (
          <div key={s.name} className="grid grid-cols-[9rem_1fr_6rem] items-center gap-3 text-xs">
            <span className="truncate font-medium" title={s.skill ?? undefined}>
              {s.name}
            </span>
            <span className="h-2 rounded-full bg-muted">
              <span className={`block h-full rounded-full ${s.completed ? "bg-success" : "bg-primary"}`} style={{ width: `${((s.duration_ms ?? 0) / longest) * 100}%` }} />
            </span>
            <span className="text-right text-muted-foreground tabular-nums">{formatDurationMs(s.duration_ms)}</span>
          </div>
        ))}
      </TabsContent>
      <TabsContent value="sequence" className="pt-2">
        {sequence ? <MermaidRenderer chart={sequence} className="overflow-x-auto" /> : <p className="text-sm text-muted-foreground">{m.telemetry.emptyHint}</p>}
      </TabsContent>
      <TabsContent value="spans" className="divide-y pt-2">
        {spans.map((span, i) => (
          <SpanRow key={`${span.ts}-${i}`} span={span} />
        ))}
      </TabsContent>
    </Tabs>
  );
}

function SpanRow({ span }: { span: TelemetrySpan }) {
  const took = span["popsicle.duration_ms"];
  return (
    <details className="py-1.5 text-xs">
      <summary className="flex cursor-pointer items-center gap-2">
        <SpanIcon span={span.span} />
        <span className="font-mono text-primary">{span.span}</span>
        <span className="flex-1 text-muted-foreground">{spanKindLabel(span.span)}</span>
        {took && <span className="text-muted-foreground tabular-nums">{formatDurationMs(Number(took))}</span>}
        <span className="text-muted-foreground tabular-nums">{span.ts}</span>
      </summary>
      <dl className="mt-1 grid grid-cols-[auto_1fr] gap-x-4 gap-y-0.5 pl-5.5">
        {pickDisplayAttributes(span).map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="text-muted-foreground">{k.replace(/^popsicle\./, "")}</dt>
            <dd className="break-all">{v}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}
