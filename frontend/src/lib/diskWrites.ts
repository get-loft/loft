import type { DiskWrites } from "./api";
import { fmtBytes } from "./format";
import { fmtClock } from "./time";

/** Since when "today" counts: midnight, or when Loft started reading after it (the history is in memory only). */
function from(w: NonNullable<DiskWrites>, now: Date): string {
  const since = w.since ? new Date(w.since) : null;
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  return since && since > midnight ? `since ${fmtClock(since)}` : "today";
}

/** The This Mac menu's line: "Loft 2.1 GB today · agents 1.8 GB". */
export function writesLine(w: NonNullable<DiskWrites>, now: Date): string {
  return `Loft ${fmtBytes(w.today.loft)} ${from(w, now)} · agents ${fmtBytes(w.today.agents)}`;
}

/** When Loft started reading, if that's less than 24 h ago: the last 24 h count from then. */
function daySince(w: NonNullable<DiskWrites>, now: Date): Date | null {
  const since = w.since ? new Date(w.since) : null;
  return since && now.getTime() - since.getTime() < 24 * 3600_000 ? since : null;
}

/** The breakdown's heading: the last 24 h, or since Loft started reading when that's later. */
export function dayLabel(w: NonNullable<DiskWrites>, now: Date): string {
  const since = daySince(w, now);
  return since ? `Since ${fmtClock(since)}` : "Last 24 h";
}

/** Settings → Disk's value, the total the warning compares with its line: "24 GB in 24 h". */
export function dayLine(w: NonNullable<DiskWrites>, now: Date): string {
  const since = daySince(w, now);
  return `${fmtBytes(w.day.loft + w.day.agents)} ${since ? `since ${fmtClock(since)}` : "in 24 h"}`;
}
