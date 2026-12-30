import { useEffect, useSyncExternalStore } from "react";
import { api } from "../lib/api";
import { onServerEvent } from "../lib/events";
import { createSharedValue } from "../lib/sharedValue";
import type { DeliverySummary } from "../lib/specViews";

// Every Delivery's summary, read once for all the chat's end cards. A Delivery that changes (or a stream that reopens)
// reads it again while a card shows it; with none on screen, the next card to show reads it again first.
const summaries = createSharedValue(() => api.deliverySummaries());
let shown = 0;
let stale = false;
let attached = false;
let reading: Promise<void> | null = null;
let next: Promise<void> | null = null;

/** Reads the summaries again. Asked while a read is in flight, one more read follows it (shared by everyone who asked
 *  meanwhile), so a change made during that read isn't missed, and an action awaiting it sees its own result. */
export function reloadDeliverySummaries(): Promise<void> {
  stale = false;
  if (!reading) {
    reading = summaries.reload().finally(() => {
      reading = null;
    });
    return reading;
  }
  next ??= reading.then(() => {
    next = null;
    return reloadDeliverySummaries();
  });
  return next;
}

/** Every Delivery's summary, undefined until the first read answers. */
export function useDeliverySummaries(): DeliverySummary[] | undefined {
  useEffect(() => {
    if (!attached) {
      attached = true;
      onServerEvent((e) => {
        if (e.type !== "delivery" && e.type !== "resync") return;
        if (shown > 0) reloadDeliverySummaries();
        else stale = true;
      });
    }
    shown++;
    if ((summaries.get() === null && !reading) || stale) reloadDeliverySummaries();
    return () => {
      shown--;
    };
  }, []);
  return useSyncExternalStore(summaries.subscribe, summaries.get) ?? undefined;
}
