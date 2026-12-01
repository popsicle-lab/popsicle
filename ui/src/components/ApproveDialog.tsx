import { useState } from "react";
import { ShieldCheck, X } from "lucide-react";
import { completeStage, type InboxItem } from "../hooks/useApi";
import { useT } from "../i18n/t";

interface Props {
  item: InboxItem;
  onClose: () => void;
  onDone: () => void;
}

/** Web approval = `pipeline stage complete <stage> --confirm`; gates still run (ADR-041 D3). */
export function ApproveDialog({ item, onClose, onDone }: Props) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const approve = async () => {
    setBusy(true);
    setError(null);
    try {
      await completeStage(item.run_id, item.stage, true);
      onDone();
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="dialog" onMouseDown={(e) => e.stopPropagation()} role="dialog">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <span className="grid h-8 w-8 place-items-center rounded-[var(--radius-sm)] bg-[var(--accent-muted)] text-[var(--accent)]">
              <ShieldCheck className="h-4 w-4" />
            </span>
            <div>
              <div className="text-[15px] font-semibold">{t("审批阶段", "Approve stage")}</div>
              <div className="text-[12px] text-[var(--text-secondary)]">
                <span className="font-mono">{item.issue_key}</span> · {item.title}
              </div>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="mt-4 space-y-2 text-[13px]">
          <div className="flex justify-between">
            <span className="text-[var(--text-secondary)]">{t("阶段", "Stage")}</span>
            <span className="font-medium">{item.stage}</span>
          </div>
          {item.detail && (
            <div className="flex justify-between">
              <span className="text-[var(--text-secondary)]">{t("文档", "Document")}</span>
              <a className="link font-mono" href={`/docs/${encodeURIComponent(item.detail)}`}>
                {item.detail}
              </a>
            </div>
          )}
          <p className="note">
            {t(
              "等同于 CLI 的 pipeline stage complete --confirm：阶段的门禁会照常执行，失败则不会完成。",
              "Same as pipeline stage complete --confirm in the CLI: the stage's gates still run, and it does not complete if they fail."
            )}
          </p>
          {error && <div className="error-box">{error}</div>}
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" className="btn btn-secondary" onClick={onClose}>
            {t("取消", "Cancel")}
          </button>
          <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void approve()}>
            {busy ? t("执行门禁中…", "Running gates…") : t("审批并完成", "Approve & complete")}
          </button>
        </div>
      </div>
    </div>
  );
}
