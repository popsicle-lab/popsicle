import type { Navigate, Page } from "../../app/router";
import { Facts } from "../../components/Facts";
import { Loading } from "../../components/Loading";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { duration, needsSomebody, unsettled, type Job, type Machine } from "../../lib/machines";
import { MachineSheet } from "./MachineSheet";
import { MachineTable } from "./MachineTable";
import { Queue } from "./Queue";
import { useState } from "react";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

const STEP = 100;

/** Which machine is busy, what waits for what, and what a check wrote (PDR-031, T-CU-0056). */
export function Machines({ page, navigate }: { page: Extract<Page, { kind: "machines" }>; navigate: Navigate }) {
  const t = useT();
  const [limit, setLimit] = useState(STEP);
  // Machines and the queue are shared by projects; no change feed covers them.
  const machines = useLoad<{ machines: Machine[] }>("/v1/machines", 5000);
  const queue = useLoad<{ jobs: Job[]; more: number }>(`/v1/queue?limit=${limit}`, 5000);
  const list = machines.data?.machines.filter((m) => m.acceptance.state !== "retired") ?? [];
  const jobs = queue.data?.jobs ?? [];
  const queued = jobs.filter((j) => j.state === "queued");
  const bad = unsettled(jobs);
  const troubled = list.filter(needsSomebody);
  const slots = list.reduce((n, m) => n + m.capacity.slots, 0);
  const used = list.reduce((n, m) => n + m.capacity.slots_used, 0);
  const open = machines.data?.machines.find((m) => m.id === page.machine);
  const go = (change: Partial<typeof page>, replace = true) => navigate({ ...page, ...change }, replace);
  return (
    <div className="page space-y-5">
      <h1 className="page-title">{t("机器与队列", "Machines and queue")}</h1>
      {machines.data && queue.data && (
        <Facts
          facts={[
            { label: t("在线机器", "Machines online"), value: `${list.filter((m) => m.online).length} / ${list.length}` },
            { label: t("名额", "Slots in use"), value: `${used} / ${slots}` },
            {
              label: t("排队", "Queued"),
              value: queued.length,
              note: queued.length > 0 && t(`最久等了 ${duration(Math.max(...queued.map((j) => j.waiting_secs ?? 0)))}`, `longest ${duration(Math.max(...queued.map((j) => j.waiting_secs ?? 0)))}`),
              onOpen: () => go({ tab: "queue", state: "queued" }, false),
            },
            {
              label: t("要处理", "Needs a look"),
              value: troubled.length + bad.size,
              note: t(`${troubled.length} 台机器，${bad.size} 个任务`, `${troubled.length} machine(s), ${bad.size} job(s)`),
              tone: troubled.length + bad.size > 0 ? "warning" : undefined,
              onOpen: bad.size > 0 ? () => go({ tab: "queue", state: "unsettled" }, false) : undefined,
            },
          ]}
        />
      )}
      <Tabs value={page.tab ?? "machines"} onValueChange={(v) => navigate({ kind: "machines", tab: v === "queue" ? "queue" : undefined })} className="gap-4">
        <TabsList>
          <TabsTrigger value="machines" className="px-3">
            {t("机器", "Machines")}
          </TabsTrigger>
          <TabsTrigger value="queue" className="px-3">
            {t("队列", "Queue")}
          </TabsTrigger>
        </TabsList>
        <TabsContent value="machines">
          {machines.error && <div className="error-box">{machines.error}</div>}
          {!machines.data && !machines.error && (
            <div className="card">
              <Loading rows={6} />
            </div>
          )}
          {machines.data && <MachineTable machines={machines.data.machines} selected={page.machine} onOpen={(m) => go({ machine: m.id }, false)} />}
        </TabsContent>
        <TabsContent value="queue">
          {queue.error && <div className="error-box">{queue.error}</div>}
          {!queue.data && !queue.error && (
            <div className="card">
              <Loading rows={8} />
            </div>
          )}
          {queue.data && <Queue jobs={jobs} more={queue.data.more} unsettled={bad} page={page} navigate={navigate} reload={queue.reload} onMore={() => setLimit((n) => n + STEP)} />}
        </TabsContent>
      </Tabs>
      {open && <MachineSheet key={open.id} machine={open} jobs={jobs} navigate={navigate} reload={machines.reload} onClose={() => go({ machine: undefined })} />}
    </div>
  );
}
