import type { ReactNode } from "react";

export interface Fact {
  label: string;
  value: ReactNode;
  note?: ReactNode;
  tone?: "warning" | "destructive";
  onOpen?: () => void;
}

/** A few numbers side by side: what one wants to know before reading on. */
export function Facts({ facts }: { facts: Fact[] }) {
  return (
    <dl className="card grid grid-cols-2 gap-px overflow-hidden bg-border lg:grid-cols-4">
      {facts.map((f) => (
        <div key={f.label} className="relative bg-card px-4 py-3">
          <dt className="text-xs text-muted-foreground">
            {f.onOpen ? (
              <button type="button" className="text-left after:absolute after:inset-0 hover:text-foreground" onClick={f.onOpen}>
                {f.label}
              </button>
            ) : (
              f.label
            )}
          </dt>
          <dd className={`text-lg font-semibold tabular-nums ${f.tone === "destructive" ? "text-destructive" : f.tone === "warning" ? "text-warning" : ""}`}>{f.value}</dd>
          {f.note && <dd className="text-xs text-muted-foreground">{f.note}</dd>}
        </div>
      ))}
    </dl>
  );
}
