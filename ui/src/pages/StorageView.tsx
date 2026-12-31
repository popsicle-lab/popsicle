import { useState } from "react";
import { call, problem } from "../lib/api";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { CopyCommand } from "../components/CopyCommand";
import { Loading } from "../components/Loading";

interface Item {
  kind: "copies" | "empty_workspace" | "pack" | "checkout" | "records" | "worktree";
  what: string;
  path: string;
  bytes: number;
  cleanable: boolean;
  kept?: { code: "record" | "in_use" | "by_hand" | "not_ours"; by?: string };
}

const KIND: Record<Item["kind"], [string, string]> = {
  copies: ["缓存", "cache"],
  empty_workspace: ["空的 workspace", "empty workspace"],
  pack: ["技能包", "pack"],
  checkout: ["后台检查的检出", "checkout of the queue"],
  records: ["记录", "records"],
  worktree: ["worktree", "worktree"],
};

function size(bytes: number): string {
  const units = ["B", "KB", "MB", "GB"];
  let n = bytes;
  let u = 0;
  while (n >= 1024 && u < 3) {
    n /= 1024;
    u += 1;
  }
  return `${n.toFixed(u > 0 && n < 10 ? 1 : 0)} ${units[u]}`;
}

/** What popsicle stores on this machine (`popsicle cache`). Asked for on demand: it measures whole worktrees. */
export function StorageView() {
  const t = useT();
  const [asked, setAsked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const { data, error, reload } = useLoad<{ items: Item[]; cleanable_bytes: string }>(asked ? "/v1/cache" : null, undefined, true);
  const cleanable = data?.items.filter((i) => i.cleanable) ?? [];
  const clean = async () => {
    setBusy(true);
    setFailure(null);
    try {
      const done = await call<{ cleanable_bytes: string }>("POST", "/v1/cache/clean", {});
      setNote(t(`已清掉 ${size(Number(done.cleanable_bytes))}。`, `Removed ${size(Number(done.cleanable_bytes))}.`));
    } catch (e) {
      setFailure(problem(e));
    } finally {
      setBusy(false);
      reload();
    }
  };
  const kept = (i: Item) => {
    switch (i.kept?.code) {
      case "record":
        return t("记录，从不删除", "records, never removed");
      case "in_use":
        return t(`正在用：${i.kept.by}`, `in use: ${i.kept.by}`);
      case "by_hand":
        return t("没有 run 在里面写，要不要删由你决定", "no run writes there; yours to remove");
      case "not_ours":
        return t("不是 popsicle 建的", "not made by popsicle");
      default:
        return t("可以清理", "can be removed");
    }
  };
  return (
    <section className="card space-y-3 p-5">
      <div className="flex items-start gap-3">
        <div className="flex-1">
          <h2 className="text-[14px] font-semibold">{t("本机存储", "Storage on this machine")}</h2>
          <p className="text-[12.5px] text-[var(--text-muted)]">
            {t("只清能重新生成且没有人在用的；状态、文档与证据从不删除。", "Only what can be made again and nobody uses is removed; never state, documents or evidence.")}
          </p>
        </div>
        {!asked && (
          <button type="button" className="btn btn-secondary" onClick={() => setAsked(true)}>
            {t("查看占用", "Show")}
          </button>
        )}
        {cleanable.length > 0 && (
          <button type="button" className="btn btn-secondary" disabled={busy} onClick={() => void clean()}>
            {t(`清理 ${size(Number(data?.cleanable_bytes))}`, `Remove ${size(Number(data?.cleanable_bytes))}`)}
          </button>
        )}
      </div>
      {(error || failure) && <div className="error-box">{error ?? failure}</div>}
      {note && <p className="text-[12.5px] text-[var(--accent-green)]">{note}</p>}
      {asked && !data && !error && <Loading />}
      {data && (
        <div className="divide-y divide-[var(--border)]">
          {[...data.items]
            .sort((a, b) => Number(b.cleanable) - Number(a.cleanable) || b.bytes - a.bytes)
            .map((i) => (
              <div key={`${i.kind}-${i.path}`} className="flex items-center gap-3 py-1.5 text-[12.5px]">
                <span className="w-16 shrink-0 text-right tabular-nums">{size(i.bytes)}</span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate">
                    {t(...KIND[i.kind])} · {i.what}
                  </span>
                  <span className="block truncate font-mono text-[11px] text-[var(--text-muted)]" title={i.path}>
                    {i.path}
                  </span>
                </span>
                <span className={`shrink-0 text-[12px] ${i.cleanable ? "text-[var(--accent-green)]" : "text-[var(--text-muted)]"}`}>{kept(i)}</span>
                {i.kept?.code === "by_hand" && i.kept.by && <CopyCommand short command={i.kept.by} />}
              </div>
            ))}
        </div>
      )}
    </section>
  );
}
