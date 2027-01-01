import { useState } from "react";
import { AlertTriangle, CheckCircle2, ChevronDown, ChevronUp, FileText } from "lucide-react";
import { useT } from "../i18n/t";
import type { ProductHealthReport } from "../hooks/useApi";
import { Badge } from "@/components/ui/badge";

interface Props {
  health: ProductHealthReport;
}

function healthIcon(level: string) {
  if (level === "critical") {
    return <AlertTriangle size={16} className="text-destructive" />;
  }
  if (level === "warn") {
    return <AlertTriangle size={16} className="text-warning" />;
  }
  return <CheckCircle2 size={16} className="text-success" />;
}

export function ProductHealthPanel({ health }: Props) {
  const t = useT();
  const [expanded, setExpanded] = useState(true);
  const word: Record<string, string> = { ok: t("良好", "good"), warn: t("有欠账", "needs work"), critical: t("有严重问题", "serious") };

  return (
    <section className="card overflow-hidden">
      <button
        type="button"
        className="flex w-full items-center justify-between gap-2 p-4 text-left transition-colors hover:bg-background"
        onClick={() => setExpanded((v) => !v)}
        aria-expanded={expanded}
        aria-controls="product-health-details"
      >
        <h3 className="text-sm font-semibold">{t("文档健康度", "Documents")}</h3>
        <span className="flex items-center gap-2 text-xs text-muted-foreground">
          <span className="flex items-center gap-1.5">
            {healthIcon(health.health)}
            {word[health.health] ?? health.health}
          </span>
          {!expanded && (
            <span className="hidden text-xs sm:inline">
              {t(`${health.task_count} 个任务 · ${health.rule_count ?? "?"} 条规则`, `${health.task_count} tasks · ${health.rule_count ?? "?"} rules`)}
            </span>
          )}
          {expanded ? (
            <ChevronUp size={16} aria-hidden />
          ) : (
            <ChevronDown size={16} aria-hidden />
          )}
        </span>
      </button>
      {expanded && (
        <div
          id="product-health-details"
          className="space-y-3 border-t px-4 pb-4 pt-3"
        >
          <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
            <Stat label={t("任务", "Tasks")} value={health.task_count} />
            <Stat label={t("规则", "Rules")} value={health.rule_count ?? "?"} />
            <Stat
              label={t("未验证的任务", "Unverified tasks")}
              value={health.unverified_tasks}
              warn={health.unverified_tasks > 0}
            />
            <Stat
              label={t("断掉的引用", "Broken references")}
              value={health.broken_refs + health.unresolved_intents.length}
              warn={health.broken_refs + health.unresolved_intents.length > 0}
            />
          </div>
          <div className="flex flex-wrap gap-1.5">
            {health.journey_stages.map((s) => (
              <Badge key={s} variant="outline">
                {s}
              </Badge>
            ))}
          </div>
          <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
            <span className="flex items-center gap-1">
              <FileText size={12} />
              PRODUCT.md {health.has_product_md ? "✓" : t("缺失", "missing")}
            </span>
            <span className="flex items-center gap-1">
              <FileText size={12} />
              ARCHITECTURE.md {health.has_architecture_md ? "✓" : t("缺失", "missing")}
            </span>
          </div>
          {health.hints.length > 0 && (
            <ul className="space-y-1 text-xs text-muted-foreground">
              {health.hints.map((h) => (
                <li key={h} className="flex gap-2">
                  <span className="text-warning">·</span>
                  {h}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  );
}

function Stat({
  label,
  value,
  warn,
}: {
  label: string;
  value: number | string;
  warn?: boolean;
}) {
  return (
    <div className="rounded-md border bg-background px-2.5 py-2">
      <div className="text-xs text-muted-foreground">
        {label}
      </div>
      <div
        className={`text-base font-semibold ${warn ? "text-warning" : ""}`}
      >
        {value}
      </div>
    </div>
  );
}
