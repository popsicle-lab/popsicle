import { useState } from "react";
import { completeStage, type InboxItem } from "../hooks/useApi";
import { useT } from "../i18n/t";
import { problem } from "../lib/api";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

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
      setError(problem(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{t("审批阶段", "Approve stage")}</DialogTitle>
          <DialogDescription>
            <span className="font-mono">{item.issue_key}</span> · {item.title}
          </DialogDescription>
        </DialogHeader>
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
          <dt className="text-muted-foreground">{t("阶段", "Stage")}</dt>
          <dd className="font-medium">{item.stage}</dd>
          {item.detail && (
            <>
              <dt className="text-muted-foreground">{t("文档", "Document")}</dt>
              <dd>
                <a className="font-mono text-primary hover:underline" href={`/docs/${encodeURIComponent(item.detail)}`}>
                  {item.detail}
                </a>
              </dd>
            </>
          )}
        </dl>
        <p className="note">
          {t(
            "等同于 CLI 的 pipeline stage complete --confirm：阶段的门禁会照常执行，失败则不会完成。",
            "Same as pipeline stage complete --confirm in the CLI: the stage's gates still run, and it does not complete if they fail."
          )}
        </p>
        {error && <div role="alert" className="error-box">{error}</div>}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("取消", "Cancel")}
          </Button>
          <Button disabled={busy} onClick={() => void approve()}>
            {busy ? t("执行门禁中…", "Running gates…") : t("审批并完成", "Approve & complete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
