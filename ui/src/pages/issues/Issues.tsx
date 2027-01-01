import { useCallback, useEffect, useMemo, useState } from "react";
import { ChevronRight, Plus, Search } from "lucide-react";
import type { Navigate, Page } from "../../app/router";
import { Loading } from "../../components/Loading";
import type { Next } from "../../components/NextWork";
import { Segmented } from "../../components/Segmented";
import type { IssueInfo } from "../../hooks/useApi";
import { useLoad } from "../../hooks/useLoad";
import { useLocale } from "../../i18n/LocaleContext";
import { useT } from "../../i18n/t";
import { issueTypeLabel } from "../../lib/issueLabels";
import { reasonText } from "../../lib/reason";
import { columnOf, columnWords, keyNumber, URGENCY, useWork, type ActiveRun } from "../../lib/work";
import { Board } from "./Board";
import { IssuePeek } from "./IssuePeek";
import { IssueRow } from "./IssueRow";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";

type At = Extract<Page, { kind: "issues" }>;

const PRIORITY = ["urgent", "high", "medium", "low"];
const SORTS: Record<string, (a: IssueInfo, b: IssueInfo) => number> = {
  newest: (a, b) => keyNumber(b.key) - keyNumber(a.key),
  oldest: (a, b) => keyNumber(a.key) - keyNumber(b.key),
  priority: (a, b) => PRIORITY.indexOf(a.priority) - PRIORITY.indexOf(b.priority) || keyNumber(a.key) - keyNumber(b.key),
  title: (a, b) => a.title.localeCompare(b.title),
};

interface Group {
  id: string;
  title: string;
  issues: IssueInfo[];
}

