import { useState, type ReactNode } from "react";
import type { Navigate } from "../../app/router";
import { Meter } from "../../components/Meter";
import { useAction } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { disk, duration, gb, isTight, jobWords, memory, standingOf, standingWords, type Job, type Machine } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { formatTime } from "../../lib/time";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";

interface Props {
  machine: Machine;
  jobs: Job[];
  navigate: Navigate;
  reload: () => void;
  onClose: () => void;
}

type Asking = "pause" | "rename" | "slots" | "retire" | null;

/** Everything about one machine, and what can be done with it. */
export function MachineSheet({ machine: m, jobs, navigate, reload, onClose }: Props) {
  const t = useT();
  const { act, busy, failure } = useAction(reload);
  const [asking, setAsking] = useState<Asking>(null);
  const [text, setText] = useState("");
  const [words, tone] = standingWords(t, m);
  const path = `/v1/machines/${encodeURIComponent(m.id)}`;
  const linked = !m.refusals.some((r) => r.code === "not_linked");
  const recent = jobs.filter((j) => j.attempts.some((a) => a.machine_id === m.id)).slice(0, 6);
  const ask = (what: Asking, start = "") => {
    setAsking(what);
    setText(start);
  };
  const run = (method: string, rest: string, body?: unknown) => void act(method, path + rest, body).then(() => setAsking(null));
  const none = t("没有", "none");

  const forms: Record<Exclude<Asking, null>, { label: string; button: string; optional?: boolean; number?: boolean; submit: () => void }> = {
    pause: { label: t("为什么暂停（可不写，别人看得到）", "Why it is paused (optional, others see it)"), button: t("暂停接单", "Pause"), optional: true, submit: () => run("POST", "/acceptance", { state: "paused", reason: text.trim() || undefined }) },
    rename: { label: t("新名字", "New name"), button: t("改名", "Rename"), submit: () => run("POST", "/name", { name: text.trim() }) },
    slots: { label: t("同时最多几个名额", "Slots at the same time"), button: t("改名额", "Change slots"), number: true, submit: () => run("POST", "/capacity", { slots: Number(text) }) },
    retire: { label: t("停用后不再接单，也不在汇总里。为什么停用（可不写）", "A retired machine takes no work and is left out of the totals. Why (optional)"), button: t("确认停用", "Retire it"), optional: true, submit: () => run("POST", "/acceptance", { state: "retired", reason: text.trim() || undefined }) },
  };
  const form = asking && forms[asking];

  return (
    <Sheet open onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="w-full! overflow-y-auto sm:max-w-lg!">
        <SheetHeader className="pr-12">
          <SheetTitle className="flex flex-wrap items-center gap-2 text-lg">
            {m.name}
            {m.local && <Badge variant="outline">{t("本机", "this machine")}</Badge>}
            <Badge variant={tone}>{words}</Badge>
          </SheetTitle>
          <SheetDescription>
            {m.system.os} {m.system.arch}
            {m.system.cpus && t(` · ${m.system.cpus} 核`, ` · ${m.system.cpus} CPUs`)} · {t("观测于 ", "observed ")}
            {formatTime(m.observation.at)}
            {m.observation.stale && t("（已过期）", " (out of date)")}
          </SheetDescription>
        </SheetHeader>
        <div className="space-y-6 px-4 pb-6">
          {m.refusals.length > 0 && (
            <ul className="space-y-1 rounded-md bg-warning/10 px-3 py-2 text-sm text-warning">
              {m.refusals.map((r) => (
                <li key={r.code}>
                  {reasonText(t, { code: r.code, args: {} }, r.message)}
                  {r.code === "paused" && m.acceptance.reason && `：${m.acceptance.reason}`}
                </li>
              ))}
            </ul>
          )}

          <div className="space-y-2">
            <div className="flex flex-wrap gap-2">
              {m.acceptance.state === "accepting" ? (
                <Button variant="outline" size="sm" disabled={busy} onClick={() => ask("pause")}>
                  {t("暂停接单…", "Pause…")}
                </Button>
              ) : (
                <Button size="sm" disabled={busy} onClick={() => run("POST", "/acceptance", { state: "accepting" })}>
                  {t("恢复接单", "Resume")}
                </Button>
              )}
              <Button variant="outline" size="sm" disabled={busy} onClick={() => ask("slots", String(m.capacity.slots))}>
                {t("改名额…", "Change slots…")}
              </Button>
              <Button variant="outline" size="sm" disabled={busy} onClick={() => ask("rename", m.name)}>
                {t("改名…", "Rename…")}
              </Button>
              <Button variant="outline" size="sm" disabled={busy} onClick={() => run(linked ? "DELETE" : "POST", "/project", linked ? undefined : {})}>
                {linked ? t("不给这个项目用", "Take it from this project") : t("给这个项目用", "Offer it to this project")}
              </Button>
              {m.acceptance.state !== "retired" && (
                <Button variant="destructive" size="sm" disabled={busy} onClick={() => ask("retire")}>
                  {t("停用…", "Retire…")}
                </Button>
              )}
            </div>
            {form && (
              <form
                className="space-y-2 rounded-md border p-3"
                onSubmit={(e) => {
                  e.preventDefault();
                  form.submit();
                }}
              >
                <label className="block text-xs text-muted-foreground" htmlFor="machine-form">
                  {form.label}
                </label>
                <Input key={asking} id="machine-form" autoFocus autoComplete="off" type={form.number ? "number" : "text"} min={form.number ? 1 : undefined} value={text} onChange={(e) => setText(e.target.value)} />
                <div className="flex gap-2">
                  <Button type="submit" size="sm" variant={asking === "retire" ? "destructive" : "default"} disabled={busy || (!form.optional && !text.trim())}>
                    {form.button}
                  </Button>
                  <Button type="button" size="sm" variant="ghost" onClick={() => setAsking(null)}>
                    {t("取消", "Cancel")}
                  </Button>
                </div>
              </form>
            )}
            {failure && (
              <div role="alert" className="error-box">
                {failure}
              </div>
            )}
          </div>

          <Part title={t("资源", "Resources")}>
            <Row label={t("名额", "Slots")} share={m.capacity.slots_used / m.capacity.slots} value={`${m.capacity.slots_used} / ${m.capacity.slots}`} />
            <Row label={t("内存", "Memory")} share={memory(m)} short={isTight(memory(m))} value={t(`可用 ${gb(m.observation.memory_available_bytes)} / ${gb(m.system.memory_total_bytes)}`, `${gb(m.observation.memory_available_bytes)} of ${gb(m.system.memory_total_bytes)} free`)} />
            <Row label={t("磁盘", "Disk")} share={disk(m)} short={isTight(disk(m))} value={t(`可用 ${gb(m.observation.disk_available_bytes)} / ${gb(m.system.disk_total_bytes)}`, `${gb(m.observation.disk_available_bytes)} of ${gb(m.system.disk_total_bytes)} free`)} />
          </Part>

          <Part title={t("正在跑", "Running")}>
            {m.in_use.length === 0 && <p className="text-muted-foreground">{none}</p>}
            {m.in_use.map((r) => (
              <p key={r.id} className="flex gap-2">
                <span className="min-w-0 flex-1 truncate">{r.holder}</span>
                {r.exclusive.length > 0 && <span className="text-muted-foreground">{t(`独占 ${r.exclusive.join("、")}`, `alone with ${r.exclusive.join(", ")}`)}</span>}
                <span className="text-muted-foreground tabular-nums">
                  {t(`${r.slots} 个名额`, `${r.slots} slot(s)`)} · {formatTime(r.since)}
                </span>
              </p>
            ))}
          </Part>

          <Part title={t("在这里跑过的", "Ran here")}>
            {recent.length === 0 && <p className="text-muted-foreground">{t("最近没有", "nothing lately")}</p>}
            {recent.map((j) => {
              const [word, look] = jobWords(t, standingOf(j));
              const last = j.attempts.filter((a) => a.machine_id === m.id).at(-1);
              return (
                <button key={j.id} type="button" className="flex w-full items-center gap-2 rounded-md py-0.5 text-left hover:bg-muted" onClick={() => navigate({ kind: "machines", tab: "queue", job: j.id })}>
                  <Badge variant={look}>{word}</Badge>
                  <span className="font-mono text-xs">{j.check}</span>
                  <span className="min-w-0 flex-1 truncate text-muted-foreground">
                    {j.issue_key} · {j.stage}
                  </span>
                  {last && <span className="text-xs text-muted-foreground tabular-nums">{duration(last.run_secs)}</span>}
                </button>
              );
            })}
          </Part>

          <Part title={t("能做什么", "What it can do")}>
            <Tags label={t("角色", "Roles")} list={m.capacity.roles} none={none} />
            <Tags label={t("工具", "Tools")} list={m.capacity.tools} none={none} />
            <Tags label={t("资源池", "Pools")} list={m.pools} none={none} />
            <Tags label={t("执行器", "Executors")} list={m.executors.map((e) => e.name)} none={none} />
            <Tags label={t("项目", "Projects")} list={m.projects.map((p) => p.name)} none={none} />
          </Part>
        </div>
      </SheetContent>
    </Sheet>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h3 className="section-title">{title}</h3>
      <div className="space-y-1.5 text-sm">{children}</div>
    </section>
  );
}

function Row({ label, share, value, short = false }: { label: string; share: number | null; value: string; short?: boolean }) {
  return (
    <div className="flex items-center gap-3">
      <span className="w-16 shrink-0 text-muted-foreground">{label}</span>
      <Meter share={share} tone={short ? "destructive" : "primary"} label={`${label} ${value}`} className="flex-1" />
      <span className="w-44 shrink-0 text-right tabular-nums">{value}</span>
    </div>
  );
}

function Tags({ label, list, none }: { label: string; list: string[]; none: string }) {
  return (
    <div className="flex gap-3">
      <span className="w-16 shrink-0 text-muted-foreground">{label}</span>
      <span className="flex flex-wrap gap-1.5">
        {list.length === 0 && <span className="text-muted-foreground">{none}</span>}
        {list.map((x) => (
          <Badge key={x}>{x}</Badge>
        ))}
      </span>
    </div>
  );
}
