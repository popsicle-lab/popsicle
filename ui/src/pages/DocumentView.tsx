import { Loading } from "../components/Loading";
import { Reader } from "../components/Reader";
import { StatusBadge } from "../components/StatusBadge";
import type { DocFull } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { Badge } from "@/components/ui/badge";

/** One stage document on a page of its own. */
export function DocumentView({ docId }: { docId: string }) {
  const t = useT();
  const { data: doc, error } = useLoad<DocFull>(`/v1/docs/${encodeURIComponent(docId)}/content`);
  return (
    <div className="page">
      {error && <div className="error-box">{error}</div>}
      {!doc && !error && (
        <div className="card">
          <Loading rows={10} />
        </div>
      )}
      {doc && (
        <Reader
          title={doc.title}
          about={
            <>
              <span className="font-mono">{doc.id}</span>
              <StatusBadge status={doc.status} />
              <Badge variant={doc.check_passed ? "success" : "danger"}>{doc.check_passed ? t("文档检查通过", "doc check passed") : t("文档检查没过", "doc check failed")}</Badge>
              <span>{doc.doc_type}</span>
              <span className="font-mono break-all">{doc.file_path}</span>
            </>
          }
          content={doc.body}
        />
      )}
    </div>
  );
}
