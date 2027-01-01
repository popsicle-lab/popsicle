import { useState } from "react";
import type { Page } from "../app/router";
import { reasonText, type Reason } from "../lib/reason";
import { useT } from "../i18n/t";
import { CopyCommand } from "./CopyCommand";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";

export interface Offer {
  issue: string | null;
  topic: string | null;
  title: string;
  run_id: string | null;
  stage: string | null;
  directory: string | null;
  command: string;
  why: string;
  reason?: Reason;
}

export interface Next {
  answer: "do" | "wait" | "none";
  offer?: Offer;
  others?: Offer[];
  waiting?: { issue: string; title: string; priority: string; why: string; reason?: Reason }[];
}

const fullCommand = (o: Offer) => (o.directory ? `cd '${o.directory}' && ${o.command}` : o.command);

/** The answer of `popsicle next`: what to do now, and what waits for what. `few` of each at first. */
export function NextWork({ work, few, navigate }: { work: Next; few: number; navigate: (p: Page) => void }) {
  const t = useT();
  const [all, setAll] = useState(false);
  const issue = (key: string) => (
    <button type="button" className="link-key" onClick={() => navigate({ kind: "issues", selectedKey: key })}>
      {key}
    </button>
  );
  const others = work.others ?? [];
  const waiting = work.waiting ?? [];
  const cut = <X,>(list: X[]) => (all ? list : list.slice(0, few));
  const hidden = others.length + waiting.length - cut(others).length - cut(waiting).length;
  const row = (o: Offer, first: boolean) => (
    <div key={o.command} className="flex flex-wrap items-center gap-x-2 gap-y-1 border-t py-2 text-sm first:border-t-0">
      <Badge variant={first ? "info" : "neutral"}>{first ? t("做这个", "do this") : t("也可以做", "or this")}</Badge>
      {o.issue ? issue(o.issue) : <span className="font-mono text-xs">{o.topic}</span>}
      <span className="min-w-40 flex-1 truncate" title={o.title}>
        {o.title}
      </span>
      <span className="max-w-full text-xs wrap-anywhere text-muted-foreground">{reasonText(t, o.reason, o.why)}</span>
      {!first && <CopyCommand short command={fullCommand(o)} />}
      {first && <CopyCommand command={fullCommand(o)} />}
    </div>
  );
  return (
    <div>
      {work.answer === "none" && <p className="text-sm text-muted-foreground">{t("没有剩余工作。", "Nothing is left to do.")}</p>}
      {work.answer === "wait" && <p className="text-sm text-muted-foreground">{t("现在都做不了：", "Nothing can be done now:")}</p>}
      {work.offer && row(work.offer, true)}
      {cut(others).map((o) => row(o, false))}
      {cut(waiting).map((w) => (
        <div key={w.issue} className="flex flex-wrap items-center gap-x-2 gap-y-1 border-t py-2 text-sm first:border-t-0">
          <Badge variant="warning">{t("在等", "waits")}</Badge>
          {issue(w.issue)}
          <span className="min-w-40 flex-1 truncate" title={w.title}>
            {w.title}
          </span>
          <span className="max-w-full text-xs wrap-anywhere text-muted-foreground">{reasonText(t, w.reason, w.why)}</span>
        </div>
      ))}
      {(hidden > 0 || all) && (
        <Button type="button" variant="ghost" size="sm" className="mt-1" onClick={() => setAll(!all)}>
          {all ? t("收起", "Show fewer") : t(`再显示 ${hidden} 个`, `Show ${hidden} more`)}
        </Button>
      )}
    </div>
  );
}
