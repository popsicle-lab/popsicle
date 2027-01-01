import type { ReactNode } from "react";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

interface Props<T extends string> {
  value: T;
  onChange: (value: T) => void;
  options: { value: T; label: ReactNode; title?: string }[];
  label: string;
}

/** One of a few ways to look at the same thing. */
export function Segmented<T extends string>({ value, onChange, options, label }: Props<T>) {
  return (
    <ToggleGroup value={[value]} onValueChange={(v) => v[0] && onChange(v[0] as T)} spacing={0} size="sm" variant="outline" aria-label={label}>
      {options.map((o) => (
        <ToggleGroupItem key={o.value} value={o.value} title={o.title} aria-label={o.title} className="font-normal text-muted-foreground aria-pressed:font-medium aria-pressed:text-foreground">
          {o.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
