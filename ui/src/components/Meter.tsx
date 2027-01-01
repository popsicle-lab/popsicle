interface Props {
  /** 0 to 1; null: not known. */
  share: number | null;
  /** Says the same in words. */
  label: string;
  tone?: "primary" | "warning" | "destructive";
  className?: string;
}

const TONE = { primary: "bg-primary", warning: "bg-warning-fill", destructive: "bg-destructive" };

export function Meter({ share, label, tone = "primary", className = "w-16" }: Props) {
  return (
    <span role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((share ?? 0) * 100)} aria-valuetext={label} className={`inline-block h-1.5 shrink-0 overflow-hidden rounded-full bg-input ${className}`}>
      <span className={`block h-full rounded-full ${TONE[tone]}`} style={{ width: `${Math.min(1, share ?? 0) * 100}%` }} />
    </span>
  );
}
