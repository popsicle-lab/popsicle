import { CheckCircle2, XCircle } from "lucide-react";
import { MarkdownWithMermaid } from "../components/MarkdownWithMermaid";
import { Loading } from "../components/Loading";
import { StatusBadge } from "../components/StatusBadge";
import type { DocFull } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";

/** One stage document on a page of its own. */
export function DocumentView({ docId }: { docId: string }) {
  const t = useT();
  const { data: doc, error } = useLoad<DocFull>(`/v1/docs/${encodeURIComponent(docId)}/content`);
  if (error) return <div className="page"><div className="error-box">{error}</div></div>;
  if (!doc) return <div className="page"><div className="card"><Loading rows={10} /></div></div>;
  return (
    <div className="page space-y-4">
      <header className="space-y-2">
        <h1 className="page-title">{doc.title}</h1>
        <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <StatusBadge status={doc.status} />
          {doc.check_passed ? (
            <span className="inline-flex items-center gap-1 text-success">
              <CheckCircle2 className="size-3.5" /> {t("文档检查通过", "doc check passed")}
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 text-destructive">
              <XCircle className="size-3.5" /> {t("文档检查没过", "doc check failed")}
            </span>
          )}
          <span>{doc.doc_type}</span>
          <span className="font-mono break-all">{doc.file_path}</span>
        </div>
      </header>
      <article className="card p-6">
        <MarkdownWithMermaid content={doc.body.replace(/^---[\s\S]*?\n---\n/, "")} />
      </article>
    </div>
  );
}
