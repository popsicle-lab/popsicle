import { useCallback, useEffect, useState } from "react";
import { Check, ChevronsUpDown, FolderGit2, GitBranch, Trash2 } from "lucide-react";
import { listLocalWorkspaces, pruneWorkspace, type LocalWorkspace } from "../hooks/useApi";
import { useT } from "../i18n/t";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";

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

  const load = useCallback(() => {
    listLocalWorkspaces().then(setList).catch(() => setList([]));
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    if (open) load();
  }, [open, load]);

  const currentRoot = list.flatMap((w) => w.roots).find((r) => r.path === current);
  const currentWs = list.find((w) => w.roots.some((r) => r.path === current));
  const q = query.trim().toLowerCase();
  const visible = list.filter(
    (w) => !q || w.name.toLowerCase().includes(q) || w.roots.some((r) => r.path.toLowerCase().includes(q))
  );

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger className="flex w-full items-center gap-2.5 rounded-md p-2 hover:bg-accent">
        <span className="grid size-7 shrink-0 place-items-center rounded-md bg-primary text-xs font-bold text-primary-foreground">{(currentWs?.name ?? name ?? "?").slice(0, 1).toUpperCase()}</span>
        <span className="min-w-0 flex-1 text-left">
          <span className="block truncate text-sm font-semibold">{currentWs?.name ?? name ?? t("选择 workspace", "Choose a workspace")}</span>
          <span className="block truncate text-xs text-muted-foreground">
            {currentRoot ? (currentRoot.kind === "worktree" ? currentRoot.path.split("/").pop() : t("主 checkout", "main checkout")) : "—"}
          </span>
        </span>
        <ChevronsUpDown className="h-4 w-4 shrink-0 text-muted-foreground" />
      </PopoverTrigger>
      <PopoverContent align="start" className="block max-h-[70vh] w-88 overflow-y-auto p-1.5">
          <Input
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("搜索 workspace…", "Search workspaces…")}
            className="mb-1.5"
          />
          {visible.length === 0 && <div className="empty">{t("没有 workspace（在仓库里运行 popsicle init）", "No workspaces (run popsicle init in a repo)")}</div>}
          {visible.map((w) => {
            const missing = w.roots.filter((r) => !r.exists).length;
            return (
              <div key={w.workspace_id} className="mb-1">
                <div className="flex items-center justify-between px-2 pb-0.5 pt-1.5">
                  <span className="text-xs font-semibold text-muted-foreground">{w.name}</span>
                  {missing > 0 && (
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-destructive"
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
                      <span className="block truncate font-mono text-xs text-muted-foreground">{r.path}</span>
                    </span>
                    {!r.exists && <Badge variant="outline">{t("失效", "missing")}</Badge>}
                    {r.path === current && <Check className="h-3.5 w-3.5 shrink-0 text-primary" />}
                  </button>
                ))}
              </div>
            );
          })}
      </PopoverContent>
    </Popover>
  );
}
