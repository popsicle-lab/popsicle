import type { Navigate, Page } from "../../app/router";
import { Facts } from "../../components/Facts";
import { Loading } from "../../components/Loading";
import { useLoad } from "../../hooks/useLoad";
import { useSshLook } from "../../hooks/useSshLook";
import { useT } from "../../i18n/t";
import { duration, needsSomebody, unsettled, type Job, type Machine } from "../../lib/machines";
import { fromSsh, withoutDetails, type SshMachine, type SshQueue } from "../../lib/ssh";
import { MachineSheet } from "./MachineSheet";
import { MachineTable } from "./MachineTable";
import { Queue } from "./Queue";
import { SshMachineSheet } from "./SshMachineSheet";
import { SshNotices } from "./SshNotices";
import { useCallback, useState } from "react";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";

const STEP = 100;

/** Which machine is busy, what waits for what, and what a check wrote (PDR-031, T-CU-0056); machines over SSH beside this one (PDR-037). */
export function Machines({ page, navigate }: { page: Extract<Page, { kind: "machines" }>; navigate: Navigate }) {
  const t = useT();
  const [limit, setLimit] = useState(STEP);
  // Machines and the queue are shared by projects; no change feed covers them.
  const machines = useLoad<{ machines: Machine[]; ssh_machines?: SshMachine[]; ssh_error?: string }>("/v1/machines", 5000);
  const queue = useLoad<{ jobs: Job[]; more: number; ssh_machines?: SshQueue[] }>(`/v1/queue?limit=${limit}`, 5000);
  const ssh = machines.data?.ssh_machines ?? [];
  const sshQueues = queue.data?.ssh_machines ?? [];
  const [reloadMachines, reloadQueue] = [machines.reload, queue.reload];
  const reload = useCallback(() => {
    reloadMachines();
    reloadQueue();
  }, [reloadMachines, reloadQueue]);
  const { looking, look } = useSshLook(ssh.length > 0, reload);
  const list = machines.data?.machines.filter((m) => m.acceptance.state !== "retired") ?? [];
  const jobs = queue.data?.jobs ?? [];
  const queued = jobs.filter((j) => j.state === "queued");
  const bad = unsettled(jobs);
  const troubled = list.filter(needsSomebody).length + ssh.filter((m) => !m.current).length;
  // What is out of date is not counted as if it were so now.
  const current = ssh.filter((m) => m.current);
  const hiddenQueued = current.reduce((n, m) => n + withoutDetails(m)[1], 0);
  const sshQueued = current.reduce((n, m) => n + (m.open_jobs?.queued ?? 0), hiddenQueued);
  const slots = list.reduce((n, m) => n + m.capacity.slots, 0);
  const used = list.reduce((n, m) => n + m.capacity.slots_used, 0);
  const longest = duration(Math.max(0, ...queued.map((j) => j.waiting_secs ?? 0)));
  const unseen = ssh.length - current.length;
  const queuedNote = [
    sshQueued > 0 ? t(`本机 ${queued.length} 个，SSH 机器 ${sshQueued} 个`, `${queued.length} here, ${sshQueued} over SSH`) : queued.length > 0 && t(`最久等了 ${longest}`, `longest ${longest}`),
    hiddenQueued > 0 && t(`其中 ${hiddenQueued} 个没有详情`, `${hiddenQueued} of them without details`),
    unseen > 0 && t(`不含看不到的 ${unseen} 台`, `not counting ${unseen} machine(s) out of sight`),
  ]
    .filter(Boolean)
    .join(t("；", "; "));
  const open = machines.data?.machines.find((m) => m.id === page.machine);
  const openSsh = ssh.find((m) => `ssh:${m.alias}` === page.machine);
  const go = (change: Partial<typeof page>, replace = true) => navigate({ ...page, ...change }, replace);
  return (
    <div className="page space-y-5">
      <h1 className="page-title">{t("机器与队列", "Machines and queue")}</h1>
      {machines.data && queue.data && (
        <Facts
          facts={[
            { label: t("在线机器", "Machines online"), value: `${list.filter((m) => m.online).length + ssh.filter((m) => m.current).length} / ${list.length + ssh.length}` },
            { label: ssh.length > 0 ? t("本机名额", "Slots in use here") : t("名额", "Slots in use"), value: `${used} / ${slots}` },
            {
              label: t("排队", "Queued"),
              value: queued.length + sshQueued,
              note: queuedNote,
              onOpen: () => go({ tab: "queue", state: "queued" }, false),
            },
            {
              label: t("要处理", "Needs a look"),
              value: troubled + bad.size,
              note: t(`${troubled} 台机器，${bad.size} 个任务`, `${troubled} machine(s), ${bad.size} job(s)`),
              tone: troubled + bad.size > 0 ? "warning" : undefined,
              onOpen: bad.size > 0 ? () => go({ tab: "queue", state: "unsettled" }, false) : undefined,
            },
          ]}
        />
      )}
      {ssh.length > 0 && <SshNotices machines={ssh} />}
      {machines.data?.ssh_error && (
        <div role="alert" className="error-box">
          {machines.data.ssh_error}
        </div>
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
          {machines.data && <MachineTable machines={machines.data.machines} ssh={ssh} selected={page.machine} onOpen={(machine) => go({ machine }, false)} />}
        </TabsContent>
        <TabsContent value="queue">
          {queue.error && <div className="error-box">{queue.error}</div>}
          {!queue.data && !queue.error && (
            <div className="card">
              <Loading rows={8} />
            </div>
          )}
          {queue.data && <Queue jobs={[...jobs, ...sshQueues.flatMap(fromSsh)]} ssh={sshQueues} more={queue.data.more} unsettled={bad} page={page} navigate={navigate} reload={queue.reload} onMore={() => setLimit((n) => n + STEP)} />}
        </TabsContent>
      </Tabs>
      {ssh.length > 0 && <p className="text-xs text-muted-foreground">{t("SSH 机器只能看，不从这里派任务。只看得到 Popsicle 的任务：GitHub runner、手工锁和其它负载不在内，所以没有任务不等于机器空闲。", "Machines over SSH can only be looked at; no work is sent there from here. Only Popsicle's jobs are seen, not GitHub runners, locks taken by hand or other load: a machine without jobs is not necessarily idle.")}</p>}
      {openSsh && <SshMachineSheet key={openSsh.alias} machine={openSsh} queue={sshQueues.find((q) => q.alias === openSsh.alias)} looking={looking} look={look} navigate={navigate} onClose={() => go({ machine: undefined })} />}
      {open && <MachineSheet key={open.id} machine={open} jobs={jobs} navigate={navigate} reload={machines.reload} onClose={() => go({ machine: undefined })} />}
    </div>
  );
}
