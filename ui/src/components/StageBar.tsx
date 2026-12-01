/** One segment per stage: done green, current accent, rest muted. */
export function StageBar({ index, total, className = "" }: { index: number; total: number; className?: string }) {
  return (
    <div className={`flex gap-1 ${className}`} aria-label={`${index + 1}/${total}`}>
      {Array.from({ length: total }, (_, i) => (
        <span
          key={i}
          className="h-1.5 flex-1 rounded-full"
          style={{ background: i < index ? "var(--accent-green)" : i === index ? "var(--accent)" : "var(--border-strong)" }}
        />
      ))}
    </div>
  );
}
