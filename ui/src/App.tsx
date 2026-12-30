import { useCallback, useEffect, useState } from "react";
import { BarChart3, Boxes, FileText, HelpCircle, GitMerge, Home as HomeIcon, Layers, LayoutList, Search, Server, Settings, Workflow } from "lucide-react";
import { LocaleProvider, normalizeLocale, type Locale } from "./i18n/LocaleContext";
import { useT } from "./i18n/t";
import { call, currentProject, reconnectChanges, setCurrentProject } from "./lib/api";
import { getInbox, getProjectConfig, getWorkspaceInfo, listLocalWorkspaces, useRefresh, type InboxItem, type WorkspaceInfo } from "./hooks/useApi";
import { section, useRoute, type Page } from "./app/router";
import { WorkspaceSwitcher } from "./app/WorkspaceSwitcher";
import { CommandPalette } from "./app/CommandPalette";
import { ApproveDialog } from "./components/ApproveDialog";
import { CreateIssueDialog } from "./components/CreateIssueDialog";
import { Home } from "./pages/Home";
import { Runs } from "./pages/Runs";
import { RunDetail } from "./pages/RunDetail";
import { Issues } from "./pages/Issues";
import { ProductExplorerView } from "./pages/ProductExplorerView";
import { TaskDetailPage } from "./pages/TaskDetailPage";
import { IntentDetailPage } from "./pages/IntentDetailPage";
import { DocumentView } from "./pages/DocumentView";
import { SettingsView } from "./pages/SettingsView";
import { Topics } from "./pages/Topics";
import { Machines } from "./pages/Machines";
import { Packs } from "./pages/Packs";
import { Mainline } from "./pages/Mainline";
import { Metrics } from "./pages/Metrics";
import { Decisions } from "./pages/Decisions";

export type { Page } from "./app/router";

export default function App() {
  const [locale, setLocale] = useState<Locale>("zh-CN");
  return (
    <LocaleProvider locale={locale} onLocaleChange={setLocale}>
      <Shell onLocale={setLocale} />
    </LocaleProvider>
  );
}

