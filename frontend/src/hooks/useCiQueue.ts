import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useLiveConnection, useServerEvents, type ServerEvent } from "../lib/events";
import { errorText } from "../lib/useAction";

/** What `load` reads, read again as the server says it changed (`event`) and as the event stream comes back.
 *  Only the latest read counts. A read that fails keeps what is shown, if there is any; `retry` starts over. */
export function useLiveRead<T>(event: "loft_ci" | "heavy_jobs", load: () => Promise<T>) {
  const [value, setValue] = useState<T | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const latest = useRef(0);
  const reload = useCallback(() => {
    const n = ++latest.current;
    load().then(
      (v) => n === latest.current && (setValue(v), setFailed(null)),
      (e) => n === latest.current && setFailed(errorText(e)),
    );
  }, [load]);
  const live = useLiveConnection();
  useEffect(() => {
    reload();
    return () => void latest.current++;
  }, [reload, live]);
  useServerEvents(useCallback((e: ServerEvent) => (e.type === event || e.type === "resync") && reload(), [event, reload]));
  const retry = useCallback(() => {
    setFailed(null);
    reload();
  }, [reload]);
  return { value, failed: value ? null : failed, reload, retry };
}

const loadQueue = () => api.loftCiQueue();

/** Loft CI's queue, live. */
export function useCiQueue() {
  const { value: queue, ...read } = useLiveRead("loft_ci", loadQueue);
  return { queue, ...read };
}

/** The last 30 days of `project`'s Loft CI: a CI run that ends moves the queue, so it's read again then. */
export const useCiHistory = (project: string) => useLiveRead("loft_ci", useCallback(() => api.loftCiHistory(project), [project]));
