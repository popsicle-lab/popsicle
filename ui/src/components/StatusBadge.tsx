import { useLocale } from "../i18n/LocaleContext";
import { issueStatusLabel } from "../lib/issueLabels";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

const TONE: Record<string, BadgeVariant> = {
  review: "warning",
  approved: "success",
  completed: "success",
  done: "success",
  ready: "info",
  in_progress: "info",
  blocked: "danger",
  error: "danger",
  cancelled: "danger",
};

export function StatusBadge({ status }: { status: string }) {
  const { m } = useLocale();
  return <Badge variant={TONE[status] ?? "neutral"}>{issueStatusLabel(status, m)}</Badge>;
}

/** Hollow: not started; filled: under way; green: done. Always next to words that say the same. */
export function StatusDot({ status }: { status: "open" | "active" | "done" }) {
  const look = { open: "border-muted-foreground", active: "border-primary bg-primary", done: "border-success bg-success" }[status];
  return <span aria-hidden className={`size-2 shrink-0 rounded-full border-[1.5px] ${look}`} />;
}