function Shell({ onLocale }: { onLocale: (l: Locale) => void }) {
  const t = useT();
  const [page, navigate] = useRoute();
  const [project, setProject] = useState<string | null>(currentProject());
  const [epoch, setEpoch] = useState(0);
  const [workspace, setWorkspace] = useState<WorkspaceInfo | null>(null);
  const [inboxCount, setInboxCount] = useState(0);
  const [palette, setPalette] = useState(false);
  const [creating, setCreating] = useState(false);
  const [approving, setApproving] = useState<InboxItem | null>(null);
  const [noWorkspace, setNoWorkspace] = useState(false);

  // First visit without a project: the most recently opened existing checkout.
  useEffect(() => {
    if (project) return;
    listLocalWorkspaces()
      .then((list) => {
        const root = list.flatMap((w) => w.roots).find((r) => r.exists);
        if (root) selectProject(root.path);
        else setNoWorkspace(true);
      })
      .catch(() => setNoWorkspace(true));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const selectProject = useCallback((path: string) => {
    setCurrentProject(path);
    setProject(path);
    reconnectChanges();
    setEpoch((e) => e + 1);
    void call("POST", "/v1/projects", { path, open: true }).catch(() => {});
  }, []);

  const refreshChrome = useCallback(() => {
    if (!currentProject()) return;
    getWorkspaceInfo().then(setWorkspace).catch(() => setWorkspace(null));
    getInbox()
      .then((items) => setInboxCount(items.length))
      .catch(() => setInboxCount(0));
  }, []);
  useEffect(() => {
    refreshChrome();
    getProjectConfig()
      .then((c) => onLocale(normalizeLocale(c.language)))
      .catch(() => {});
  }, [epoch, refreshChrome, onLocale]);
  useRefresh(refreshChrome);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((v) => !v);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const nav: { id: ReturnType<typeof section>; label: string; icon: typeof HomeIcon; page: Page; badge?: number }[] = [
    { id: "home", label: t("首页", "Home"), icon: HomeIcon, page: { kind: "home" }, badge: inboxCount },
    { id: "runs", label: "Runs", icon: Workflow, page: { kind: "runs" } },
    { id: "issues", label: "Issues", icon: LayoutList, page: { kind: "issues" } },
    { id: "topics", label: t("议题", "Topics"), icon: Layers, page: { kind: "topics" } },
    { id: "decisions", label: t("决定", "Decisions"), icon: HelpCircle, page: { kind: "decisions" } },
    { id: "specs", label: t("产品", "Products"), icon: FileText, page: { kind: "products" } },
    { id: "mainline", label: t("主干", "Mainline"), icon: GitMerge, page: { kind: "mainline" } },
    { id: "machines", label: t("机器与队列", "Machines"), icon: Server, page: { kind: "machines" } },
    { id: "packs", label: t("技能包", "Packs"), icon: Boxes, page: { kind: "packs" } },
    { id: "metrics", label: t("度量", "Metrics"), icon: BarChart3, page: { kind: "metrics" } },
    { id: "settings", label: t("设置", "Settings"), icon: Settings, page: { kind: "settings" } },
  ];
  const active = section(page);

  return (
    <div className="app">
      <aside className="sidebar">
        <WorkspaceSwitcher current={project} onSelect={selectProject} />
        <button type="button" className="search-trigger" onClick={() => setPalette(true)}>
          <Search className="h-3.5 w-3.5" />
          <span className="flex-1 text-left">{t("搜索或跳转…", "Search or jump…")}</span>
          <kbd className="kbd">⌘K</kbd>
        </button>
        <nav className="mt-2 space-y-0.5">
          {nav.map((n) => (
            <button key={n.id} type="button" onClick={() => navigate(n.page)} className={`nav-item ${active === n.id ? "nav-item-on" : ""}`}>
              <n.icon className="h-4 w-4" />
              <span className="flex-1 text-left">{n.label}</span>
              {!!n.badge && <span className="nav-badge">{n.badge}</span>}
            </button>
          ))}
        </nav>
        <div className="mt-auto flex items-center justify-between px-2 pt-4 text-[11px] text-[var(--text-muted)]">
          <span>popsicle {workspace?.cli_version ?? ""}</span>
          <span className="truncate" title={workspace?.storage_backend}>
            {workspace?.project_name}
          </span>
        </div>
      </aside>
      <main className="main" key={`${project}-${epoch}`}>
        {noWorkspace && !project ? (
          <div className="page">
            <div className="card px-6 py-8 text-center">
              <div className="text-[15px] font-semibold">{t("本机还没有 workspace", "No workspaces on this machine")}</div>
              <p className="mt-1 text-[13px] text-[var(--text-secondary)]">{t("在仓库里运行 popsicle init，然后刷新。", "Run popsicle init in a repository, then refresh.")}</p>
            </div>
          </div>
        ) : !project ? (
          <div className="page empty">…</div>
        ) : (
          <PageView page={page} navigate={navigate} onApprove={setApproving} onCreateIssue={() => setCreating(true)} />
        )}
      </main>
      <CommandPalette open={palette} onClose={() => setPalette(false)} navigate={navigate} onCreateIssue={() => setCreating(true)} onApprove={setApproving} />
      {creating && (
        <CreateIssueDialog
          onClose={() => setCreating(false)}
          onCreated={(issue) => {
            setCreating(false);
            navigate({ kind: "issues", selectedKey: issue.key });
          }}
        />
      )}
      {approving && <ApproveDialog item={approving} onClose={() => setApproving(null)} onDone={refreshChrome} />}
    </div>
  );
}

function PageView({
  page,
  navigate,
  onApprove,
  onCreateIssue,
}: {
  page: Page;
  navigate: (p: Page) => void;
  onApprove: (i: InboxItem) => void;
  onCreateIssue: () => void;
}) {
  switch (page.kind) {
    case "home":
      return <Home navigate={navigate} onApprove={onApprove} />;
    case "runs":
      return <Runs navigate={navigate} />;
    case "pipeline":
      return <RunDetail runId={page.runId} docId={page.docId} navigate={navigate} onApprove={onApprove} />;
    case "issues":
      return <Issues selectedKey={page.selectedKey} navigate={navigate} onCreateIssue={onCreateIssue} />;
    case "issue":
      return <Issues selectedKey={page.issueKey} navigate={navigate} onCreateIssue={onCreateIssue} />;
    case "document":
      return <DocumentView docId={page.docId} setPage={navigate} />;
    case "products":
      return (
        <ProductExplorerView
          setPage={navigate}
          product={page.product}
          tab={page.tab}
          taskId={page.taskId}
          rule={page.rule}
        />
      );
    case "task":
      return <TaskDetailPage product={page.product} taskId={page.taskId} returnTo={page.returnTo} setPage={navigate} />;
    case "intent":
      return <IntentDetailPage product={page.product} file={page.file} block={page.block} returnTo={page.returnTo} setPage={navigate} />;
    case "topics":
      return <Topics selected={page.topic} navigate={navigate} />;
    case "machines":
      return <Machines navigate={navigate} />;
    case "packs":
      return <Packs />;
    case "mainline":
      return <Mainline navigate={navigate} />;
    case "metrics":
      return <Metrics navigate={navigate} />;
    case "decisions":
      return <Decisions navigate={navigate} />;
    case "settings":
      return <SettingsView />;
  }
}
