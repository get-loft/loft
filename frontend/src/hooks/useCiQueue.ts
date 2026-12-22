import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useLiveConnection, useServerEvents, type ServerEvent } from "../lib/events";
import type { CiQueueView } from "../lib/loftCi";
import { errorText } from "../lib/useAction";

/** Loft CI's queue, read again as the server says it moved (and as the event stream comes back). Only the latest read
 *  counts. A read that fails keeps the queue shown, if there is one; `retry` starts over. */
export function useCiQueue() {
  const [queue, setQueue] = useState<CiQueueView | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const latest = useRef(0);
  const reload = useCallback(() => {
    const n = ++latest.current;
    api.loftCiQueue().then(
      (q) => n === latest.current && (setQueue(q), setFailed(null)),
      (e) => n === latest.current && setFailed(errorText(e)),
    );
  }, []);
  const live = useLiveConnection();
  useEffect(() => {
    reload();
    return () => void latest.current++;
  }, [reload, live]);
  useServerEvents(useCallback((e: ServerEvent) => (e.type === "loft_ci" || e.type === "resync") && reload(), [reload]));
  const retry = useCallback(() => {
    setFailed(null);
    reload();
  }, [reload]);
  return { queue, failed: queue ? null : failed, reload, retry };
}
