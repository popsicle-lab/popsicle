import { CopyCommand } from "./CopyCommand";
import { reasonText, type Reason } from "../lib/reason";
import { useT } from "../i18n/t";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

/** Where a delivery is, as `next`, `wrapup` and `topic show` have it (PDR-032). */
export interface DeliveryStep {
  phase: string;
  why: string;
  reason: Reason;
  command: string | null;
  outward: boolean;
  waits: boolean;
}

const PHASE: Record<string, [string, string, BadgeVariant]> = {
  unfinished: ["进行中", "under way", "info"],
  unknown: ["不知道", "not known", "warning"],
  committing: ["有没提交的改动", "not committed", "warning"],
  verifying: ["待合验", "to be verified", "warning"],
  reverifying: ["待重新合验", "to be verified again", "warning"],
  pushing: ["待推送", "to be pushed", "warning"],
  opening: ["待建 PR", "needs a pull request", "warning"],
  checking: ["等检查", "waits for checks", "info"],
  reviewing: ["等审批", "waits for a review", "info"],
  merging: ["等合并", "waits for the merge", "info"],
  deciding: ["等决定", "waits for a decision", "info"],
  closing: ["待收尾", "to be closed", "info"],
  delivered: ["已交付", "delivered", "success"],
};

export function PhaseBadge({ phase }: { phase: string }) {
  const t = useT();
  const [zh, en, look] = PHASE[phase] ?? [phase, phase, "neutral" as const];
  return <Badge variant={look}>{t(zh, en)}</Badge>;
}

/** Before the user's word nobody should run it. */
export function OutwardNote() {
  const t = useT();
  return <span className="text-xs text-warning">{t("会改动远端，先得到用户同意", "leaves this machine: the user has to agree first")}</span>;
}

export function DeliveryStepView({ step, directory }: { step: DeliveryStep; directory?: string }) {
  const t = useT();
  const local = step.command && directory && !step.command.startsWith("popsicle ");
  return (
    <div className="space-y-1.5 rounded-md bg-muted/60 p-3">
      <p className="flex flex-wrap items-center gap-2">
        <PhaseBadge phase={step.phase} />
        <span className="min-w-0 flex-1 wrap-anywhere">{reasonText(t, step.reason, step.why)}</span>
      </p>
      {step.command && (
        <p className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-muted-foreground">{step.waits ? t("再看一次：", "Look again: ") : t("下一步：", "Next: ")}</span>
          <CopyCommand command={local ? `cd '${directory}' && ${step.command}` : step.command} />
          {step.outward && <OutwardNote />}
        </p>
      )}
    </div>
  );
}
