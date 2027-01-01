import { useMemo, useState, type ReactNode } from "react";
import { createSortedRowModel, rowSortingFeature, tableFeatures, useTable, type ColumnDef, type SortingState } from "@tanstack/react-table";
import { ArrowDown, ArrowUp, ChevronsUpDown } from "lucide-react";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { cn } from "@/lib/utils";

const features = tableFeatures({ rowSortingFeature, sortedRowModel: createSortedRowModel() });

export interface Column<T> {
  id: string;
  header: string;
  cell: (row: T) => ReactNode;
  /** What to sort by; without it the column cannot be sorted. */
  sort?: (row: T) => string | number;
  className?: string;
}

interface Props<T> {
  rows: T[];
  columns: Column<T>[];
  rowKey: (row: T) => string;
  label: string;
  sorted?: SortingState;
  selected?: string;
  /** The first cell holds a button for it, so the keyboard reaches it as well. */
  onOpen?: (row: T) => void;
  empty?: ReactNode;
}

export function DataTable<T extends object>({ rows, columns, rowKey, label, sorted = [], selected, onOpen, empty }: Props<T>) {
  const [sorting, setSorting] = useState<SortingState>(sorted);
  const defs = useMemo<ColumnDef<typeof features, T>[]>(
    () => columns.map((c) => ({ id: c.id, header: c.header, accessorFn: c.sort ?? (() => null), enableSorting: !!c.sort, sortDescFirst: false })),
    [columns]
  );
  const table = useTable({ features, data: rows, columns: defs, state: { sorting }, onSortingChange: setSorting, getRowId: rowKey });
  const aria = { asc: "ascending", desc: "descending" } as const;
  if (rows.length === 0) return <div className="empty">{empty}</div>;
  return (
    <Table aria-label={label}>
      <TableHeader>
        {table.getHeaderGroups().map((g) => (
          <TableRow key={g.id} className="hover:bg-transparent">
            {g.headers.map((h, i) => {
              const way = h.column.getIsSorted();
              const Icon = way === "asc" ? ArrowUp : way === "desc" ? ArrowDown : ChevronsUpDown;
              return (
                <TableHead key={h.id} className={cn("h-9 px-3 text-xs text-muted-foreground", columns[i].className)} aria-sort={way ? aria[way] : undefined}>
                  {h.column.getCanSort() ? (
                    <button type="button" className="inline-flex items-center gap-1 hover:text-foreground" onClick={h.column.getToggleSortingHandler()}>
                      {columns[i].header}
                      <Icon className={`size-3 ${way ? "text-foreground" : "opacity-50"}`} />
                    </button>
                  ) : (
                    columns[i].header
                  )}
                </TableHead>
              );
            })}
          </TableRow>
        ))}
      </TableHeader>
      <TableBody>
        {table.getRowModel().rows.map((r) => (
          <TableRow
            key={r.id}
            data-row={r.id}
            data-state={r.id === selected ? "selected" : undefined}
            className={onOpen ? "cursor-pointer" : undefined}
            onClick={(e) => {
              // A link or a button in the row does its own thing.
              if (!(e.target as HTMLElement).closest("a, button, input")) onOpen?.(r.original);
            }}
          >
            {columns.map((c, i) => (
              <TableCell key={c.id} className={cn("px-3 py-2", c.className)}>
                {i === 0 && onOpen ? (
                  <button type="button" className="text-left" onClick={() => onOpen(r.original)} aria-expanded={r.id === selected}>
                    {c.cell(r.original)}
                  </button>
                ) : (
                  c.cell(r.original)
                )}
              </TableCell>
            ))}
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