/** Every issue, as a list in groups or on a board; what is picked is in the URL (PDR-031). Keys: j, k, Enter, c. */
export function Issues({ page, navigate, onCreateIssue }: { page: At; navigate: Navigate; onCreateIssue: () => void }) {
  const t = useT();
  const { m } = useLocale();
  const { data, error } = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  const work = useWork();
  const next = useLoad<{ next_work: Next }>("/v1/next");
  const issues = data?.issues;
  const selected = page.selectedKey;
  const go = useCallback((change: Partial<At>, replace = true) => navigate({ ...page, ...change }, replace), [navigate, page]);
  const select = useCallback((key?: string) => go({ selectedKey: key }, !!key && !!page.selectedKey), [go, page.selectedKey]);

  const runs = useMemo(() => new Map(work.data?.active_runs.map((r): [string, ActiveRun] => [r.issue_key, r])), [work.data]);
  const held = useMemo(() => new Map(next.data?.next_work.waiting?.filter((w) => w.issue).map((w): [string, string] => [w.issue, reasonText(t, w.reason, w.why)])), [next.data, t]);
  const products = useMemo(() => [...new Set(issues?.map((i) => i.product_id))].sort(), [issues]);
  const open = issues?.filter((i) => i.status !== "done").length ?? 0;
  const board = page.view === "board";
  // Everything is done: show that, not an empty list.
  const state = page.state ?? (issues && open === 0 ? "all" : "open");

  const groups = useMemo<Group[]>(() => {
    const words = (page.find ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const fits = (issues ?? [])
      .filter((i) => board || state === "all" || (i.status === "done") === (state === "done"))
      .filter((i) => (!page.type || i.issue_type === page.type) && (!page.product || i.product_id === page.product))
      .filter((i) => {
        const text = `${i.key} ${i.title} ${i.pipeline ?? ""} ${i.topic?.title ?? ""} ${i.task_links.map((l) => l.task_id ?? "").join(" ")}`.toLowerCase();
        return words.every((w) => text.includes(w));
      })
      .sort(SORTS[page.sort ?? "newest"] ?? SORTS.newest);
    const by = (of: (i: IssueInfo) => [string, string]): Group[] => {
      const out = new Map<string, Group>();
      for (const i of fits) {
        const [id, title] = of(i);
        const g = out.get(id) ?? { id, title, issues: [] };
        g.issues.push(i);
        out.set(id, g);
      }
      return [...out.values()].sort((a, b) => Number(a.id === "") - Number(b.id === "") || a.title.localeCompare(b.title));
    };
    switch (page.group) {
      case "none":
        return [{ id: "all", title: "", issues: fits }];
      case "product":
        return by((i) => [i.product_id, i.product_id]);
      case "topic":
        return by((i) => [i.topic?.id ?? "", i.topic?.title ?? t("不在没关闭的议题里", "In no open topic")]);
      case "pipeline":
        return by((i) => [i.pipeline ?? "", i.pipeline ?? t("没有流水线", "No pipeline")]);
      default:
        return URGENCY.map((c) => ({ id: c, title: columnWords(t, c), issues: fits.filter((i) => columnOf(i) === c) })).filter((g) => g.issues.length > 0);
    }
  }, [issues, page.find, page.type, page.product, page.sort, page.group, board, state, t]);

  const [closed, setClosed] = useState<Record<string, boolean>>({});
  const rows = useMemo(() => groups.flatMap((g) => (closed[g.id] ? [] : g.issues)), [groups, closed]);
  const count = groups.reduce((n, g) => n + g.issues.length, 0);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || e.metaKey || e.ctrlKey || e.altKey || el.closest("[role=dialog]")) return;
      const at = rows.findIndex((r) => r.key === selected);
      if (e.key === "c") {
        e.preventDefault();
        onCreateIssue();
      } else if (board || rows.length === 0) {
        return;
      } else if (e.key === "j" || e.key === "ArrowDown") {
        e.preventDefault();
        select(rows[Math.min(at + 1, rows.length - 1)].key);
      } else if (e.key === "k" || e.key === "ArrowUp") {
        e.preventDefault();
        select(rows[Math.max(at - 1, 0)].key);
      } else if (e.key === "Escape" && selected) {
        select(undefined);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rows, selected, select, onCreateIssue, board]);

  useEffect(() => {
    if (selected) document.querySelector(`[data-issue="${CSS.escape(selected)}"]`)?.scrollIntoView({ block: "nearest" });
  }, [selected, issues]);

  const picked = selected ? issues?.find((i) => i.key === selected) : undefined;
  const narrowed = !!page.find || !!page.type || !!page.product;
  const beside = !!selected && !board;

  return (
    <div className={`h-full ${beside ? "grid grid-cols-[minmax(0,1fr)_26rem] *:overflow-y-auto max-[1000px]:grid-cols-1 max-[1000px]:*:first:hidden" : "flex flex-col overflow-y-auto"}`}>
      <div className={board ? "flex min-h-0 flex-1 flex-col" : ""}>
        <header className="sticky top-0 z-10 space-y-3 border-b bg-background px-8 pt-7 pb-3 max-[820px]:px-4 max-[820px]:pt-5">
          <div className="flex items-center gap-3">
            <h1 className="page-title flex-1">Issues</h1>
            <Segmented
              label={t("样子", "View")}
              value={page.view ?? "list"}
              onChange={(v) => go({ view: v === "board" ? "board" : undefined, selectedKey: undefined })}
              options={[
                { value: "list", label: t("列表", "List") },
                { value: "board", label: t("看板", "Board") },
              ]}
            />
            <Button size="sm" onClick={onCreateIssue} title="c">
              <Plus /> {t("新建", "New")}
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative w-56 max-sm:w-full">
              <Search aria-hidden className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input type="search" value={page.find ?? ""} onChange={(e) => go({ find: e.target.value || undefined })} placeholder={t("编号、标题、任务、议题…", "Key, title, task, topic…")} aria-label={t("搜索 issue", "Search issues")} className="pl-8" />
            </div>
            {!board && (
              <NativeSelect value={state} onChange={(e) => go({ state: e.target.value })} aria-label={t("完成没有", "Done or not")}>
                <option value="open">{t(`没完成 ${open}`, `Open ${open}`)}</option>
                <option value="done">{t(`已完成 ${(issues?.length ?? 0) - open}`, `Done ${(issues?.length ?? 0) - open}`)}</option>
                <option value="all">{t("全部", "All")}</option>
              </NativeSelect>
            )}
            <NativeSelect value={page.type ?? ""} onChange={(e) => go({ type: e.target.value || undefined })} aria-label={t("类型", "Type")}>
              <option value="">{t("全部类型", "Any type")}</option>
              {["product", "technical", "bug", "idea"].map((x) => (
                <option key={x} value={x}>
                  {issueTypeLabel(x, m)}
                </option>
              ))}
            </NativeSelect>
            {products.length > 1 && (
              <NativeSelect value={page.product ?? ""} onChange={(e) => go({ product: e.target.value || undefined })} aria-label={t("产品", "Product")}>
                <option value="">{t("全部产品", "Any product")}</option>
                {products.map((p) => (
                  <option key={p}>{p}</option>
                ))}
              </NativeSelect>
            )}
            {!board && (
              <>
                <NativeSelect value={page.group ?? "status"} onChange={(e) => go({ group: e.target.value === "status" ? undefined : e.target.value })} aria-label={t("分组", "Group by")}>
                  <option value="status">{t("按状态分组", "Group by status")}</option>
                  <option value="topic">{t("按议题分组", "Group by topic")}</option>
                  <option value="product">{t("按产品分组", "Group by product")}</option>
                  <option value="pipeline">{t("按流水线分组", "Group by pipeline")}</option>
                  <option value="none">{t("不分组", "No groups")}</option>
                </NativeSelect>
                <NativeSelect value={page.sort ?? "newest"} onChange={(e) => go({ sort: e.target.value === "newest" ? undefined : e.target.value })} aria-label={t("排序", "Sort by")}>
                  <option value="newest">{t("新的在前", "Newest first")}</option>
                  <option value="oldest">{t("旧的在前", "Oldest first")}</option>
                  <option value="priority">{t("按优先级", "By priority")}</option>
                  <option value="title">{t("按标题", "By title")}</option>
                </NativeSelect>
              </>
            )}
            {narrowed && (
              <span className="text-xs text-muted-foreground tabular-nums" aria-live="polite">
                {t(`${count} 个符合`, `${count} match`)}
              </span>
            )}
          </div>
        </header>
        {error && <div className="error-box m-6">{error}</div>}
        {!issues && !error && <Loading rows={10} />}
        {issues && board && <Board issues={groups.flatMap((g) => g.issues)} runs={runs} held={held} onOpen={(key) => select(key)} />}
        {issues && !board && (
          <div className="@container px-5 py-3 max-[820px]:px-1">
            {count === 0 && <div className="empty">{narrowed ? t("没有符合的 issue。换个词，或放宽筛选。", "No issue matches. Try another word or fewer filters.") : t("这里还没有 issue。按 c 新建一个。", "No issues here. Press c to create one.")}</div>}
            {groups.map((g) => (
              <section key={g.id} className="mb-3">
                {g.title && (
                  <h2>
                    <button type="button" className="flex w-full items-center gap-1.5 rounded-md px-3 py-1.5 text-left text-sm font-medium text-muted-foreground hover:text-foreground" aria-expanded={!closed[g.id]} onClick={() => setClosed((c) => ({ ...c, [g.id]: !c[g.id] }))}>
                      <ChevronRight className={`size-3.5 transition-transform ${closed[g.id] ? "" : "rotate-90"}`} />
                      <span className={g.id === "needs_person" ? "text-warning" : ""}>{g.title}</span>
                      <span className="tabular-nums">{g.issues.length}</span>
                    </button>
                  </h2>
                )}
                {!closed[g.id] && g.issues.map((i) => <IssueRow key={i.key} issue={i} run={runs.get(i.key)} held={held.get(i.key)} on={i.key === selected} grouped={page.group ?? "status"} onOpen={() => select(i.key)} />)}
              </section>
            ))}
          </div>
        )}
      </div>
      {selected && issues && <IssuePeek key={selected} issueKey={selected} issue={picked} run={runs.get(selected)} held={held.get(selected)} over={board} navigate={navigate} onClose={() => select(undefined)} />}
    </div>
  );
}
