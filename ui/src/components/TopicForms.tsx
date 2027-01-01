import { useMemo, useState } from "react";
import { Plus } from "lucide-react";
import type { IssueInfo } from "../hooks/useApi";
import { useAction, useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import { NativeSelect } from "@/components/ui/native-select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

/** Issues that can still join a topic: open, in none, and not started. */
function useFree(): IssueInfo[] {
  const { data } = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  return useMemo(() => (data?.issues ?? []).filter((i) => i.status !== "done" && !i.topic && !i.active_run_id).sort((a, b) => b.key.localeCompare(a.key, undefined, { numeric: true })), [data]);
}

/** Put one more issue into an open topic. */
export function AddIssue({ topic, done }: { topic: string; done: () => void }) {
  const t = useT();
  const free = useFree();
  const [key, setKey] = useState("");
  const [alone, setAlone] = useState(false);
  const { act, busy, failure } = useAction(done);
  return (
    <form
      className="flex flex-wrap items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void act("POST", `/v1/topics/${encodeURIComponent(topic)}/issues/${encodeURIComponent(key)}`, { alone }).then(() => setKey(""));
      }}
    >
      <NativeSelect className="min-w-0 flex-1" value={key} onChange={(e) => setKey(e.target.value)} aria-label={t("追加哪个 issue", "Issue to add")}>
        <option value="">{free.length ? t("追加一个还没开始的 issue…", "Add an issue that has not started…") : t("没有可以追加的 issue", "No issue can be added")}</option>
        {free.map((i) => (
          <option key={i.key} value={i.key}>
            {i.key} {i.title}
          </option>
        ))}
      </NativeSelect>
      <label className="flex items-center gap-1.5 text-xs text-muted-foreground" title={t("协议、数据库结构这类高风险改动先单独验一次", "For risky changes such as protocols and schemas")}>
        <input type="checkbox" checked={alone} onChange={(e) => setAlone(e.target.checked)} />
        {t("先单验", "verify alone first")}
      </label>
      <Button type="submit" variant="outline" size="sm" disabled={!key || busy}>
        {t("追加", "Add")}
      </Button>
      {failure && <div className="error-box w-full">{failure}</div>}
    </form>
  );
}

/** Make a topic of some issues. */
export function NewTopic({ done }: { done: () => void }) {
  const t = useT();
  const free = useFree();
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const { act, busy, failure } = useAction(done);
  if (!open) {
    return (
      <Button type="button" size="sm" onClick={() => setOpen(true)}>
        <Plus className="h-4 w-4" /> {t("新建议题", "New topic")}
      </Button>
    );
  }
  const toggle = (key: string) => setPicked((p) => (p.includes(key) ? p.filter((k) => k !== key) : [...p, key]));
  return (
    <form
      className="card w-full space-y-3 p-4"
      onSubmit={(e) => {
        e.preventDefault();
        void act("POST", "/v1/topics", { title, issues: picked });
      }}
    >
      <p className="text-sm text-muted-foreground">
        {t("适合一起进同一个 PR、改同一批文件，或一起验收才有意义的 issue。一个不通过，全部都不能完成。", "For issues that go into one pull request, change the same files, or are only worth accepting together. None is done until all pass.")}
      </p>
      <Input  value={title} onChange={(e) => setTitle(e.target.value)} placeholder={t("议题标题", "Title")} autoFocus />
      <div className="max-h-56 space-y-0.5 overflow-y-auto">
        {free.length === 0 && <div className="empty">{t("没有还没开始的 issue；议题建好后也能追加", "No issue that has not started; you can add some later")}</div>}
        {free.map((i) => (
          <label key={i.key} className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 text-sm hover:bg-muted">
            <input type="checkbox" checked={picked.includes(i.key)} onChange={() => toggle(i.key)} />
            <span className="w-[4.5rem] shrink-0 font-mono text-xs text-muted-foreground">{i.key}</span>
            <span className="min-w-0 flex-1 truncate">{i.title}</span>
          </label>
        ))}
      </div>
      {failure && <div className="error-box">{failure}</div>}
      <div className="flex gap-2">
        <Button type="submit" size="sm" disabled={!title.trim() || busy}>
          {t(`建立，含 ${picked.length} 个 issue`, `Create with ${picked.length} issue(s)`)}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={() => setOpen(false)}>
          {t("取消", "Cancel")}
        </Button>
      </div>
    </form>
  );
}
