import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { BarChart3, Boxes, FileText, HelpCircle, GitMerge, Home as HomeIcon, Layers, LayoutList, Menu, Search, Server, Settings, Workflow } from "lucide-react";
import { LocaleProvider, normalizeLocale, type Locale } from "./i18n/LocaleContext";
import { useT } from "./i18n/t";
import { call, currentProject, problem, reconnectChanges, setCurrentProject } from "./lib/api";
import { setTimeLocale } from "./lib/time";
import { getInbox, getProjectConfig, getWorkspaceInfo, listLocalWorkspaces, useRefresh, type InboxItem, type WorkspaceInfo } from "./hooks/useApi";
import { section, useRoute, type Navigate, type Page } from "./app/router";
import { WorkspaceSwitcher } from "./app/WorkspaceSwitcher";
import { ThemeMenu } from "./app/ThemeMenu";
import { Kbd } from "@/components/ui/kbd";
import { Home } from "./pages/Home";
import { Runs } from "./pages/Runs";
import { Issues } from "./pages/issues/Issues";
import { Topics } from "./pages/Topics";
import { Broken } from "./components/Broken";
import { Loading, Updating } from "./components/Loading";
import { Button } from "@/components/ui/button";

// Diagrams and Markdown are most of the code; a page brings its own part.
const CommandPalette = lazy(() => import("./app/CommandPalette").then((m) => ({ default: m.CommandPalette })));
const ApproveDialog = lazy(() => import("./components/ApproveDialog").then((m) => ({ default: m.ApproveDialog })));
const CreateIssueDialog = lazy(() => import("./components/CreateIssueDialog").then((m) => ({ default: m.CreateIssueDialog })));
const RunDetail = lazy(() => import("./pages/RunDetail").then((m) => ({ default: m.RunDetail })));
const Products = lazy(() => import("./pages/specs/Product").then((m) => ({ default: m.Products })));
const RecordPage = lazy(() => import("./pages/specs/Records").then((m) => ({ default: m.RecordPage })));
const TaskPage = lazy(() => import("./pages/specs/TaskPage").then((m) => ({ default: m.TaskPage })));
const SourcePage = lazy(() => import("./pages/specs/SourcePage").then((m) => ({ default: m.SourcePage })));
const DocumentView = lazy(() => import("./pages/DocumentView").then((m) => ({ default: m.DocumentView })));
const SettingsView = lazy(() => import("./pages/SettingsView").then((m) => ({ default: m.SettingsView })));
const Machines = lazy(() => import("./pages/machines/Machines").then((m) => ({ default: m.Machines })));
const Packs = lazy(() => import("./pages/Packs").then((m) => ({ default: m.Packs })));
const Mainline = lazy(() => import("./pages/Mainline").then((m) => ({ default: m.Mainline })));
const Metrics = lazy(() => import("./pages/Metrics").then((m) => ({ default: m.Metrics })));
const Decisions = lazy(() => import("./pages/Decisions").then((m) => ({ default: m.Decisions })));

// After an upgrade an open page names parts that are no longer served.
window.addEventListener("vite:preloadError", () => window.location.reload());

export type { Page } from "./app/router";

