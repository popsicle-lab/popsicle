import { useCallback, useEffect, useMemo, useState } from "react";
import { problem } from "../lib/api";
import { ExternalLink, Layers, Plus, Search, X } from "lucide-react";
import type { Page } from "../app/router";
import { getIssue, useRefresh, type IssueInfo } from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { Loading } from "../components/Loading";
import { StatusDot } from "../components/StatusBadge";
import { IssueTypeBadge } from "../components/IssueTypeBadge";
import { getLinkedTaskIds } from "../lib/issueListUtils";
import { useLocale } from "../i18n/LocaleContext";
import { issueStatusLabel } from "../lib/issueLabels";
import { Segmented } from "../components/Segmented";
import { useT } from "../i18n/t";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { Badge } from "@/components/ui/badge";

interface Props {
  selectedKey?: string;
  navigate: (p: Page) => void;
  onCreateIssue: () => void;
}

type Tab = "active" | "open" | "done" | "all";

const keyNum = (k: string) => Number(k.split("-").pop()) || 0;

/** Linear-style list: keyboard j/k, Enter/peek on the right (ADR-041). */
export function Issues({ selectedKey, navigate, onCreateIssue }: Props) {
  const t = useT();
  const { data, error } = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  const issues = data?.issues ?? null;
  const [tab, setTab] = useState<Tab>("active");
  const [query, setQuery] = useState("");
  const [type, setType] = useState("all");
  const [product, setProduct] = useState("all");

  const counts = useMemo(() => {
    const l = issues ?? [];
    return {
      active: l.filter((i) => i.status === "in_progress").length,
      open: l.filter((i) => i.status !== "in_progress" && i.status !== "done").length,
      done: l.filter((i) => i.status === "done").length,
      all: l.length,
    };
  }, [issues]);
  const products = useMemo(() => [...new Set((issues ?? []).map((i) => i.product_id))].sort(), [issues]);

  const rows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (issues ?? [])
      .filter((i) =>
        tab === "all" ? true : tab === "active" ? i.status === "in_progress" : tab === "done" ? i.status === "done" : i.status !== "in_progress" && i.status !== "done"
      )
      .filter((i) => type === "all" || i.issue_type === type)
      .filter((i) => product === "all" || i.product_id === product)
      .filter((i) => !q || `${i.key} ${i.title} ${i.pipeline ?? ""} ${i.topic?.title ?? ""} ${getLinkedTaskIds(i).join(" ")}`.toLowerCase().includes(q))
      .sort((a, b) => keyNum(b.key) - keyNum(a.key));
  }, [issues, tab, type, product, query]);

  // An empty "active" tab on first load is not useful: fall back to all.
  useEffect(() => {
    if (issues && tab === "active" && counts.active === 0) setTab("all");
  }, [issues, counts.active, tab]);

  const select = useCallback((key?: string) => navigate(key ? { kind: "issues", selectedKey: key } : { kind: "issues" }), [navigate]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || e.metaKey || e.ctrlKey) return;
      const idx = rows.findIndex((r) => r.key === selectedKey);
      if (e.key === "j" || e.key === "ArrowDown") {
        e.preventDefault();
        select(rows[Math.min(idx + 1, rows.length - 1)]?.key);
      } else if (e.key === "k" || e.key === "ArrowUp") {
        e.preventDefault();
        select(rows[Math.max(idx - 1, 0)]?.key);
      } else if (e.key === "Escape") {
        select(undefined);
      } else if (e.key === "c") {
        e.preventDefault();
        onCreateIssue();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rows, selectedKey, select, onCreateIssue]);

  useEffect(() => {
    if (selectedKey) document.querySelector(`[data-issue="${selectedKey}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selectedKey]);

  const tabs: [Tab, string][] = [
    ["active", t("进行中", "Active")],
    ["open", t("待开始", "Not started")],
    ["done", t("已完成", "Done")],
    ["all", t("全部", "All")],
  ];

  return (
    <div className={`h-full ${selectedKey ? "grid grid-cols-[minmax(0,1fr)_26rem] *:overflow-y-auto max-[820px]:grid-cols-1 max-[820px]:[&>div]:hidden" : "overflow-y-auto"}`}>
      <div className="flex min-w-0 flex-col">
        <div className="sticky top-0 z-10 border-b bg-background px-6 pb-3 pt-5">
          <div className="flex items-center gap-3">
            <h1 className="page-title">Issues</h1>
            <Button type="button" size="sm" className="ml-auto" onClick={onCreateIssue} title="c">
              <Plus className="h-4 w-4" /> {t("新建", "New")}
            </Button>
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <Segmented
              label={t("状态", "Status")}
              value={tab}
              onChange={setTab}
              options={tabs.map(([value, label]) => ({
                value,
                label: (
                  <>
                    {label} {issues && <span className="tabular-nums">{counts[value]}</span>}
                  </>
                ),
              }))}
            />
            <div className="relative ml-auto">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("搜索编号、标题、task…", "Search key, title, task…")} className="w-64 pl-8" />
            </div>
            <NativeSelect value={type} onChange={(e) => setType(e.target.value)} >
              <option value="all">{t("全部类型", "All types")}</option>
              <option value="product">product</option>
              <option value="technical">technical</option>
              <option value="bug">bug</option>
              <option value="idea">idea</option>
            </NativeSelect>
            <NativeSelect value={product} onChange={(e) => setProduct(e.target.value)} >
              <option value="all">{t("全部产品", "All products")}</option>
              {products.map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </NativeSelect>
          </div>
        </div>
        <div className="px-3 py-2">
          {error && <div className="error-box">{error}</div>}
          {issues === null && !error && <Loading rows={10} />}
          {issues && rows.length === 0 && <div className="empty">{t("没有匹配的 issue", "No matching issues")}</div>}
          {rows.map((i) => (
            <button
              key={i.key}
              data-issue={i.key}
              type="button"
              onClick={() => select(i.key)}
              className={`flex w-full items-center gap-3 rounded-md px-3 py-2 text-left text-sm hover:bg-muted ${selectedKey === i.key ? "bg-primary/10" : ""}`}
            >
              <StatusDot status={i.status === "in_progress" ? "active" : i.status === "done" ? "done" : "open"} />
              <span className="w-[4.5rem] shrink-0 font-mono text-xs text-muted-foreground">{i.key}</span>
              <span className="min-w-0 flex-1 truncate">{i.title}</span>
              {i.topic && (
                <Badge variant="outline" className="max-w-40 shrink-0" title={t(`议题：${i.topic.title}`, `Topic: ${i.topic.title}`)}>
                  <Layers className="h-3 w-3 shrink-0" /> <span className="truncate">{i.topic.title}</span>
                </Badge>
              )}
              <span className="hidden shrink-0 text-xs text-muted-foreground lg:inline">{i.pipeline ?? "—"}</span>
              <span className="hidden w-24 shrink-0 truncate text-right text-xs text-muted-foreground md:inline">{i.product_id}</span>
              <IssueTypeBadge type={i.issue_type} />
            </button>
          ))}
        </div>
      </div>
      {selectedKey && <IssuePeek key={selectedKey} issueKey={selectedKey} navigate={navigate} onClose={() => select(undefined)} />}
    </div>
  );
}

function IssuePeek({ issueKey, navigate, onClose }: { issueKey: string; navigate: (p: Page) => void; onClose: () => void }) {
  const { m } = useLocale();
  const t = useT();
  const [issue, setIssue] = useState<IssueInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    getIssue(issueKey)
      .then((i) => {
        setIssue(i);
        setError(null);
      })
      .catch((e) => setError(problem(e)));
  }, [issueKey]);
  useEffect(load, [load]);
  useRefresh(load);
  return (
    <aside className="border-l bg-card">
      <div className="flex items-center gap-2 border-b px-5 py-3">
        <span className="font-mono text-xs text-muted-foreground">{issueKey}</span>
        <Button type="button" variant="ghost" size="icon-sm" className="ml-auto" onClick={onClose} aria-label={t("关闭", "Close")} title="esc">
          <X className="h-4 w-4" />
        </Button>
      </div>
      {error && <div className="error-box m-5">{error}</div>}
      {!issue && !error && <Loading />}
      {issue && (
        <div className="space-y-5 px-5 py-4">
          <div>
            <h2 className="text-lg font-semibold leading-snug">{issue.title}</h2>
            <div className="mt-2 flex flex-wrap gap-1.5">
              <IssueTypeBadge type={issue.issue_type} />
              <Badge variant="outline">{issueStatusLabel(issue.status, m)}</Badge>
              <Badge variant="outline">{issue.product_id}</Badge>
              {issue.pipeline && <Badge variant="outline">{issue.pipeline}</Badge>}
              <Badge variant="outline">{issue.priority}</Badge>
            </div>
          </div>
          {(issue.topic || issue.depends_on.length > 0) && (
            <section className="space-y-1 text-sm">
              {issue.topic && (
                <p>
                  <span className="text-muted-foreground">{t("议题：", "Topic: ")}</span>
                  <button type="button" className="text-primary hover:underline" onClick={() => navigate({ kind: "topics", topic: issue.topic?.id })}>
                    {issue.topic.title}
                  </button>
                </p>
              )}
              {issue.depends_on.length > 0 && (
                <p className="flex flex-wrap gap-2">
                  <span className="text-muted-foreground">{t("要等：", "Waits for: ")}</span>
                  {issue.depends_on.map((k) => (
                    <button key={k} type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: k })}>
                      {k}
                    </button>
                  ))}
                </p>
              )}
            </section>
          )}
          {issue.description && <p className="whitespace-pre-wrap text-sm leading-relaxed text-muted-foreground">{issue.description}</p>}
          {issue.task_links.length > 0 && (
            <section>
              <h3 className="section-title">Tasks</h3>
              <div className="space-y-1">
                {issue.task_links.map((l, i) => (
                  <button
                    key={i}
                    type="button"
                    disabled={!l.task_id}
                    onClick={() => l.task_id && navigate({ kind: "task", product: issue.product_id, taskId: l.task_id })}
                    className="menu-item w-full"
                  >
                    <span className="font-mono text-xs">{l.task_id ?? "—"}</span>
                    <span className="min-w-0 flex-1 truncate text-left text-sm text-muted-foreground">{l.proposed_title ?? l.role}</span>
                  </button>
                ))}
              </div>
            </section>
          )}
          <section>
            <h3 className="section-title">Runs</h3>
            {issue.run_ids.length === 0 ? (
              <div className="text-sm text-muted-foreground">
                {t("还没有 run；由 agent 执行 popsicle issue start", "No run yet; an agent starts it with popsicle issue start")} {issue.key}
              </div>
            ) : (
              <div className="space-y-1">
                {[...issue.run_ids].reverse().map((r) => (
                  <button key={r} type="button" onClick={() => navigate({ kind: "pipeline", runId: r })} className="menu-item w-full">
                    <StatusDot status={r === issue.active_run_id ? "active" : "done"} />
                    <span className="min-w-0 flex-1 truncate text-left font-mono text-xs">{r}</span>
                    <ExternalLink className="h-3.5 w-3.5 text-muted-foreground" />
                  </button>
                ))}
              </div>
            )}
          </section>
        </div>
      )}
    </aside>
  );
}
