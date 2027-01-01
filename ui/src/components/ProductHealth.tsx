import { Facts } from "./Facts";
import type { ProductHealthReport } from "../hooks/useApi";
import { useT } from "../i18n/t";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

/** In what state the documents of a product are, as the engine judges it (ADR-022). Never green: it is no acceptance. */
export function ProductHealth({ health }: { health: ProductHealthReport }) {
  const t = useT();
  const levels: Record<string, [BadgeVariant, string]> = {
    good: ["neutral", t("良好", "good")],
    warn: ["warning", t("有欠账", "needs work")],
    critical: ["danger", t("有严重问题", "serious")],
  };
  const [look, word] = levels[health.health] ?? ["neutral", health.health];
  const broken = health.broken_refs + health.unresolved_intents.length;
  // The engine's hints name a missing PRODUCT.md, and not this one.
  const hints = health.has_architecture_md ? health.hints : [...health.hints, t("缺 ARCHITECTURE.md", "ARCHITECTURE.md missing")];
  return (
    <section aria-label={t("文档健康度", "Documents")} className="space-y-3">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">{t("文档健康度", "Documents")}</span>
        <Badge variant={look}>{word}</Badge>
        <span className="text-xs text-muted-foreground">{t("只看文档齐不齐，不代表规则验收过", "About the documents; it does not say that the rules were verified")}</span>
      </p>
      <Facts
        facts={[
          { label: t("任务", "Tasks"), value: health.task_count },
          { label: t("规则", "Rules"), value: health.rule_count ?? "—" },
          { label: t("没核对过的任务", "Tasks never verified"), value: health.unverified_tasks, tone: health.unverified_tasks > 0 ? "warning" : undefined },
          { label: t("断掉的引用", "Broken references"), value: broken, tone: broken > 0 ? "warning" : undefined },
        ]}
      />
      {hints.length > 0 && (
        <ul className="list-disc space-y-0.5 pl-5 text-sm text-muted-foreground">
          {hints.map((h) => (
            <li key={h}>{h}</li>
          ))}
        </ul>
      )}
    </section>
  );
}
