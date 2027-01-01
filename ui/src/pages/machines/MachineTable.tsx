import { DataTable, type Column } from "../../components/DataTable";
import { Meter } from "../../components/Meter";
import { useT } from "../../i18n/t";
import { disk, gb, isTight, memory, rank, standingWords, type Machine } from "../../lib/machines";
import { reasonText } from "../../lib/reason";
import { Badge } from "@/components/ui/badge";

/** Every machine on a line of its own, so that they can be compared. */
export function MachineTable({ machines, selected, onOpen }: { machines: Machine[]; selected?: string; onOpen: (m: Machine) => void }) {
  const t = useT();
  const resource = (share: number | null, available: number | null, total: number | null, what: string) => (
    <span className="inline-flex items-center gap-2 tabular-nums">
      <Meter share={share} tone={isTight(share) ? "destructive" : "primary"} label={t(`${what}可用 ${gb(available)}，共 ${gb(total)}`, `${what}: ${gb(available)} of ${gb(total)} available`)} />
      <span className={isTight(share) ? "font-medium text-destructive" : "text-muted-foreground"}>{t(`剩 ${gb(available)}`, `${gb(available)} free`)}</span>
    </span>
  );
  const columns: Column<Machine>[] = [
    {
      id: "name",
      header: t("机器", "Machine"),
      sort: (m) => m.name,
      cell: (m) => (
        <span className="flex items-center gap-2 font-medium">
          {m.name}
          {m.local && <Badge variant="outline">{t("本机", "this one")}</Badge>}
        </span>
      ),
    },
    {
      id: "standing",
      header: t("状态", "Status"),
      sort: rank,
      cell: (m) => {
        const [words, tone] = standingWords(t, m);
        const why = m.refusals.map((r) => reasonText(t, { code: r.code, args: {} }, r.message)).join(t("；", "; "));
        return (
          <span className="flex items-center gap-2">
            <Badge variant={tone}>{words}</Badge>
            {why && m.acceptance.state !== "retired" && (
              <span className="max-w-56 truncate text-xs text-muted-foreground" title={why}>
                {m.acceptance.state === "paused" ? (m.acceptance.reason ?? why) : why}
              </span>
            )}
          </span>
        );
      },
    },
    {
      id: "slots",
      header: t("名额", "Slots"),
      sort: (m) => m.capacity.slots_used / m.capacity.slots,
      cell: (m) => (
        <span className="inline-flex items-center gap-2 tabular-nums">
          <Meter share={m.capacity.slots_used / m.capacity.slots} label={t(`用了 ${m.capacity.slots_used} 个，共 ${m.capacity.slots} 个`, `${m.capacity.slots_used} of ${m.capacity.slots} in use`)} />
          {m.capacity.slots_used}/{m.capacity.slots}
        </span>
      ),
    },
    { id: "memory", header: t("内存", "Memory"), sort: (m) => m.observation.memory_available_bytes ?? -1, cell: (m) => resource(memory(m), m.observation.memory_available_bytes, m.system.memory_total_bytes, t("内存", "Memory")) },
    { id: "disk", header: t("磁盘", "Disk"), sort: (m) => m.observation.disk_available_bytes ?? -1, cell: (m) => resource(disk(m), m.observation.disk_available_bytes, m.system.disk_total_bytes, t("磁盘", "Disk")) },
    {
      id: "system",
      header: t("系统", "System"),
      sort: (m) => `${m.system.os} ${m.system.arch}`,
      cell: (m) => (
        <span className="text-muted-foreground">
          {m.system.os} {m.system.arch}
          {m.system.cpus && t(` · ${m.system.cpus} 核`, ` · ${m.system.cpus} CPUs`)}
        </span>
      ),
    },
    {
      id: "work",
      header: t("正在跑", "Running"),
      cell: (m) => (
        <span className="block max-w-48 truncate text-muted-foreground" title={m.in_use.map((r) => r.holder).join("\n")}>
          {m.in_use.length > 0 ? m.in_use.map((r) => r.holder).join(t("、", ", ")) : "—"}
        </span>
      ),
    },
  ];
  return (
    <div className="card">
      <DataTable
        label={t("机器", "Machines")}
        rows={machines}
        columns={columns}
        rowKey={(m) => m.id}
        sorted={[{ id: "standing", desc: false }]}
        selected={selected}
        onOpen={onOpen}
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
