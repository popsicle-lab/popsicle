import { useEffect, useId, useMemo, useState } from "react";
import mermaid from "mermaid";
import { useT } from "../i18n/t";
import { useDark } from "../lib/theme";
import { sanitizeMermaidChart } from "../lib/mermaidSanitize";

interface Props {
  chart: string;
  className?: string;
}

export function MermaidRenderer({ chart, className }: Props) {
  const id = useId().replace(/:/g, "");
  const t = useT();
  const dark = useDark();
  const [svg, setSvg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const safeChart = useMemo(() => sanitizeMermaidChart(chart), [chart]);

  useEffect(() => {
    let cancelled = false;
    setSvg(null);
    setError(null);
    mermaid.initialize({ startOnLoad: false, theme: dark ? "dark" : "neutral", securityLevel: "loose" });
    mermaid
      .render(`mmd-${id}`, safeChart)
      .then(({ svg: rendered }) => {
        if (!cancelled) setSvg(rendered);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [safeChart, id, dark]);

  if (error) {
    return (
      <div className={className}>
        <p className="text-destructive text-sm mb-2">
          {t("图画不出来：", "The diagram could not be drawn: ")}{error}
        </p>
        <pre className="text-xs bg-background p-3 rounded border overflow-auto">
          {chart}
        </pre>
      </div>
    );
  }

  if (!svg) {
    return (
      <div className={`text-muted-foreground text-sm ${className ?? ""}`}>
        {t("正在画图…", "Drawing…")}
      </div>
    );
  }

  return (
    <div
      className={className}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
