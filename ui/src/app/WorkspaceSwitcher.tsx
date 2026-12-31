import { useCallback, useEffect, useRef, useState } from "react";
import { Check, ChevronsUpDown, FolderGit2, GitBranch, Trash2 } from "lucide-react";
import { listLocalWorkspaces, pruneWorkspace, type LocalWorkspace } from "../hooks/useApi";
import { useT } from "../i18n/t";

interface Props {
  current: string | null;
  /** What the open project calls itself, for one that is not in the list. */
  name?: string;
  onSelect: (path: string) => void;
}

/** Every workspace on this machine, no path typing (ADR-041 D4, T-CU-0010). */
export function WorkspaceSwitcher({ current, name, onSelect }: Props) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<LocalWorkspace[]>([]);
  const [query, setQuery] = useState("");
  const ref = useRef<HTMLDivElement>(null);

  const load = useCallback(() => {
    listLocalWorkspaces().then(setList).catch(() => setList([]));
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    if (!open) return;
    load();
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, load]);

  const currentRoot = list.flatMap((w) => w.roots).find((r) => r.path === current);
  const currentWs = list.find((w) => w.roots.some((r) => r.path === current));
  const q = query.trim().toLowerCase();
  const visible = list.filter(
    (w) => !q || w.name.toLowerCase().includes(q) || w.roots.some((r) => r.path.toLowerCase().includes(q))
  );

  return (
    <div ref={ref} className="relative">
      <button type="button" className="ws-trigger" onClick={() => setOpen((v) => !v)} aria-expanded={open}>
        <span className="ws-avatar">{(currentWs?.name ?? name ?? "?").slice(0, 1).toUpperCase()}</span>
        <span className="min-w-0 flex-1 text-left">
          <span className="block truncate text-[13px] font-semibold">{currentWs?.name ?? name ?? t("选择 workspace", "Choose a workspace")}</span>
          <span className="block truncate text-[11px] text-[var(--text-muted)]">
            {currentRoot ? (currentRoot.kind === "worktree" ? currentRoot.path.split("/").pop() : t("主 checkout", "main checkout")) : "—"}
          </span>
        </span>
        <ChevronsUpDown className="h-4 w-4 shrink-0 text-[var(--text-muted)]" />
      </button>
      {open && (
        <div className="popover absolute left-0 right-0 top-[calc(100%+6px)] z-50 max-h-[70vh] overflow-y-auto p-1.5">
          <input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("搜索 workspace…", "Search workspaces…")}
            className="field mb-1.5 w-full"
          />
          {visible.length === 0 && <div className="empty">{t("没有 workspace（在仓库里运行 popsicle init）", "No workspaces (run popsicle init in a repo)")}</div>}
          {visible.map((w) => {
            const missing = w.roots.filter((r) => !r.exists).length;
            return (
              <div key={w.workspace_id} className="mb-1">
                <div className="flex items-center justify-between px-2 pb-0.5 pt-1.5">
                  <span className="text-[11px] font-semibold uppercase tracking-wide text-[var(--text-muted)]">{w.name}</span>
                  {missing > 0 && (
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 text-[11px] text-[var(--text-muted)] hover:text-[var(--accent-red)]"
                      title={t("从 roots.json 移除失效路径（不删状态数据）", "Remove missing paths from roots.json (state is kept)")}
                      onClick={() => pruneWorkspace(w.workspace_id).then(load)}
                    >
                      <Trash2 className="h-3 w-3" /> {t(`清理 ${missing} 个失效路径`, `Prune ${missing} missing`)}
                    </button>
                  )}
                </div>
                {w.roots.map((r) => (
                  <button
                    key={r.path}
                    type="button"
                    disabled={!r.exists}
                    onClick={() => {
                      onSelect(r.path);
                      setOpen(false);
                    }}
                    className="menu-item w-full disabled:cursor-not-allowed disabled:opacity-45"
                  >
                    {r.kind === "worktree" ? <GitBranch className="h-3.5 w-3.5 shrink-0" /> : <FolderGit2 className="h-3.5 w-3.5 shrink-0" />}
                    <span className="min-w-0 flex-1 truncate text-left">
                      <span className="block truncate">{r.kind === "worktree" ? r.path.split("/").pop() : r.name}</span>
                      <span className="block truncate font-mono text-[10.5px] text-[var(--text-muted)]">{r.path}</span>
                    </span>
                    {!r.exists && <span className="pill">{t("失效", "missing")}</span>}
                    {r.path === current && <Check className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />}
                  </button>
                ))}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
