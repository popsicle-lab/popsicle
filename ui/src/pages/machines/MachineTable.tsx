import { DataTable, type Column } from "../../components/DataTable";
import { Meter } from "../../components/Meter";
import { useT } from "../../i18n/t";
import { disk, gb, isTight, memory, rank, standingWords, taken, type Machine } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { openWords, problemWords, sshStanding, type SshMachine } from "../../lib/ssh";
import { formatTime } from "../../lib/time";
import { Badge } from "@/components/ui/badge";

interface Props {
  machines: Machine[];
  ssh: SshMachine[];
  selected?: string;
  onOpen: (key: string) => void;
}

/** A machine of the registry, or one looked at over SSH. */
type Row = { key: string; here: Machine; ssh?: undefined } | { key: string; ssh: SshMachine; here?: undefined };

/** Every machine on a line of its own, so that they can be compared. */
export function MachineTable({ machines, ssh, selected, onOpen }: Props) {
  const t = useT();
  const rows: Row[] = [...machines.map((m) => ({ key: m.id, here: m })), ...ssh.map((m) => ({ key: `ssh:${m.alias}`, ssh: m }))];
  const slotsOf = (r: Row) => (r.here ?? r.ssh).capacity ?? { slots: 0, slots_used: 0 };
  const memoryOf = (r: Row) => (r.here ? r.here.observation.memory_available_bytes : (r.ssh.system?.memory_available_bytes ?? null));
  const diskOf = (r: Row) => (r.here ? r.here.observation.disk_available_bytes : (r.ssh.disk?.available_bytes ?? null));
  const resource = (share: number | null, available: number | null, total: number | null, what: string, current = true) => (
    <span className="inline-flex items-center gap-2 tabular-nums">
      <Meter share={share} tone={current && isTight(share) ? "destructive" : "primary"} label={t(`${what}可用 ${gb(available)}，共 ${gb(total)}`, `${what}: ${gb(available)} of ${gb(total)} available`)} />
      <span className={current && isTight(share) ? "font-medium text-destructive" : "text-muted-foreground"}>{t(`剩 ${gb(available)}`, `${gb(available)} free`)}</span>
    </span>
  );
  const standing = (r: Row) => {
    if (r.here) {
      const [words, tone] = standingWords(t, r.here);
      const why = r.here.refusals.map((x) => reasonText(t, { code: x.code, args: {} }, x.message)).join(t("；", "; "));
      const { state, reason } = r.here.acceptance;
      return { words, tone, title: why, why: state === "retired" ? "" : state === "paused" ? (reason ?? why) : why };
    }
    const [words, tone] = sshStanding(t, r.ssh);
    const why = r.ssh.current ? (r.ssh.acceptance?.reason ?? "") : problemWords(t, r.ssh)[0];
    return { words, tone, title: why, why };
  };
  const columns: Column<Row>[] = [
    {
      id: "name",
      header: t("机器", "Machine"),
      sort: (r) => r.here?.name ?? r.ssh?.alias ?? "",
      cell: (r) => (
        <span className="flex items-center gap-2 font-medium">
          {r.here ? r.here.name : r.ssh.alias}
          {r.here?.local && <Badge variant="outline">{t("本机", "this one")}</Badge>}
          {r.ssh && <Badge variant="outline">SSH</Badge>}
          {r.ssh?.name && r.ssh.name !== r.ssh.alias && <span className="font-normal text-muted-foreground">{r.ssh.name}</span>}
        </span>
      ),
    },
    {
      id: "standing",
      header: t("状态", "Status"),
      sort: (r) => (r.here ? rank(r.here) : r.ssh.current ? 3 : 0),
      cell: (r) => {
        const { words, tone, title, why } = standing(r);
        return (
          <span className="flex items-center gap-2">
            <Badge variant={tone}>{words}</Badge>
            {why && (
              <span className="max-w-56 truncate text-xs text-muted-foreground" title={title}>
                {why}
              </span>
            )}
          </span>
        );
      },
    },
    ...(ssh.length > 0
      ? [
          {
            id: "seen",
            header: t("看到于", "Seen"),
            sort: (r: Row) => (r.here ? r.here.observation.at : r.ssh.seen_at),
            cell: (r: Row) => <span className={`tabular-nums ${r.ssh && !r.ssh.current ? "text-warning" : "text-muted-foreground"}`}>{formatTime(r.here ? r.here.observation.at : r.ssh.seen_at)}</span>,
          },
        ]
      : []),
    {
      id: "slots",
      header: t("名额", "Slots"),
      sort: (r) => slotsOf(r).slots_used / (slotsOf(r).slots || 1),
      cell: (r) => {
        const { slots, slots_used } = slotsOf(r);
        return (
          <span className="inline-flex items-center gap-2 tabular-nums">
            <Meter share={slots ? slots_used / slots : null} label={t(`用了 ${slots_used} 个，共 ${slots} 个`, `${slots_used} of ${slots} in use`)} />
            {slots ? `${slots_used}/${slots}` : "—"}
          </span>
        );
      },
    },
    {
      id: "memory",
      header: t("内存", "Memory"),
      sort: (r) => memoryOf(r) ?? -1,
      cell: (r) => {
        const total = (r.here ?? r.ssh).system?.memory_total_bytes ?? null;
        return resource(r.here ? memory(r.here) : taken(memoryOf(r), total), memoryOf(r), total, t("内存", "Memory"), r.ssh?.current);
      },
    },
    {
      id: "disk",
      header: t("磁盘", "Disk"),
      sort: (r) => diskOf(r) ?? -1,
      cell: (r) => {
        const total = r.here ? r.here.system.disk_total_bytes : (r.ssh.disk?.total_bytes ?? null);
        return <span title={r.ssh && t("Popsicle 自己文件所在的卷；项目工作盘在哪不知道", "The volume of Popsicle's own files; the disk projects work on is not known")}>{resource(r.here ? disk(r.here) : taken(diskOf(r), total), diskOf(r), total, r.here ? t("磁盘", "Disk") : t("Popsicle 文件所在的卷", "The volume of Popsicle's own files"), r.ssh?.current)}</span>;
      },
    },
    {
      id: "system",
      header: t("系统", "System"),
      sort: (r) => `${(r.here ?? r.ssh).system?.os} ${(r.here ?? r.ssh).system?.arch}`,
      cell: (r) => {
        const system = (r.here ?? r.ssh).system;
        return (
          <span className="text-muted-foreground">
            {system ? `${system.os} ${system.arch}` : "—"}
            {system?.cpus && t(` · ${system.cpus} 核`, ` · ${system.cpus} CPUs`)}
          </span>
        );
      },
    },
    {
      id: "work",
      header: ssh.length > 0 ? t("任务", "Jobs") : t("正在跑", "Running"),
      cell: (r) => {
        const all = r.here ? r.here.in_use.map((u) => u.holder) : [r.ssh.current || !r.ssh.open_jobs ? openWords(t, r.ssh) : t(`上次看到：${openWords(t, r.ssh)}`, `last seen: ${openWords(t, r.ssh)}`)];
        return (
          <span className="block max-w-48 truncate text-muted-foreground" title={all.join("\n")}>
            {all.length > 0 ? all.join(t("、", ", ")) : "—"}
          </span>
        );
      },
    },
  ];
  return (
    <div className="card">
      <DataTable
        label={t("机器", "Machines")}
        rows={rows}
        columns={columns}
        rowKey={(r) => r.key}
        sorted={[{ id: "standing", desc: false }]}
        selected={selected}
        onOpen={(r) => onOpen(r.key)}
        empty={
          <>
            {t("还没有登记机器。在这台机器上运行 ", "No machine is registered. On this machine, run ")}
            <code>popsicle machine register</code>
          </>
        }
      />
    </div>
  );
}
