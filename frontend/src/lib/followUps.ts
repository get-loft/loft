// Follow-ups (spec #733): issues an agent hands in about a problem the ticket under work didn't cause. Their mark,
// severity, who found them and on which ticket, how they're ordered on the board, and whether the board shows them.
import { roleLabel, type FollowUp, type LeftFollowUp, type Task } from "./api.ts";

/** The label that marks a Loft issue as a Follow-up. */
export const FOLLOW_UP_LABEL = "follow-up";

export type Severity = "low" | "medium" | "high";

/** The severities, lowest first, with their words: a severity always shows its word, never its colour alone. */
export const SEVERITIES: [Severity, string][] = [["low", "Low"], ["medium", "Medium"], ["high", "High"]];

export const isFollowUp = (t: Task): boolean => t.labels.some((l) => l.toLowerCase() === FOLLOW_UP_LABEL);

/** A Follow-up's severity: low when it has none (one labelled by hand) or an unknown one. */
export function severityOf(t: Task): Severity {
  return asSeverity(t.follow_up?.severity);
}

/** A severity as the server sent it: low when it's none or an unknown one. */
export const asSeverity = (s: string | null | undefined): Severity => (s === "high" || s === "medium" ? s : "low");

export const severityWord = (s: Severity): string => SEVERITIES.find(([k]) => k === s)![1];

/** How many times agents found it, the first included. */
export const timesSeen = (f: FollowUp | undefined): number => Math.max(f?.seen ?? 1, 1);

/** When it was last seen: its last sighting, else when it was handed in. */
export const lastSeen = (t: Task): string => t.follow_up?.seen_again?.at(-1)?.at || t.created_at;

/** The Follow-ups column's order: open first, then high, medium, low, and within each the most recently seen first. */
export function byFollowUpOrder(a: Task, b: Task): number {
  const rank = (t: Task) => SEVERITIES.findIndex(([k]) => k === severityOf(t));
  return Number(a.state === "closed") - Number(b.state === "closed") || rank(b) - rank(a) || lastSeen(b).localeCompare(lastSeen(a));
}

/** " on #416", or nothing when it was found in no numbered ticket (the final review of a spec PR, a plan kept in Loft). */
export const onTicket = (n: number | undefined): string => (n ? ` on #${n}` : "");

/** The right of a Follow-up's card, after the finder's sticker: "Security on #416", then " · seen 4×" from 2 sightings. */
export function foundOn(f: FollowUp | undefined): string {
  if (!f) return "";
  const n = timesSeen(f);
  return `${f.role ? roleLabel(f.role) : "Found"}${onTicket(f.ticket)}${n > 1 ? ` · seen ${n}×` : ""}`;
}

/** "seen 3 times" on a Follow-up's panel (its last sighting is added beside it), or null when it was seen once. */
export function seenTimes(f: FollowUp | undefined): string | null {
  const n = timesSeen(f);
  return n < 2 ? null : `seen ${n} times`;
}

/** How a closed Follow-up reads on its page: dismissed by the user (with their reason), closed by an agent that saw it
 *  no longer happen (at a commit), or closed some other way (marked done, or before Loft kept how). */
export type Closing = { kind: "dismissed"; reason: string; at: string } | { kind: "no_longer"; by: string; name: string; role: string; commit: string } | { kind: "closed" };

export function closingOf(t: Task): Closing {
  const c = t.follow_up?.closed;
  if (c?.by === "user") return { kind: "dismissed", reason: c.reason, at: c.at || t.completed_at || t.updated_at };
  if (c?.commit) return { kind: "no_longer", by: c.by, name: c.by_name, role: c.role, commit: c.commit.slice(0, 7) };
  return t.status === "cancelled" ? { kind: "dismissed", reason: "", at: t.completed_at || t.updated_at } : { kind: "closed" };
}

/** Who found a Follow-up a Delivery left, and where, on its spec page: "QA on #417", "QA on “Store”" (a plan kept in
 *  Loft), or the role alone (the final review). */
export function leftOn(f: Pick<LeftFollowUp, "role" | "ticket" | "ticket_title">): string {
  const who = f.role ? roleLabel(f.role) : "An agent";
  if (f.ticket) return `${who} on #${f.ticket}`;
  return f.ticket_title ? `${who} on “${f.ticket_title}”` : who;
}

const SHOW_KEY = "loft.issues.followUps";

/** Whether the board shows the Follow-ups column: on unless turned off in this browser. Storage that throws reads as on. */
export function showFollowUps(storage?: Storage): boolean {
  try {
    return (storage ?? localStorage).getItem(SHOW_KEY) !== "0";
  } catch {
    return true;
  }
}

/** Remembers in this browser whether the board shows the Follow-ups column; storage that throws keeps it for this visit only. */
export function rememberFollowUps(on: boolean, storage?: Storage): void {
  try {
    const s = storage ?? localStorage;
    if (on) s.removeItem(SHOW_KEY);
    else s.setItem(SHOW_KEY, "0");
  } catch {
    // Site data blocked: the choice lasts until the page closes.
  }
}
