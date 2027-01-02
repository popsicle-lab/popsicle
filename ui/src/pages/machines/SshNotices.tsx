import { CopyCommand } from "../../components/CopyCommand";
import { useT } from "../../i18n/t";
import { problemWords, seenWords, settling, type SshSight } from "../../lib/ssh";

/** Machines over SSH that are out of sight: why, since when, and what to do. */
export function SshNotices({ machines }: { machines: SshSight[] }) {
  const t = useT();
  const lost = machines.filter((m) => !m.current);
  return (
    <ul role="status" className={lost.length > 0 ? "space-y-2" : "sr-only"}>
      {lost.map((m) => {
        const [what, next] = problemWords(t, m);
        const command = settling(m);
        return (
          <li key={m.alias} className="rounded-md bg-warning/10 px-3 py-2 text-sm">
            <p className="text-warning">
              <span className="font-medium">{m.alias}</span>
              {t("：", ": ")}
              {what}
            </p>
            <p className="text-muted-foreground">
              {next}
              {!command && t("。", ".")}
            </p>
            {command && (
              <div className="my-1 max-w-xl">
                <CopyCommand command={command} />
              </div>
            )}
            <p className="text-xs text-muted-foreground">
              {seenWords(t, m)}
              {t("。下面是那时的样子；看不到不说明任务失败。", ". The rest is how it was then. Out of sight does not mean failed.")}
            </p>
          </li>
        );
      })}
    </ul>
  );
}
