// The Projects list and a project's Project page: their links, and what the Overview tab shows from the shared reads.
// No runtime imports of other lib files: `node --test` loads this file on its own.
import type { Commit, Contributor, Task } from "./api";
import type { DeliverySummary } from "./specViews";

/** A Project page's Overview tab. */
export const projectHref = (name: string) => `/projects/${encodeURIComponent(name)}`;

/** A Project page's Settings tab: the project's Project settings. */
export const projectSettingsHref = (name: string) => `${projectHref(name)}/settings`;

/** A Delivery as the Project page lists it: its spec's (or standalone ticket's) title, the Loft issue to open, and its tickets done of all. */
export type ProjectDelivery = { d: DeliverySummary; title: string; ref: string; issueId: string | null; done: number; total: number };

/** The project's Deliveries under way: started and not yet merged or settled, by its GitHub repo (`owner/repo`, any case)
 *  or, for a plan kept in Loft, by project. Titles come from the mirrored issues. */
export function projectDeliveries(all: DeliverySummary[], project: { name: string; github: string | null }, tasks: Task[]): ProjectDelivery[] {
  const slug = project.github?.toLowerCase();
  return all
    .filter((d) => d.started && d.state !== "merged" && d.state !== "settled")
    .filter((d) => (d.local ? d.repo === `loft:${project.name}` : !!slug && d.repo.toLowerCase() === slug))
    .map((d) => {
      const issue = d.local
        ? tasks.find((t) => t.id === d.spec_id)
        : tasks.find((t) => t.github?.repo.toLowerCase() === d.repo.toLowerCase() && t.github.number === d.spec);
      const kind = d.standalone ? "ticket" : "spec";
      const done = d.tickets.filter((t) => t.state === "closed").length;
      return { d, title: issue?.title ?? `${kind === "spec" ? "Spec" : "Ticket"} #${d.spec}`, ref: `${kind} #${d.spec}`, issueId: issue?.id ?? null, done, total: d.tickets.length };
    });
}

/** Whether `c` is one of `who`'s commits: by GitHub login when both have one, else by the author's name. */
export function byContributor(c: Pick<Commit, "author" | "login">, who: Pick<Contributor, "name" | "login">): boolean {
  if (c.login && who.login) return c.login.toLowerCase() === who.login.toLowerCase();
  return c.author === who.name;
}

/** The letter shown for someone without a GitHub picture. */
export function initial(name: string): string {
  return (name.trim().match(/\p{L}|\p{N}/u)?.[0] ?? "?").toUpperCase();
}

/** "12m", "3h", "5d": how long ago, short, for dense rows. Times are epoch seconds. */
export function ago(ts: number, now = Date.now()): string {
  const s = Math.max(0, Math.round(now / 1000 - ts));
  if (s < 60) return "now";
  if (s < 3600) return `${Math.round(s / 60)}m`;
  if (s < 86400) return `${Math.round(s / 3600)}h`;
  if (s < 86400 * 30) return `${Math.round(s / 86400)}d`;
  if (s < 86400 * 365) return `${Math.round(s / (86400 * 30))}mo`;
  return `${Math.round(s / (86400 * 365))}y`;
}

/** "December" for `2026-12`: the month an Actions minutes panel covers. */
export function monthOnly(month: string): string {
  const [y, m] = month.split("-").map(Number);
  if (!y || !m) return month;
  return new Date(Date.UTC(y, m - 1, 1)).toLocaleString("en-US", { month: "long", timeZone: "UTC" });
}

/** A project's folder as its Project page shows it: the home folder as `~` (`/Users/me/projects/x` is `~/projects/x`). */
export function shortPath(path: string): string {
  return path.replace(/^(\/Users\/[^/]+|\/home\/[^/]+|[A-Za-z]:[\\/]Users[\\/][^\\/]+)(?=$|[\\/])/, "~");
}

/** When the Included usage resets, by day only, in the browser's time zone: "resets Dec 31 (in 28 days)". */
export function resetDay(resetsAt: string, now: Date = new Date()): string {
  const at = new Date(resetsAt);
  if (Number.isNaN(at.getTime())) return "";
  const day = (t: Date) => Math.round(Date.UTC(t.getFullYear(), t.getMonth(), t.getDate()) / 86_400_000);
  const days = day(at) - day(now);
  const left = days <= 0 ? "today" : days === 1 ? "tomorrow" : `in ${days} days`;
  return `resets ${at.toLocaleDateString("en-US", { month: "short", day: "numeric" })} (${left})`;
}

/** Text with `code` spans, split so the spans can show in mono: odd parts were inside backticks. */
export function codeParts(text: string): string[] {
  return text.split("`");
}
