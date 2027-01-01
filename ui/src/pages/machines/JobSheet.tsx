import { useEffect, useRef, useState } from "react";
import type { Navigate } from "../../app/router";
import { CopyCommand } from "../../components/CopyCommand";
import { Loading } from "../../components/Loading";
import { Segmented } from "../../components/Segmented";
import { useAction, useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { duration, jobWords, standingOf, type Job } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { formatTime } from "../../lib/time";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";

/** One background check: why it waits, each attempt, and what it wrote. */
export function JobSheet({ job, navigate, reload, onClose }: { job: Job; navigate: Navigate; reload: () => void; onClose: () => void }) {
  const t = useT();
  const { act, busy, failure } = useAction(reload);
  const [number, setNumber] = useState(job.attempts.at(-1)?.number);
  const attempt = job.attempts.find((a) => a.number === number) ?? job.attempts.at(-1);
  const [words, tone] = jobWords(t, standingOf(job));
  const going = job.state === "queued" || job.state === "running";
  const path = `/v1/queue/${encodeURIComponent(job.id)}`;
  return (
    <Sheet open onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="w-full! overflow-hidden sm:max-w-3xl!">
        <SheetHeader className="pr-12">
          <SheetTitle className="flex flex-wrap items-center gap-2 text-lg">
            <span className="font-mono">{job.check}</span>
            <Badge variant={tone}>{words}</Badge>
          </SheetTitle>
          <SheetDescription>
            {job.project} · {job.stage} · <span className="font-mono">{job.commit.slice(0, 10)}</span> · {t("提交于 ", "submitted ")}
            {formatTime(job.submitted_at)}
          </SheetDescription>
        </SheetHeader>
        <div className="flex min-h-0 flex-1 flex-col gap-4 px-4 pb-4">
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="outline" size="sm" onClick={() => navigate({ kind: "pipeline", runId: job.run_id })}>
              {t("打开 run", "Open the run")}
            </Button>
            <Button variant="outline" size="sm" onClick={() => navigate({ kind: "issues", selectedKey: job.issue_key })}>
              {job.issue_key}
            </Button>
            {going && (
              <Button variant="destructive" size="sm" disabled={busy} onClick={() => void act("POST", `${path}/cancel`, {})}>
                {t("取消任务", "Cancel the job")}
              </Button>
            )}
            {!going && job.outcome !== "passed" && (
              <Button size="sm" disabled={busy} onClick={() => void act("POST", `${path}/retry`, {})}>
                {t("重跑", "Run again")}
              </Button>
            )}
            {job.attempts.length > 1 && (
              <span className="ml-auto">
                <Segmented label={t("第几次尝试", "Attempt")} value={String(attempt?.number)} onChange={(v) => setNumber(Number(v))} options={job.attempts.map((a) => ({ value: String(a.number), label: t(`第 ${a.number} 次`, `#${a.number}`) }))} />
              </span>
            )}
          </div>
          {failure && (
            <div role="alert" className="error-box">
              {failure}
            </div>
          )}
          {job.state === "queued" && (
            <ul className="space-y-1 rounded-md bg-muted px-3 py-2 text-sm">
              <li>{t(`已经等了 ${duration(job.waiting_secs ?? 0)}`, `waiting for ${duration(job.waiting_secs ?? 0)}`)}</li>
              {job.waiting_for.map((w) => (
                <li key={w.message} className={w.lasting ? "text-destructive" : "text-muted-foreground"}>
                  {w.reasons?.map((r) => reasonText(t, r, w.message)).join(t("；", "; ")) ?? w.message}
                  {w.lasting && t("（等下去也没用，要改配置）", " (waiting will not help; something has to change)")}
                </li>
              ))}
            </ul>
          )}
          {job.note && <p className="text-sm text-muted-foreground">{job.note}</p>}
          {attempt ? (
            <>
              <p className="text-sm text-muted-foreground">
                {attempt.machine} · {formatTime(attempt.started_at)} · {t(`排队 ${duration(attempt.queued_secs)}，执行 ${duration(attempt.run_secs)}`, `queued ${duration(attempt.queued_secs)}, ran ${duration(attempt.run_secs)}`)}
              </p>
              {attempt.outcome !== "passed" && attempt.detail && !attempt.log && <p className="error-box">{attempt.detail}</p>}
              {attempt.outcome === null ? (
                <p className="text-sm text-muted-foreground">{t("还在跑；日志在它结束时写下。", "Still running; the log is written when it ends.")}</p>
              ) : (
                <Log key={attempt.number} job={job.id} attempt={attempt.number} path={attempt.log} />
              )}
            </>
          ) : (
            <p className="text-sm text-muted-foreground">{t("还没有执行过。", "It has not run yet.")}</p>
          )}
        </div>
      </SheetContent>
    </Sheet>
  );
}

interface LogPart {
  text: string;
  size: number;
  given: number;
  cut: boolean;
  path: string;
}

const PART = 64 * 1024;
const MOST = 4 * 1024 * 1024;

function Log({ job, attempt, path }: { job: string; attempt: number; path: string | null }) {
  const t = useT();
  const [bytes, setBytes] = useState(PART);
  const { data, error } = useLoad<{ log: LogPart }>(path && `/v1/queue/${encodeURIComponent(job)}/log?attempt=${attempt}&bytes=${bytes}`);
  const box = useRef<HTMLPreElement>(null);
  const log = data?.log;
  // What went wrong is at the end.
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [log?.given]);
  if (!path) return <p className="text-sm text-muted-foreground">{t("这次没有写下日志。", "It left no log.")}</p>;
  if (error) return <div className="error-box">{error}</div>;
  if (!log) return <Loading rows={8} />;
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        <span className="min-w-0 flex-1 truncate font-mono" title={log.path}>
          {log.path}
        </span>
        <CopyCommand short command={`less +G '${log.path}'`} />
      </div>
      {log.cut && (
        <p className="flex items-center gap-2 text-xs text-warning">
          {t(`只显示最后 ${Math.round(log.given / 1024)} KB，共 ${Math.round(log.size / 1024)} KB。`, `The last ${Math.round(log.given / 1024)} KB of ${Math.round(log.size / 1024)} KB.`)}
          {bytes < MOST && (
            <button type="button" className="text-primary hover:underline" onClick={() => setBytes(Math.min(MOST, bytes * 8))}>
              {t("多看一些", "Show more")}
            </button>
          )}
        </p>
      )}
      <pre ref={box} tabIndex={0} aria-label={t("日志", "Log")} className="min-h-0 flex-1 overflow-auto rounded-md border bg-background p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap wrap-anywhere">
        {log.text || t("（日志是空的）", "(the log is empty)")}
      </pre>
    </div>
  );
}
