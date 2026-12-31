import { useEffect, useState } from "react";
import { onPending } from "../lib/api";
import { useT } from "../i18n/t";

/** In place of a list that is not here yet, so that it does not look empty. */
export function Loading({ rows = 4 }: { rows?: number }) {
  const t = useT();
  return (
    <div className="loading" role="status" aria-label={t("加载中", "Loading")}>
      {Array.from({ length: rows }, (_, n) => (
        <span key={n} style={{ width: `${88 - ((n * 17) % 40)}%` }} />
      ))}
    </div>
  );
}

/** A line at the top while what is on the page is being updated. */
export function Updating() {
  const [on, setOn] = useState(false);
  useEffect(() => {
    let timer: number | undefined;
    const stop = onPending((pending) => {
      window.clearTimeout(timer);
      // Most answers are here before one could see it.
      if (pending) timer = window.setTimeout(() => setOn(true), 250);
      else setOn(false);
    });
    return () => {
      stop();
      window.clearTimeout(timer);
    };
  }, []);
  return on ? <div className="updating" aria-hidden /> : null;
}
