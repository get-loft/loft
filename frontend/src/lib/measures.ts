/** A Delivery's measures as its cards and its spec's page word them (#701): the line with its time, Change rounds and
 *  Actions minutes, and on the spec page each ticket's rounds, the rounds by who asked and the flaky CI jobs. Pure. */
import { roleLabel, type ChangeRound, type FlakyJob, type IssueDelivery } from "./api.ts";
import { actionsMinutes } from "./deliveryState.ts";
import { fmtSpan } from "./time.ts";

/** One part of the measures line: `num` in mono, with words around it; `title` explains it on hover. */
export type MeasurePart = { before?: string; num: string; after: string; title?: string };

const plural = (n: number, one: string) => `${one}${n === 1 ? "" : "s"}`;

/** The measures line ("1h 12m so far · 1 Change round · 18 min of Actions" while it runs, "Took 3h 5m · …" once it
 *  ended), as its parts and as plain text; null for a Delivery with no measures or none from its start (one started
 *  before Loft measured them). A plan kept in Loft has no Actions part. While `live`, the time runs to `now`. */
export function measuresLine(
  d: Pick<IssueDelivery, "started" | "measures" | "actions_minutes" | "actions_weighted"> | null | undefined,
  now = Date.now(),
): { parts: MeasurePart[]; text: string } | null {
  const m = d?.measures;
  if (!d?.started || !m?.started_at || typeof m.elapsed_secs !== "number") return null;
  const start = Date.parse(m.started_at);
  const secs = m.live && !Number.isNaN(start) ? Math.max(m.elapsed_secs, (now - start) / 1000) : m.elapsed_secs;
  const time = fmtSpan(secs);
  const parts: MeasurePart[] = [
    m.live ? { num: time, after: " so far" } : { before: "Took ", num: time, after: "" },
    { num: String(m.change_rounds), after: ` ${plural(m.change_rounds, "Change round")}` },
  ];
  const minutes = actionsMinutes(d);
  if (minutes) parts.push({ num: `${d.actions_minutes} min`, after: " of Actions", ...(minutes.title ? { title: minutes.title } : {}) });
  return { parts, text: parts.map((p) => `${p.before ?? ""}${p.num}${p.after}`).join(" · ") };
}

/** Who asked for a Change round, as the spec page names them: a role's label, GitHub's CI or Loft CI (its CI run); an
 *  unknown role as the server sends it. */
export function askerLabel(who: string): string {
  return who === "ci" ? "CI" : who === "loft_ci" ? "Loft CI" : roleLabel(who);
}

/** "QA", "QA and Security", "QA, Security and CI". */
function and(words: string[]): string {
  return words.length < 2 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;
}

/** A ticket's sub-row on the spec page: "1 Change round: QA", "2 Change rounds: CI, then QA and Security", its rounds
 *  in order, each with who asked; empty for a ticket with none. */
export function roundsText(rounds: ChangeRound[] | null | undefined): string {
  if (!rounds?.length) return "";
  return `${rounds.length} ${plural(rounds.length, "Change round")}: ${rounds.map((r) => and(r.by.map(askerLabel))).join(", then ")}`;
}

// The roles in check-step order, then GitHub's CI and Loft CI last, as the Dev's list of a Change round has them.
const ORDER = ["qa", "security", "designer", "code_reviewer"];
const rank = (who: string) => (who === "ci" || who === "loft_ci" ? ORDER.length + 1 : ORDER.includes(who) ? ORDER.indexOf(who) : ORDER.length);

/** The spec page's total: how many Change rounds each role (or a CI) asked for, its tickets' and its final review's
 *  together, only who asked; empty with no round. */
export function roundsByWho(by: Record<string, number> | null | undefined): { who: string; count: number }[] {
  return Object.entries(by ?? {})
    .filter(([, n]) => n > 0)
    .sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
    .map(([who, count]) => ({ who: askerLabel(who), count }));
}

/** A flaky CI job's line on the spec page: the job, its commit shortened, and "for #41" (the tickets that waited on
 *  it) or "of the ready spec PR". */
export function flakyLine(f: FlakyJob): { job: string; head: string; of: string; url: string } {
  const tickets = f.tickets ?? [];
  return { job: f.job, head: f.head.slice(0, 7), of: tickets.length ? `for ${and(tickets.map((n) => `#${n}`))}` : "of the ready spec PR", url: f.url };
}
