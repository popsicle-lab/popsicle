import { useEffect, useMemo, useState } from "react";
import { CircleDot, FileText, Home, LayoutList, Plus, Settings, ShieldCheck, Workflow, Boxes, Layers, Server, GitMerge, HelpCircle, BarChart3 } from "lucide-react";
import type { Page } from "./router";
import { listIssues, getInbox, type InboxItem, type IssueInfo } from "../hooks/useApi";
import { useT } from "../i18n/t";
import { HIT_ICON, kindWords } from "../components/SearchHits";
import { pageOf, useSpecSearch } from "../lib/specs";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";

interface Props {
  open: boolean;
  onClose: () => void;
  navigate: (p: Page) => void;
  onCreateIssue: () => void;
  onApprove: (item: InboxItem) => void;
}

interface Entry {
  id: string;
  group: string;
  label: string;
  hint?: string;
  icon: typeof Home;
  run: () => void;
}

/** ⌘K: jump anywhere, create an issue, approve a waiting stage (ADR-041 D1). */
export function CommandPalette({ open, onClose, navigate, onCreateIssue, onApprove }: Props) {
  const t = useT();
  const [query, setQuery] = useState("");
  const [issues, setIssues] = useState<IssueInfo[]>([]);
  const [inbox, setInbox] = useState<InboxItem[]>([]);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    listIssues().then(setIssues).catch(() => setIssues([]));
    getInbox().then(setInbox).catch(() => setInbox([]));
  }, [open]);

  const entries = useMemo<Entry[]>(() => {
    const go = (p: Page) => () => navigate(p);
    const base: Entry[] = [
      { id: "nav-home", group: t("跳转", "Go to"), label: t("首页", "Home"), icon: Home, run: go({ kind: "home" }) },
      { id: "nav-runs", group: t("跳转", "Go to"), label: "Runs", icon: Workflow, run: go({ kind: "runs" }) },
      { id: "nav-issues", group: t("跳转", "Go to"), label: "Issues", icon: LayoutList, run: go({ kind: "issues" }) },
      { id: "nav-specs", group: t("跳转", "Go to"), label: t("产品", "Products"), icon: FileText, run: go({ kind: "products" }) },
      { id: "nav-topics", group: t("跳转", "Go to"), label: t("议题", "Topics"), icon: Layers, run: go({ kind: "topics" }) },
      { id: "nav-decisions", group: t("跳转", "Go to"), label: t("决定", "Decisions"), icon: HelpCircle, run: go({ kind: "decisions" }) },
      { id: "nav-metrics", group: t("跳转", "Go to"), label: t("度量", "Metrics"), icon: BarChart3, run: go({ kind: "metrics" }) },
      { id: "nav-mainline", group: t("跳转", "Go to"), label: t("主干", "Mainline"), icon: GitMerge, run: go({ kind: "mainline" }) },
      { id: "nav-machines", group: t("跳转", "Go to"), label: t("机器与队列", "Machines"), icon: Server, run: go({ kind: "machines" }) },
      { id: "nav-packs", group: t("跳转", "Go to"), label: t("技能包", "Packs"), icon: Boxes, run: go({ kind: "packs" }) },
      { id: "nav-settings", group: t("跳转", "Go to"), label: t("设置", "Settings"), icon: Settings, run: go({ kind: "settings" }) },
      { id: "act-create", group: t("操作", "Actions"), label: t("新建 Issue", "Create issue"), icon: Plus, run: onCreateIssue },
    ];
    for (const item of inbox.filter((i) => i.kind === "approval")) {
      base.push({
        id: `approve-${item.run_id}-${item.stage}`,
        group: t("操作", "Actions"),
        label: t(`审批 ${item.issue_key} · ${item.stage}`, `Approve ${item.issue_key} · ${item.stage}`),
        hint: item.title,
        icon: ShieldCheck,
        run: () => onApprove(item),
      });
    }
    const keyNum = (k: string) => Number(k.split("-").pop()) || 0;
    const ordered = [...issues].sort(
      (a, b) => Number(b.status === "in_progress") - Number(a.status === "in_progress") || keyNum(b.key) - keyNum(a.key)
    );
    for (const i of ordered) {
      base.push({
        id: `issue-${i.key}`,
        group: "Issues",
        label: `${i.key}  ${i.title}`,
        hint: i.status,
        icon: CircleDot,
        run: i.active_run_id ? go({ kind: "pipeline", runId: i.active_run_id }) : go({ kind: "issues", selectedKey: i.key }),
      });
    }
    return base;
  }, [issues, inbox, navigate, onCreateIssue, onApprove, t]);

  const q = query.trim().toLowerCase();
  const filtered = (q ? entries.filter((e) => `${e.label} ${e.hint ?? ""}`.toLowerCase().includes(q)) : entries.filter((e) => e.group !== "Issues" || entries.indexOf(e) < 16)).slice(0, 40);

  const specs = useSpecSearch(query.trim().length > 1 ? query : "", 12);
  const hits: Entry[] = (specs.data?.hits ?? []).map((h, i) => ({
    id: `spec-${i}-${h.id}`,
    group: kindWords(t, h.kind),
    label: h.kind === "rule" && h.about ? `${h.name}  ${h.about}` : h.name,
    hint: h.kind === "task" || h.kind === "decision" ? h.id : h.product,
    icon: HIT_ICON[h.kind],
    run: () => navigate(pageOf(h)),
  }));
  if (specs.data?.more) {
    hits.push({
      id: "spec-more",
      group: t("更多", "More"),
      label: t(`还有 ${specs.data.more} 条匹配，到产品页看全部`, `${specs.data.more} more match; see all of them`),
      icon: FileText,
      run: () => navigate({ kind: "products", find: query.trim() }),
    });
  }
  const all = [...filtered, ...hits];
  const groups = [...new Set(all.map((e) => e.group))];

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent showCloseButton={false} className="top-[12vh] translate-y-0 p-0 sm:max-w-2xl">
        <DialogTitle className="sr-only">{t("命令面板", "Command palette")}</DialogTitle>
        <Command shouldFilter={false} loop>
          <CommandInput value={query} onValueChange={setQuery} placeholder={t("跳转、搜索 issue 与规格、审批…", "Jump to, search issues and specs, approve…")} />
          <CommandList className="max-h-[52vh]">
            <CommandEmpty>{t("没有匹配项", "No matches")}</CommandEmpty>
            {groups.map((g) => (
              <CommandGroup key={g} heading={g}>
                {all
                  .filter((e) => e.group === g)
                  .map((e) => (
                    <CommandItem
                      key={e.id}
                      value={e.id}
                      onSelect={() => {
                        onClose();
                        e.run();
                      }}
                    >
                      <e.icon className="text-muted-foreground" />
                      <span className="min-w-0 flex-1 truncate">{e.label}</span>
                      {e.hint && <span className="max-w-60 truncate text-xs text-muted-foreground">{e.hint}</span>}
                    </CommandItem>
                  ))}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
