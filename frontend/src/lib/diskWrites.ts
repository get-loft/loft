import type { DiskWrites } from "./api";
import { fmtBytes } from "./format";
import { fmtClock } from "./time";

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

/** The disk's total, in the This Mac menu and as Settings → Disk's value: "96 GB in 24 h". */
export function dayLine(w: NonNullable<DiskWrites>, now: Date): string {
  const since = daySince(w, now);
  return `${fmtBytes(w.day.total)} ${since ? `since ${fmtClock(since)}` : "in 24 h"}`;
}

/** A day of the history, "2026-12-20", as "Today" or "Sun, Dec 20". */
export function dateLabel(date: string, now: Date, locale?: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const day = new Date(y, m - 1, d);
  return day.toDateString() === now.toDateString() ? "Today" : day.toLocaleDateString(locale, { weekday: "short", month: "short", day: "numeric" });
}

/** Whether a day's total passed the line Needs you warns at. */
export function overLine(w: NonNullable<DiskWrites>, total: number): boolean {
  return w.line_gb > 0 && total > w.line_gb * 1e9;
}
