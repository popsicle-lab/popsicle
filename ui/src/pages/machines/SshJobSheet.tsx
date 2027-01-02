import { CopyCommand } from "../../components/CopyCommand";
import { useT } from "../../i18n/t";
import { duration } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { anyJobWords, waited, type AnyJob, type SshQueue } from "../../lib/ssh";
import { formatTime } from "../../lib/time";
import { SshNotices } from "./SshNotices";
import { Badge } from "@/components/ui/badge";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";

/** A job on a machine over SSH: what was seen of it, and where to do something about it. */
export function SshJobSheet({ job, over, onClose }: { job: AnyJob; over: SshQueue; onClose: () => void }) {
  const t = useT();
  const [words, tone] = anyJobWords(t, job);
  const last = job.attempts.at(-1);
  const there = job.id.slice(over.alias.length + 1);
  const facts: [string, string][] = [
    [t("机器", "Machine"), `SSH ${over.alias}`],
    [t("任务", "Job"), job.id],
    [t("看到于", "Seen"), formatTime(over.seen_at)],
    [t("提交", "Commit"), job.commit],
    [t("提交于", "Submitted"), formatTime(job.submitted_at)],
    [t("排队", "Waited"), waited(job)],
    [t("执行", "Ran"), last ? duration(last.run_secs) : "—"],
    ...(job.finished_at ? [[t("结束于", "Ended"), formatTime(job.finished_at)] as [string, string]] : []),
  ];
  return (
    <Sheet open onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="w-full! overflow-y-auto sm:max-w-lg!">
        <SheetHeader className="pr-12">
          <SheetTitle className="flex flex-wrap items-center gap-2 text-lg">
            <span className="font-mono">{job.check}</span>
            <Badge variant={tone}>{words}</Badge>
          </SheetTitle>
          <SheetDescription>
            {job.project} · {job.issue_key} · {job.stage}
          </SheetDescription>
        </SheetHeader>
        <div className="space-y-5 px-4 pb-6 text-sm">
          <SshNotices machines={[over]} />
          {job.processGone && <p className="text-warning">{t("记着在跑，但它的进程已经不在了。那台机器下次用队列时会自己对账。", "Noted as running, but its process is gone. That machine settles it when its queue is used next.")}</p>}
          <dl className="grid grid-cols-[5rem_minmax(0,1fr)] gap-x-3 gap-y-1.5">
            {facts.map(([label, value]) => (
              <div key={label} className="contents">
                <dt className="text-muted-foreground">{label}</dt>
                <dd className="tabular-nums wrap-anywhere">{value}</dd>
              </div>
            ))}
          </dl>
          {job.waiting_for.length > 0 && (
            <ul className="space-y-1 rounded-md bg-muted px-3 py-2">
              {job.waiting_for.map((w) => (
                <li key={w.message} className={w.lasting ? "text-destructive" : "text-muted-foreground"}>
                  {w.reasons?.map((r) => reasonText(t, r, w.message)).join(t("；", "; ")) ?? w.message}
                </li>
              ))}
            </ul>
          )}
          <div className="space-y-2">
            <p className="text-muted-foreground">{t(`这里只能看。日志、取消和重跑，到 ${over.alias} 上执行：`, `It can only be looked at from here. For its log, or to cancel or run it again, on ${over.alias}:`)}</p>
            <CopyCommand command={`popsicle queue show ${there}`} />
          </div>
        </div>
      </SheetContent>
    </Sheet>
  );
}
