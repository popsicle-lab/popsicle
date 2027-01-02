import { useCallback, useEffect, useRef, useState } from "react";
import { quietly } from "../lib/api";

const EVERY = 15_000;

/**
 * Look at the machines over SSH now, and again and again while somebody has
 * the page before them. The lists never wait for it: they show what was seen
 * last, and `done` reads them again.
 */
export function useSshLook(on: boolean, done: () => void) {
  const [looking, setLooking] = useState(false);
  const under = useRef(false);
  const look = useCallback(async () => {
    if (under.current) return;
    under.current = true;
    setLooking(true);
    // Why a machine did not answer is in the lists.
    await quietly("/v1/machines?ssh=look").catch(() => undefined);
    under.current = false;
    setLooking(false);
    done();
  }, [done]);
  useEffect(() => {
    if (!on) return;
    const ifSeen = () => {
      if (!document.hidden) void look();
    };
    ifSeen();
    const timer = window.setInterval(ifSeen, EVERY);
    document.addEventListener("visibilitychange", ifSeen);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", ifSeen);
    };
  }, [on, look]);
  return { looking, look };
}
