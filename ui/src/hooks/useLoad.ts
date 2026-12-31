import { useCallback, useEffect, useRef, useState } from "react";
import { call, lastAnswer, problem } from "../lib/api";
import { useRefresh } from "./useApi";

/**
 * GET `path`, again whenever the workspace changes and, for what is not in the
 * workspace (machines, the queue), every `everyMs`. While a reload runs, the
 * last answer stays on the page; it is also what a page opened again starts with. `onAsk`: only when `reload` is called, for
 * answers that come from a service outside.
 */
export function useLoad<T>(path: string | null, everyMs?: number, onAsk = false) {
  const [data, setData] = useState<T | null>(() => (onAsk ? null : lastAnswer<T>(path)));
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);
  const reload = useCallback(() => {
    if (!path) return;
    const mine = ++latest.current;
    call<T>("GET", path)
      .then((d) => {
        if (mine !== latest.current) return;
        setData(d);
        setError(null);
      })
      .catch((e) => {
        if (mine === latest.current) setError(problem(e));
      });
  }, [path]);
  useEffect(() => {
    setData(onAsk ? null : lastAnswer<T>(path));
    setError(null);
    reload();
  }, [reload, path, onAsk]);
  const onChange = useCallback(() => {
    if (!onAsk) reload();
  }, [onAsk, reload]);
  useRefresh(onChange);
  useEffect(() => {
    if (!everyMs) return;
    const timer = window.setInterval(reload, everyMs);
    return () => window.clearInterval(timer);
  }, [reload, everyMs]);
  return { data, error, reload };
}

/** Run a command; its refusal is shown, not swallowed. */
export function useAction(done: () => void) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const act = useCallback(
    async (method: string, path: string, body?: unknown) => {
      setBusy(true);
      setFailure(null);
      try {
        await call(method, path, body);
      } catch (e) {
        setFailure(problem(e));
      } finally {
        setBusy(false);
        done();
      }
    },
    [done]
  );
  return { act, busy, failure };
}
