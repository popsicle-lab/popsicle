import { useAction, useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { formatTime } from "../lib/time";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

interface Pack {
  name: string;
  version: string;
  digest: string;
  source: string;
  commit: string | null;
  used_by: string[];
  installed_at: string;
  selected: boolean;
  intact: boolean;
}

interface Packs_ {
  packs: Pack[];
  selected?: { name: string; version: string; digest: string | null; live?: boolean };
  selected_error?: string;
}

/** Installed packs, which one new runs get, and who still needs the others. */
export function Packs() {
  const t = useT();
  const { data, error, reload } = useLoad<Packs_>("/v1/packs");
  const { act, busy, failure } = useAction(reload);
  const live = data?.selected?.live;
  return (
    <div className="page space-y-4">
      <div>
        <h1 className="page-title">{t("技能包", "Packs")}</h1>
        <p className="text-sm text-muted-foreground">{t("切换只影响新的 run；进行中的 run 继续用开始时锁定的版本。", "A choice affects new runs only; a run under way keeps the version it was started with.")}</p>
      </div>
      {error && <div className="error-box">{error}</div>}
      {failure && <div className="error-box">{failure}</div>}
      {data?.selected_error && <div className="error-box">{data.selected_error}</div>}
      {live && <div className="card p-4 text-sm">{t("这个仓库直接用自己的 intent-coder/，不用已安装的版本。", "This repository uses its own intent-coder/, not an installed version.")}</div>}
      <div className="card divide-y divide-border">
        {data?.packs.map((p) => (
          <div key={p.digest} className="flex flex-wrap items-center gap-2 px-4 py-3 text-sm">
            <div className="min-w-0 flex-1">
              <div>
                <span className="font-semibold">{p.name}</span> {p.version} <span className="font-mono text-xs text-muted-foreground">{p.digest.slice(0, 12)}</span>
              </div>
              <p className="break-all text-xs text-muted-foreground">
                {p.source === "built-in" ? t("随 popsicle 发布", "comes with popsicle") : p.source}
                {p.commit && ` @ ${p.commit.slice(0, 10)}`} · {t("安装于 ", "installed ")}
                {formatTime(p.installed_at)}
              </p>
              <p className="text-xs text-muted-foreground">
                {p.used_by.length ? t("在用：", "Used by: ") + p.used_by.join("；") : t("没有人在用，可以移除", "Nobody uses it; it can be removed")}
              </p>
              {!p.intact && <p className="text-xs text-destructive">{t("内容被改过，锁定它的 run 会停住；重新安装可恢复", "Its content was changed; runs locked to it are blocked until it is installed again")}</p>}
            </div>
            {p.selected ? (
              <Badge variant="success">{t("新 run 使用", "for new runs")}</Badge>
            ) : (
              !live && (
                <Button type="button" variant="outline" size="sm" disabled={busy || !p.intact} onClick={() => void act("POST", "/v1/pack-choice", { pack: `${p.name}@${p.digest}` })}>
                  {t("用于新 run", "Use for new runs")}
                </Button>
              )
            )}
          </div>
        ))}
        {data?.packs.length === 0 && <div className="empty">—</div>}
      </div>
    </div>
  );
}
