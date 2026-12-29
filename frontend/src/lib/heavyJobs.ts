/** A heavy job, as `GET /api/heavy-jobs` lists it. */
export type HeavyJob = {
  id: string;
  agent_id: string;
  agent_name: string;
  command: string;
  /** The Mac it runs on, or ran on. */
  mac: string;
  /** `finished`: its command ended, with `exit_code`. */
  state: "waiting" | "running" | "finished" | "cancelled" | "interrupted";
  asked_at: string;
  /** Null for one that never ran. */
  started_at: string | null;
  ended_at: string | null;
  exit_code: number | null;
};

/** This Mac's name, how many heavy jobs it runs at once, and the jobs: those waiting in the order they start, those that
 *  ended the latest first. */
export type HeavyJobsView = { mac: string; at_once: number; running: HeavyJob[]; waiting: HeavyJob[]; finished: HeavyJob[] };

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
