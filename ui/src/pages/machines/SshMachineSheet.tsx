import type { Navigate } from "../../app/router";
import { CopyCommand } from "../../components/CopyCommand";
import { Meter } from "../../components/Meter";
import { useT } from "../../i18n/t";
import { duration, gb, isTight, taken } from "../../lib/machines";
import { anyJobWords, fromSsh, openWords, seenWords, sshStanding, type SshMachine, type SshQueue } from "../../lib/ssh";
import { SshNotices } from "./SshNotices";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";

interface Props {
  machine: SshMachine;
  queue?: SshQueue;
  looking: boolean;
  look: () => Promise<void>;
  navigate: Navigate;
  onClose: () => void;
}

/** Everything seen of a machine over SSH. There is nothing to do to it from here. */
export function SshMachineSheet({ machine: m, queue, looking, look, navigate, onClose }: Props) {
  const t = useT();
  const [words, tone] = sshStanding(t, m);
  const jobs = queue ? fromSsh(queue) : [];
  const { slots, slots_used } = m.capacity ?? { slots: 0, slots_used: 0 };
  const row = (label: string, available: number | null | undefined, total: number | null | undefined) => {
    const share = taken(available ?? null, total ?? null);
    const value = t(`可用 ${gb(available ?? null)} / ${gb(total ?? null)}`, `${gb(available ?? null)} of ${gb(total ?? null)} free`);
    return (
      <div className="flex items-center gap-3">
        <span className="w-16 shrink-0 text-muted-foreground">{label}</span>
        <Meter share={share} tone={m.current && isTight(share) ? "destructive" : "primary"} label={`${label} ${value}`} className="flex-1" />
        <span className="w-44 shrink-0 text-right tabular-nums">{value}</span>
      </div>
    );
  };
  return (
    <Sheet open onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="w-full! overflow-y-auto sm:max-w-lg!">
        <SheetHeader className="pr-12">
          <SheetTitle className="flex flex-wrap items-center gap-2 text-lg">
            {m.alias}
            <Badge variant="outline">{t("SSH · 只能看", "SSH · view only")}</Badge>
            <Badge variant={tone}>{words}</Badge>
          </SheetTitle>
          <SheetDescription>
            {m.name && m.name !== m.alias && t(`它自称 ${m.name} · `, `calls itself ${m.name} · `)}
            {m.system && `${m.system.os} ${m.system.arch} · `}
            {m.version && `Popsicle ${m.version} · `}
            {seenWords(t, m)}
          </SheetDescription>
        </SheetHeader>
        <div className="space-y-6 px-4 pb-6">
          <SshNotices machines={[m]} />
          <Button variant="outline" size="sm" disabled={looking} onClick={() => void look()}>
            {looking ? t("正在看…", "Looking…") : t("现在再看一次", "Look again now")}
          </Button>

          <section>
            <h3 className="section-title">{t("资源", "Resources")}</h3>
            <div className="space-y-1.5 text-sm">
              <div className="flex items-center gap-3">
                <span className="w-16 shrink-0 text-muted-foreground">{t("名额", "Slots")}</span>
                <Meter share={slots ? slots_used / slots : null} label={t(`用了 ${slots_used} 个，共 ${slots} 个`, `${slots_used} of ${slots} in use`)} className="flex-1" />
                <span className="w-44 shrink-0 text-right tabular-nums">{slots ? `${slots_used} / ${slots}` : "—"}</span>
              </div>
              {row(t("内存", "Memory"), m.system?.memory_available_bytes, m.system?.memory_total_bytes)}
              {row(t("磁盘", "Disk"), m.disk?.available_bytes, m.disk?.total_bytes)}
              <p className="text-xs text-muted-foreground">{t("磁盘量的是 Popsicle 自己文件所在的卷。项目工作盘在哪、还剩多少，不知道。", "The disk is the volume of Popsicle's own files. Where projects work, and how much is left there, is not known.")}</p>
            </div>
          </section>

          <section>
            <h3 className="section-title">{t("它的任务", "Its jobs")}</h3>
            <div className="space-y-1.5 text-sm">
              <p className="text-muted-foreground">{openWords(t, m) === "—" ? t("没有 Popsicle 任务在排队或在跑", "no Popsicle job is queued or running") : openWords(t, m)}</p>
              {jobs.slice(0, 8).map((j) => {
                const [word, look] = anyJobWords(t, j);
                const ran = j.attempts.at(-1)?.run_secs;
                return (
                  <button key={j.id} type="button" className="flex w-full items-center gap-2 rounded-md py-0.5 text-left hover:bg-muted" onClick={() => navigate({ kind: "machines", tab: "queue", job: j.id })}>
                    <Badge variant={look}>{word}</Badge>
                    <span className="font-mono text-xs">{j.check}</span>
                    <span className="min-w-0 flex-1 truncate text-muted-foreground">
                      {j.project} · {j.issue_key}
                    </span>
                    {ran !== undefined && <span className="text-xs text-muted-foreground tabular-nums">{duration(ran)}</span>}
                  </button>
                );
              })}
            </div>
          </section>

          <section>
            <h3 className="section-title">{t("登记", "Registration")}</h3>
            <div className="space-y-2 text-sm">
              {m.project_linked === false && <p className="text-muted-foreground">{t("当前项目在那台机器上没有关联。能看到任务，不等于能在那里接单。", "This project is not linked to it there. Seeing its jobs does not mean it may run there.")}</p>}
              <p className="text-muted-foreground">
                {t("身份 ", "Identity ")}
                <code className="text-foreground">{m.identity}</code>
              </p>
              <p className="text-muted-foreground">{t("不再看它，只改这台电脑上的登记：", "Stop looking at it; only this computer forgets it:")}</p>
              <CopyCommand command={`popsicle machine remove --ssh ${m.alias}`} />
            </div>
          </section>
        </div>
      </SheetContent>
    </Sheet>
  );
}
