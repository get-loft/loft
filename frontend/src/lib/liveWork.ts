/** The Home's Live work, without React: what `GET /api/deliveries/live` sends and how a row reads it. */
import type { IssueDelivery } from "./api";

/** An agent whose run is on a step of the Delivery now: on a ticket, or doing `what` without one (the final review),
 *  since `since` (RFC 3339) when that run started. A Stalled Delivery's names the Dev it stalled on, since it stalled. */
export type LiveStep = { agent_id: string; agent_name: string; ticket: number | null; title: string | null; what: string | null; since: string | null };

/** A Delivery under way: its card's fields, plus its title, its spec's Loft issue (null when Loft has none), its project and its steps. */
export type LiveDelivery = Omit<IssueDelivery, "spec"> & {
  repo: string;
  spec: number;
  standalone: boolean;
  title: string;
  issue_id: string | null;
  project: string;
  created_at: string;
  steps: LiveStep[];
};

/** An agent running with no Delivery step: its status line as `what`. */
export type LiveAgent = { agent_id: string; agent_name: string; what: string; since: string | null };

export type LiveWork = { deliveries: LiveDelivery[]; outside: LiveAgent[]; idle: string[] };

/** Tickets done and in all, for "2/6". */
export function progress(d: Pick<IssueDelivery, "tickets">): { done: number; total: number } {
  const all = d.tickets ?? [];
  return { done: all.filter((t) => t.state === "closed").length, total: all.length };
}

/** What a step's agent is on: "#604 Filter chips", or what it does without a ticket. */
export function stepText(s: Pick<LiveStep, "ticket" | "title" | "what">): string {
  if (s.ticket === null) return s.what ?? "";
  return s.title ? `#${s.ticket} ${s.title}` : `#${s.ticket}`;
}

/** "now", "12m", "3h", "2d": how long since `at` (RFC 3339), short, for dense rows; "" when unknown. */
export function since(at: string | null | undefined, now = Date.now()): string {
  const t = at ? Date.parse(at) : NaN;
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, Math.round((now - t) / 1000));
  if (s < 60) return "now";
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  if (s < 86400) return `${Math.floor(s / 3600)}h`;
  return `${Math.floor(s / 86400)}d`;
}

const PAUSED_LINE = { tone: "paused", text: "Paused: Loft sends no wakes until you resume it." };

/** The row right after Pause or Resume, before the server answers: Paused, with nobody on it, or back to running. */
export function swapped<T extends LiveDelivery>(d: T, action: "pause" | "resume"): T {
  if (action === "pause") return { ...d, state: "paused", state_line: PAUSED_LINE, can_pause: false, can_resume: true, steps: [] };
  return { ...d, state: "running", state_line: { tone: "running", text: "Running." }, stall_reason: null, can_pause: true, can_resume: false };
}
