import { useEffect, useMemo, useRef } from "react";
import { ArrowLeft } from "lucide-react";
import { backLabel, type Navigate, type Page } from "../../app/router";
import { Loading } from "../../components/Loading";
import type { IntentFileFull } from "../../hooks/useApi";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { blockOf, tokens } from "../../lib/intentTokens";
import { Button } from "@/components/ui/button";

interface Props {
  product: string;
  file: string;
  block?: string;
  returnTo?: Page;
  navigate: Navigate;
}

/** A requirement file as it is written, at one of its rules. */
export function SourcePage({ product, file, block, returnTo, navigate }: Props) {
  const t = useT();
  const { data, error } = useLoad<IntentFileFull>(`/v1/files/intent?product=${encodeURIComponent(product)}&file=${encodeURIComponent(file)}`);
  const lines = useMemo(() => data?.content.replace(/\n$/, "").split("\n") ?? [], [data]);
  const range = useMemo(() => (block ? blockOf(lines, block) : null), [lines, block]);
  const first = useRef<HTMLDivElement>(null);
  useEffect(() => {
    first.current?.scrollIntoView({ block: "center" });
  }, [range]);
  const back = returnTo ?? { kind: "products", product, tab: "map", rule: block && `products/${product}/intents/${file}#${block}` };
  return (
    <div className="page space-y-4">
      <Button variant="ghost" size="sm" className="-ml-2.5" onClick={() => navigate(back)}>
        <ArrowLeft /> {block && !returnTo ? t(`回到 ${block}`, `Back to ${block}`) : backLabel(returnTo, t)}
      </Button>
      <h1 className="page-title">
        <span className="font-mono">{file}</span> <span className="text-base font-normal text-muted-foreground">{product}</span>
      </h1>
      {error && <div className="error-box">{error}</div>}
      {block && data && !range && <p className="note">{t(`这个文件里没有 ${block}。`, `${block} is not in this file.`)}</p>}
      {!data && !error && (
        <div className="card">
          <Loading rows={12} />
        </div>
      )}
      {data && (
        <div className="card overflow-x-auto py-3 font-mono text-xs leading-relaxed">
          {lines.map((line, i) => {
            const on = !!range && i >= range[0] && i <= range[1];
            return (
              <div key={i} ref={range && i === range[0] ? first : undefined} className={`flex min-w-fit border-l-2 pr-4 ${on ? "border-primary bg-primary/10" : "border-transparent"}`}>
                <span aria-hidden className="w-12 shrink-0 pr-4 text-right text-muted-foreground tabular-nums select-none">
                  {i + 1}
                </span>
                <code className="whitespace-pre">
                  {tokens(line).map((token, j) => (
                    <span key={j} className={token.look ?? undefined}>
                      {token.text}
                    </span>
                  ))}
                  {line === "" && " "}
                </code>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
