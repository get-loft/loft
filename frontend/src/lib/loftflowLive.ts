// LoftFlow Live (#1034), without React: the tickets of a project's Deliveries, what each node of the agent graph says
// about them, and a ticket's thread of rounds, all from Live work (`GET /api/deliveries/live`) and each ticket's log.
import type { LiveDelivery, LiveStep } from "./liveWork.ts";

/** A line of a ticket's log: `by` a role ("dev", "qa", …, or "ci") did `what` ("built", "fixed", "pass" or "changes") at `at`. */
export type TicketEvent = { at: string; by: string; what: string; note?: string };

/** A ticket in Delivery, as Live shows it: where it is (`step`, "Build" or "QA + Security"), its log, and the runs on it now. */
export type LiveTicket = {
  number: number;
  title: string;
  state: string;
  step: string | null;
  rounds: number;
  log: TicketEvent[];
  /** The agents whose run is on it now. */
  runs: LiveStep[];
  /** Only its CI is left, since then. */
  ci: string | null;
  done: boolean;
};

const MOVING = ["started", "review", "changes", "closing", "needs_human"];

/** The tickets of `project`'s Deliveries under way: those moving now, in Delivery order, and those finished, last
 *  finished first. Tickets not started yet aren't in either. */
export function liveTickets(deliveries: LiveDelivery[], project: string): { moving: LiveTicket[]; finished: LiveTicket[] } {
  const all = deliveries
    .filter((d) => d.project === project)
    .flatMap((d) =>
      (d.tickets ?? []).map((t): LiveTicket => ({
        number: t.number,
        title: t.title,
        state: t.state,
        step: t.step ?? null,
        rounds: t.rounds ?? 0,
        log: t.log ?? [],
        runs: d.steps.filter((s) => s.ticket === t.number),
        ci: t.waiting_for_ci ? (t.ci_since ?? null) : null,
        done: t.state === "closed",
      })),
    );
  const last = (t: LiveTicket) => t.log[t.log.length - 1]?.at ?? "";
  return {
    moving: all.filter((t) => MOVING.includes(t.state)),
    finished: all.filter((t) => t.done && t.log.length > 0).sort((a, b) => last(b).localeCompare(last(a))),
  };
}

/** A ticket row's state word: its step now, Waiting for CI, Waits for you, or Closed. */
export function ticketWord(t: LiveTicket): string {
  if (t.done) return "Closed";
  if (t.state === "needs_human") return "Waits for you";
  if (t.ci) return "Waiting for CI";
  if (t.state === "changes") return "Back to the Dev";
  return t.step ?? "Build";
}

/** "Round 2", from its changes rounds. */
export const roundOf = (t: Pick<LiveTicket, "rounds">) => `Round ${t.rounds + 1}`;

/** A role an agent has on the team, by its agent's id: the graph's nodes are roles. */
export type RoleOf = (agentId: string) => string | null;

/** A line of a ticket's thread: a log line (`at` its index in the log), the loop back to the Dev after changes, a
 *  round's heading, a run on it now or its CI, or its end. */
export type ThreadLine =
  | { kind: "round"; n: number }
  | { kind: "event"; at: number; by: string; what: string; note?: string; took: number | null }
  | { kind: "loop"; at: number }
  | { kind: "now"; by: string; since: string | null }
  | { kind: "ci"; since: string | null }
  | { kind: "done" };

/** A ticket's thread: its log in rounds, a changes verdict followed by the loop back to the Dev and the next round,
 *  then what runs on it now (or its CI), or its end. `took`: from the line it answers (the submit, or the changes it
 *  fixes) to this one, in ms. */
export function thread(t: LiveTicket, roleOf: RoleOf): ThreadLine[] {
  const out: ThreadLine[] = [{ kind: "round", n: 1 }];
  let round = 1;
  let from: string | null = null;
  t.log.forEach((e, i) => {
    const took = from && e.at ? Math.max(0, Date.parse(e.at) - Date.parse(from)) : null;
    out.push({ kind: "event", at: i, by: e.by, what: e.what, note: e.note, took });
    if (e.by === "dev") from = e.at;
    if (e.what === "changes") {
      // Every reviewer of the round stopped: the Dev's fix answers this.
      from = e.at;
      out.push({ kind: "loop", at: i });
      out.push({ kind: "round", n: ++round });
    }
  });
  if (t.done) out.push({ kind: "done" });
  else if (t.ci) out.push({ kind: "ci", since: t.ci });
  else for (const r of t.runs) out.push({ kind: "now", by: roleOf(r.agent_id) ?? "dev", since: r.since });
  return out;
}

/** A node's live state: `run` (working now), `ok`, `fail` (asked for changes), or none (not reached yet). */
export type Tone = "run" | "ok" | "fail";
export type NodeState = { tone: Tone; what: string; since?: string | null; took?: number | null };

/** What each role's node says about ticket `t` at log line `at` (its whole log and the runs on it now when null): each
 *  role's last line in that round, a changes verdict lit red, and the runs now working. A new round starts with the
 *  Dev's fix, so the checks of the round before clear then. */
export function nodeStates(t: LiveTicket, roleOf: RoleOf, at: number | null = null): Map<string, NodeState> {
  const m = new Map<string, NodeState>();
  const end = at ?? t.log.length - 1;
  let from: string | null = null;
  t.log.slice(0, end + 1).forEach((e) => {
    if (e.what === "fixed") for (const k of [...m.keys()]) if (k !== "dev") m.delete(k);
    const took = from && e.at ? Math.max(0, Date.parse(e.at) - Date.parse(from)) : null;
    m.set(e.by, { tone: e.what === "changes" ? "fail" : "ok", what: e.what, took });
    if (e.by === "dev" || e.what === "changes") from = e.at;
  });
  if (at === null) for (const r of t.runs) {
    const role = roleOf(r.agent_id);
    if (role) m.set(role, { tone: "run", what: "working", since: r.since });
  }
  return m;
}

/** Which tickets each role's agent is on now, across the project's Deliveries: the graph with every ticket. */
export function chipsByRole(tickets: LiveTicket[], roleOf: RoleOf): Map<string, number[]> {
  const m = new Map<string, number[]>();
  for (const t of tickets) for (const r of t.runs) {
    const role = roleOf(r.agent_id);
    if (role && !m.get(role)?.includes(t.number)) m.set(role, [...(m.get(role) ?? []), t.number]);
  }
  return m;
}

/** A log line in words, for the thread and the nodes: "Built it", "Passed", "Asked for changes", "CI failed". */
export function eventWords(by: string, what: string): string {
  if (by === "ci") return what === "pass" ? "CI passed" : "CI failed";
  return { built: "Built it", fixed: "Fixed it", pass: "Passed", changes: "Asked for changes", working: "Working" }[what] ?? what;
}
