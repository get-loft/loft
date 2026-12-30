import { relTime } from "./time.ts";

/** A heavy job, as `GET /api/heavy-jobs` lists it. */
export type HeavyJob = {
  id: string;
  agent_id: string;
  agent_name: string;
  command: string;
  /** The Mac it runs on, or ran on. */
  mac: string;
  /** The Mac it asked for, if it did. */
  only: string | null;
  /** It may run on any computer, a Linux one too. */
  any?: boolean;
  /** The Helper Mac it runs on, or ran on: null for this Mac. */
  helper: string | null;
  /** `finished`: its command ended, with `exit_code`. */
  state: "waiting" | "running" | "finished" | "cancelled" | "interrupted";
  asked_at: string;
  /** Null for one that never ran. */
  started_at: string | null;
  ended_at: string | null;
  exit_code: number | null;
};

/** Another Mac of the user that runs heavy jobs for this Loft. `updating`: it has another version than this Loft,
 *  and gets this one's by itself; `update_error`: why its last try failed. `paused`: it gets no jobs until resumed, whatever its state. */
export type HelperMac = { id: string; name: string; system?: "mac" | "linux" | "windows"; state: "online" | "offline" | "updating"; paused: boolean; at_once: number; running: number; update_error: string | null; last_seen_at: string };

/** A Mac that asked to be a Helper Mac in the last minutes. While it waits it has its code, and how many seconds that
 *  can still be allowed; `left`: its Terminal stopped waiting. */
export type HelperAsk = { id: string; name: string; state: "waiting" | "allowed" | "denied" | "expired" | "left"; code: string | null; expires_in: number | null };

/** This Mac's name, how many heavy jobs it runs at once, and the jobs: those waiting in the order they start, those that
 *  ended the latest first. Then the Helper Macs, and the Macs that ask to be one, oldest first; and the line that takes Loft's helper off a Mac. */
export type HeavyJobsView = { mac: string; at_once: number; running: HeavyJob[]; waiting: HeavyJob[]; finished: HeavyJob[]; helpers: HelperMac[]; asks: HelperAsk[]; remove_line: string };

/** The line that takes Loft's helper off a Windows PC, in its PowerShell: its Linux, at which the rest goes by itself. */
export const REMOVE_ON_WINDOWS = "wsl --unregister Loft";

/** How long a Helper Mac's code can be allowed (`CODE_LASTS` in helpers.rs). */
export const CODE_SECONDS = 120;

/** A Helper Mac's state in a word, with its colours, and the line under its name. */
export function helperState(m: HelperMac): { word: string; text: string; dot: string; sub: string } {
  if (m.paused)
    return { word: "Paused", text: "text-fg-2", dot: "bg-fg-3", sub: m.running ? `Finishing ${m.running} job${m.running === 1 ? "" : "s"}, then gets no more until you resume it` : "Gets no jobs until you resume it" };
  if (m.state === "offline") return { word: "Offline", text: "text-warn", dot: "bg-warn", sub: `Last seen ${relTime(m.last_seen_at)}` };
  if (m.state === "updating") return { word: "Updating", text: "text-fg-2", dot: "bg-fg-3", sub: m.update_error ? `Couldn't update: ${m.update_error}. Tries again in a few minutes` : "Gets jobs once it has this Loft's version" };
  return { word: "Online", text: "text-good", dot: "bg-good", sub: runningLine(m.running) };
}

/** Whether a job that waits asked for a Mac that is paused. Another Mac of that name may still take it. */
export function waitsForPaused(j: HeavyJob, helpers: HelperMac[]): boolean {
  const asked = helpers.filter((m) => m.name === j.only);
  return j.state === "waiting" && asked.length > 0 && asked.every((m) => m.paused);
}

/** "2 running", or "Nothing running". */
export const runningLine = (n: number) => (n ? `${n} running` : "Nothing running");

/** The most heavy jobs a Mac runs at once. */
export const MAX_AT_ONCE = 16;
export const AT_ONCE_REFUSED = `Jobs at once must be a whole number from 1 to ${MAX_AT_ONCE}`;

/** How many of the jobs that ended the page shows. */
export const FINISHED_SHOWN = 10;

/** How a job that ended did, in a word, with its colours. */
export function jobResult(j: HeavyJob): { word: string; text: string; dot: string } {
  if (j.state === "cancelled") return { word: "Cancelled", text: "text-fg-2", dot: "bg-fg-3" };
  if (j.state === "interrupted") return { word: "Interrupted", text: "text-warn", dot: "bg-warn" };
  return j.exit_code === 0 ? { word: "Done", text: "text-good", dot: "bg-good" } : { word: "Failed", text: "text-bad", dot: "bg-bad" };
}