export default function App() {
  const [locale, setLocale] = useState<Locale>("zh-CN");
  setTimeLocale(locale);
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
  const [trouble, setTrouble] = useState<string | null>(null);
  const [menu, setMenu] = useState(false);
  const [inboxCount, setInboxCount] = useState(0);
  const [palette, setPalette] = useState(false);
  const [creating, setCreating] = useState(false);
  const [approving, setApproving] = useState<InboxItem | null>(null);
  const [noWorkspace, setNoWorkspace] = useState(false);

  const selectProject = useCallback((path: string) => {
    setWorkspace(null);
    setCurrentProject(path);
    setProject(path);
    reconnectChanges();
    setEpoch((e) => e + 1);
    void call("POST", "/v1/projects", { path, open: true }).catch(() => {});
  }, []);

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
  }, [project, selectProject]);

  useEffect(() => setMenu(false), [page]);

  const refreshChrome = useCallback(() => {
    const asked = currentProject();
    if (!asked) return;
    // An answer about the project one has left would stand under the wrong name.
    const late = () => asked !== currentProject();
    getWorkspaceInfo()
      .then((w) => {
        if (late()) return;
        setWorkspace(w);
        setTrouble(null);
      })
      .catch((e) => !late() && setTrouble(problem(e)));
    getInbox()
      .then((items) => !late() && setInboxCount(items.length))
      .catch(() => !late() && setInboxCount(0));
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

  type Entry = { id: ReturnType<typeof section>; label: string; icon: typeof HomeIcon; page: Page; badge?: number };
  const nav: { title: string; entries: Entry[] }[] = [
    {
      title: t("工作", "Work"),
      entries: [
        { id: "home", label: t("首页", "Home"), icon: HomeIcon, page: { kind: "home" }, badge: inboxCount },
        { id: "issues", label: "Issues", icon: LayoutList, page: { kind: "issues" } },
        { id: "topics", label: t("议题", "Topics"), icon: Layers, page: { kind: "topics" } },
        { id: "runs", label: "Runs", icon: Workflow, page: { kind: "runs" } },
        { id: "decisions", label: t("决定", "Decisions"), icon: HelpCircle, page: { kind: "decisions" } },
      ],
    },
    {
      title: t("交付", "Delivery"),
      entries: [
        { id: "specs", label: t("产品", "Products"), icon: FileText, page: { kind: "products" } },
        { id: "mainline", label: t("主干", "Mainline"), icon: GitMerge, page: { kind: "mainline" } },
        { id: "metrics", label: t("度量", "Metrics"), icon: BarChart3, page: { kind: "metrics" } },
      ],
    },
    {
      title: t("环境", "Environment"),
      entries: [
        { id: "machines", label: t("机器与队列", "Machines"), icon: Server, page: { kind: "machines" } },
        { id: "packs", label: t("技能包", "Packs"), icon: Boxes, page: { kind: "packs" } },
        { id: "settings", label: t("设置", "Settings"), icon: Settings, page: { kind: "settings" } },
      ],
    },
  ];
  const active = section(page);

  return (
    <div className="app">
      <header className="topbar">
        <Button type="button" variant="ghost" size="icon-sm" onClick={() => setMenu(!menu)} aria-expanded={menu} aria-label={t("菜单", "Menu")}>
          <Menu className="h-5 w-5" />
        </Button>
        <span className="truncate font-semibold">{workspace?.project_name ?? "popsicle"}</span>
      </header>
      {menu && <div className="fixed inset-0 z-40 bg-black/50 min-[821px]:hidden" onClick={() => setMenu(false)} />}
      <aside className={`sidebar ${menu ? "sidebar-open" : ""}`}>
        <WorkspaceSwitcher current={project} name={workspace?.project_name} onSelect={selectProject} />
        <button type="button" className="my-1 flex items-center gap-2 rounded-md border bg-background px-2.5 py-1.5 text-sm text-muted-foreground hover:border-input hover:text-foreground" onClick={() => setPalette(true)}>
          <Search className="h-3.5 w-3.5" />
          <span className="flex-1 text-left">{t("搜索或跳转…", "Search or jump…")}</span>
          <Kbd>⌘K</Kbd>
        </button>
        <nav className="mt-1 flex-1">
          {nav.map((group) => (
            <div key={group.title} className="mb-2">
              <div className="px-2.5 pt-2 pb-1 text-xs font-medium text-muted-foreground">{group.title}</div>
              {group.entries.map((n) => (
                <button key={n.id} type="button" onClick={() => navigate(n.page)} aria-current={active === n.id ? "page" : undefined} className={`flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-sm hover:bg-accent hover:text-foreground ${active === n.id ? "bg-accent font-medium text-foreground" : "text-muted-foreground"}`}>
                  <n.icon className="h-4 w-4" />
                  <span className="flex-1 text-left">{n.label}</span>
                  {!!n.badge && <span className="min-w-5 rounded-full bg-primary px-1.5 text-center text-xs font-semibold text-primary-foreground">{n.badge}</span>}
                </button>
              ))}
            </div>
          ))}
        </nav>
        {trouble ? (
          <div className="flex items-center gap-2 px-2.5 pt-2 text-xs text-muted-foreground" title={trouble}>
            <span aria-hidden className="size-2 shrink-0 rounded-full bg-destructive" />
            <span className="min-w-0 flex-1 truncate">{trouble.split("\n")[0]}</span>
          </div>
        ) : (
          workspace?.team && (
            <div className="flex items-center gap-2 px-2.5 pt-2 text-xs text-muted-foreground" title={workspace.team.url}>
              <span aria-hidden className="size-2 shrink-0 rounded-full bg-success" />
              <span className="flex-1">{t("团队共享", "Shared with the team")}</span>
              {workspace.team.latency_ms !== null && <span>{workspace.team.latency_ms} ms</span>}
            </div>
          )
        )}
        <div className="flex items-center gap-2 px-2.5 pt-1 text-xs text-muted-foreground">
          <span className="flex-1" title={workspace?.storage_backend}>
            popsicle {workspace?.cli_version ?? ""}
          </span>
          <ThemeMenu />
        </div>
      </aside>
      <main className="main" key={`${project}-${epoch}`}>
        <Updating />
        {noWorkspace && !project ? (
          <div className="page">
            <div className="card px-6 py-8 text-center">
              <div className="text-base font-semibold">{t("本机还没有 workspace", "No workspaces on this machine")}</div>
              <p className="mt-1 text-sm text-muted-foreground">{t("在仓库里运行 popsicle init，然后刷新。", "Run popsicle init in a repository, then refresh.")}</p>
            </div>
          </div>
        ) : !project ? (
          <div className="page"><Loading /></div>
        ) : (
          <Suspense fallback={<div className="page"><Loading rows={6} /></div>}>
            <Broken key={page.kind} title={t("这一页出错了", "This page broke")} again={t("重新加载", "Reload")}>
              <PageView page={page} navigate={navigate} onApprove={setApproving} onCreateIssue={() => setCreating(true)} />
            </Broken>
          </Suspense>
        )}
      </main>
      <Suspense fallback={null}>
        {palette && <CommandPalette open onClose={() => setPalette(false)} navigate={navigate} onCreateIssue={() => setCreating(true)} onApprove={setApproving} />}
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
      </Suspense>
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
  navigate: Navigate;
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
      return <Issues page={page} navigate={navigate} onCreateIssue={onCreateIssue} />;
    case "issue":
      return <Issues page={{ kind: "issues", selectedKey: page.issueKey }} navigate={navigate} onCreateIssue={onCreateIssue} />;
    case "document":
      return <DocumentView docId={page.docId} />;
    case "products":
      return <Products page={page} navigate={navigate} />;
    case "record":
      return <RecordPage product={page.product} id={page.id} navigate={navigate} />;
    case "task":
      return <TaskPage product={page.product} taskId={page.taskId} returnTo={page.returnTo} navigate={navigate} />;
    case "intent":
      return <SourcePage product={page.product} file={page.file} block={page.block} returnTo={page.returnTo} navigate={navigate} />;
    case "topics":
      return <Topics selected={page.topic} navigate={navigate} />;
    case "machines":
      return <Machines page={page} navigate={navigate} />;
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
