import { useEffect, useMemo, useRef, useState } from "react";
import { CircleDot, FileText, Home, LayoutList, Plus, Search, Settings, ShieldCheck, Workflow, Boxes, Layers, Server, GitMerge, HelpCircle, BarChart3 } from "lucide-react";
import type { Page } from "./router";
import { listIssues, getInbox, type InboxItem, type IssueInfo } from "../hooks/useApi";
import { useT } from "../i18n/t";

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
  const [cursor, setCursor] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setCursor(0);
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

  useEffect(() => setCursor(0), [query]);
  useEffect(() => {
    listRef.current?.querySelector(`[data-idx="${cursor}"]`)?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  if (!open) return null;
  const pick = (e: Entry | undefined) => {
    if (!e) return;
    onClose();
    e.run();
  };
  let lastGroup = "";
  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="palette" onMouseDown={(e) => e.stopPropagation()} role="dialog" aria-label="Command palette">
        <div className="flex items-center gap-2 border-b border-[var(--border)] px-4">
          <Search className="h-4 w-4 text-[var(--text-muted)]" />
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setCursor((c) => Math.min(c + 1, filtered.length - 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setCursor((c) => Math.max(c - 1, 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                pick(filtered[cursor]);
              } else if (e.key === "Escape") {
                onClose();
              }
            }}
            placeholder={t("跳转、搜索 issue、审批…", "Jump to, search issues, approve…")}
            className="h-12 flex-1 bg-transparent text-[14px] outline-none placeholder:text-[var(--text-muted)]"
          />
          <kbd className="kbd">esc</kbd>
        </div>
        <div ref={listRef} className="max-h-[52vh] overflow-y-auto p-1.5">
          {filtered.length === 0 && <div className="empty">{t("没有匹配项", "No matches")}</div>}
          {filtered.map((e, idx) => {
            const header = e.group !== lastGroup ? e.group : null;
            lastGroup = e.group;
            const Icon = e.icon;
            return (
              <div key={e.id}>
                {header && <div className="px-2.5 pb-1 pt-2 text-[11px] font-medium text-[var(--text-muted)]">{header}</div>}
                <button
                  type="button"
                  data-idx={idx}
                  onMouseEnter={() => setCursor(idx)}
                  onClick={() => pick(e)}
                  className={`menu-item w-full ${idx === cursor ? "menu-item-active" : ""}`}
                >
                  <Icon className="h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
                  <span className="min-w-0 flex-1 truncate text-left">{e.label}</span>
                  {e.hint && <span className="truncate text-[11px] text-[var(--text-muted)]">{e.hint}</span>}
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
