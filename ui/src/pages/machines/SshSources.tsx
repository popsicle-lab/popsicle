import { useT } from "../../i18n/t";
import { seenWords, withoutDetails, type SshSight } from "../../lib/ssh";
import { Badge } from "@/components/ui/badge";

/** How many jobs each machine over SSH has, those without details as well: the table below cannot show them (PDR-038). */
export function SshSources({ machines }: { machines: SshSight[] }) {
  const t = useT();
  const known = machines.filter((m) => m.open_jobs);
  if (known.length === 0) return null;
  const count = (running: number, queued: number) => t(`在跑 ${running}，排队 ${queued}`, `${running} running, ${queued} queued`);
  return (
    <section className="card" aria-label={t("SSH 机器上的任务数", "Jobs on machines over SSH")}>
      <ul className="divide-y text-sm">
        {known.map((m) => (
          <li key={m.alias} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-3 py-2 tabular-nums">
            <Badge variant="outline">SSH {m.alias}</Badge>
            <span>{t(`有详情：${count(m.open_jobs?.running ?? 0, m.open_jobs?.queued ?? 0)}`, `with details: ${count(m.open_jobs?.running ?? 0, m.open_jobs?.queued ?? 0)}`)}</span>
            <span>{t(`其他项目，没有详情：${count(...withoutDetails(m))}`, `other projects, without details: ${count(...withoutDetails(m))}`)}</span>
            <span className={`text-xs sm:ml-auto ${m.current ? "text-muted-foreground" : "text-warning"}`}>
              {!m.current && t("已过期，", "out of date, ")}
              {seenWords(t, m)}
            </span>
          </li>
        ))}
      </ul>
      <p className="border-t px-3 py-2 text-xs text-muted-foreground">{t("其他项目是这台电脑上没有的项目。这里只决定列不列出来，不代表有没有权限。", "Other projects are those this computer does not have. That only decides what is listed; it is no permission.")}</p>
    </section>
  );
}
