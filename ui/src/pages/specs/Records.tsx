import { useState } from "react";
import type { Navigate } from "../../app/router";
import { DataTable } from "../../components/DataTable";
import { Loading } from "../../components/Loading";
import { Reader } from "../../components/Reader";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import type { DecisionRecord } from "../../lib/specs";
import { Badge, type BadgeVariant } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";

const tone = (status: string): BadgeVariant => (/^accepted/i.test(status) ? "success" : /^(proposed|draft)/i.test(status) ? "warning" : "neutral");

/** The decisions of a product, newest first. */
export function Records({ product, navigate }: { product: string; navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ records: DecisionRecord[] }>(`/v1/products/${encodeURIComponent(product)}/records`);
  const [find, setFind] = useState("");
  const words = find.toLowerCase().split(/\s+/).filter(Boolean);
  const rows = data?.records.filter((r) => words.every((w) => `${r.id} ${r.title}`.toLowerCase().includes(w))) ?? [];
  if (error) return <div className="error-box">{error}</div>;
  if (!data) {
    return (
      <div className="card">
        <Loading rows={8} />
      </div>
    );
  }
  return (
    <div className="space-y-3">
      <div className="flex items-center gap-3">
        <Input type="search" className="w-72" value={find} onChange={(e) => setFind(e.target.value)} placeholder={t("找编号或标题…", "Find a number or title…")} aria-label={t("找编号或标题", "Find a number or title")} />
        <span className="text-xs text-muted-foreground tabular-nums">{t(`${rows.length} 份`, `${rows.length} record(s)`)}</span>
      </div>
      <div className="card">
        <DataTable
          label={t("决策记录", "Decision records")}
          rows={rows}
          rowKey={(r) => r.file}
          onOpen={(r) => navigate({ kind: "record", product: r.product, id: r.id })}
          empty={find ? t("没有符合的决策。", "No record matches.") : t("这个产品还没有决策记录。", "This product has no decision records.")}
          columns={[
            {
              id: "title",
              header: t("决策", "Decision"),
              sort: (r) => r.title,
              className: "whitespace-normal",
              cell: (r) => (
                <>
                  {r.title}
                  {!r.product && (
                    <Badge variant="outline" className="ml-2">
                      {t("全局", "every product")}
                    </Badge>
                  )}
                </>
              ),
            },
            { id: "id", header: t("编号", "Number"), sort: (r) => r.id, cell: (r) => <span className="font-mono text-xs">{r.id}</span> },
            { id: "status", header: t("状态", "Status"), sort: (r) => r.status, cell: (r) => <Badge variant={tone(r.status)}>{r.status.split(/[（(]/)[0].trim() || "—"}</Badge> },
            { id: "date", header: t("日期", "Date"), sort: (r) => r.date, cell: (r) => <span className="text-muted-foreground tabular-nums">{r.date || "—"}</span> },
          ]}
        />
      </div>
    </div>
  );
}

/** What a source such as PDR-018 stands for; every record with that number. */
export function RecordPage({ product, id, navigate }: { product: string; id: string; navigate: Navigate }) {
  const t = useT();
  const { data, error } = useLoad<{ records: (DecisionRecord & { body: string })[] }>(`/v1/files/records?product=${encodeURIComponent(product)}&id=${encodeURIComponent(id)}`);
  const back = product ? { label: t("全部决策", "All decisions"), go: () => navigate({ kind: "products", product, tab: "records" }) } : { label: t("全部产品", "All products"), go: () => navigate({ kind: "products" }) };
  return (
    <div className="page space-y-10">
      {error && <div className="error-box">{error}</div>}
      {!data && !error && (
        <div className="card">
          <Loading rows={10} />
        </div>
      )}
      {data && data.records.length > 1 && (
        <p className="note">
          {t(`${data.records.length} 份记录都用了编号 ${id}，下面全部列出：`, `${data.records.length} records have the number ${id}; all of them follow: `)}
          {data.records.map((r) => r.title).join(t("；", "; "))}
        </p>
      )}
      {data?.records.map((r, i) => (
        <Reader
          key={r.file}
          back={i === 0 ? back : undefined}
          title={r.title}
          about={
            <>
              <span className="font-mono">{r.id}</span>
              <Badge variant={tone(r.status)}>{r.status.split(/[（(]/)[0].trim()}</Badge>
              <span>{r.date}</span>
              <span className="font-mono break-all">{r.file}</span>
            </>
          }
          content={r.body}
        />
      ))}
    </div>
  );
}
