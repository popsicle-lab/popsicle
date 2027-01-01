import { useLocale } from "../i18n/LocaleContext";
import { issueTypeLabel } from "../lib/issueLabels";
import { Badge, type BadgeVariant } from "@/components/ui/badge";

const TONE: Record<string, BadgeVariant> = { product: "info", technical: "neutral", bug: "danger", idea: "violet" };

export function IssueTypeBadge({ type }: { type: string }) {
  const { m } = useLocale();
  return <Badge variant={TONE[type] ?? "outline"}>{issueTypeLabel(type, m)}</Badge>;
}
