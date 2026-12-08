import type { UpdateStatus } from "./api";

/** What Update from suggests: the default branch and develop. Any other branch of origin can be typed. */
export const UPDATE_BRANCHES = ["main", "develop"];

/** "follows main · runs abc1234": the branch Loft follows and the commit it runs, which is on another branch while a
 * switch waits or after its build failed. Just the commit when it follows none (detached). */
export function runningOn(s: Pick<UpdateStatus, "branch" | "current">): string {
  return [s.branch && `follows ${s.branch}`, `runs ${s.current}`].filter(Boolean).join(" · ");
}

/** The Update status as a dot, a label and the sentence behind it; null when off, or for a phase this app doesn't know. */
export function updateView(s: UpdateStatus): { dot: string; label: string; title: string } | null {
  const agents = `${s.running_agents} agent${s.running_agents === 1 ? "" : "s"}`;
  const from = s.branch ? ` from ${s.branch}` : "";
  const views: Partial<Record<string, [string, string, string]>> = {
    up_to_date: ["bg-good", "up to date", `Running ${s.current}${from}, the latest commit.`],
    waiting: ["bg-warn animate-pulse-soft", "update available, waiting for agents", `${s.latest}${from} is available. Installs once ${agents} finish.`],
    updating: ["bg-warn animate-pulse-soft", "updating…", `Building ${s.latest}${from}; loft restarts when done.`],
    restart: ["bg-warn animate-pulse-soft", "restart to update", s.why ?? "A newer build is on disk than the one running."],
    error: ["bg-bad", "update failed", s.error ?? "Update failed."],
    blocked: ["bg-warn", "can't update", s.why ?? "Loft's checkout can't be updated."],
  };
  const v = views[s.phase];
  return v ? { dot: v[0], label: v[1], title: v[2] } : null;
}

/** The warning before a switch, while the field names a branch other than the one Loft follows (`following`). */
export function switchWarning(typed: string, following: string | null | undefined): string | null {
  const to = typed.trim();
  if (!to || to === following) return null;
  return `Saving switches Loft to ${to}: it rebuilds from it and restarts once no agent runs. Going back to an older branch? Data the newer build wrote may not read on it.`;
}
