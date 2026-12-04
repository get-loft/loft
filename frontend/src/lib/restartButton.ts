import type { UpdateStatus } from "./api";

/** The navbar's Restart button is off while agents run, and while a restart is under way; a failed one frees it. */
export function restartDisabled(s: Pick<UpdateStatus, "running_agents" | "why">, busy: boolean): boolean {
  const failed = s.why?.startsWith("restart failed") ?? false;
  return (busy && !failed) || s.running_agents > 0;
}

/** What a restart held by a sweep or a clean says, and the Settings → Disk link that opens that run's live log. */
export function heldRestart(what: NonNullable<UpdateStatus["before_restart"]>["what"]): { text: string; log: string } {
  const text = { sweeping: "Sweeping workspaces before the restart", sweep: "Waiting for a sweep before the restart", clean: "Waiting for a clean before the restart" }[what];
  return { text, log: `/settings?log=${what === "clean" ? "clean" : "sweep"}#workspaces` };
}

/** The wait to show in the navbar, in any phase: after a normal update it is still `updating` while the restart waits. */
export function restartHeld(s: Pick<UpdateStatus, "before_restart">): { text: string; log: string; since: string } | null {
  return s.before_restart ? { ...heldRestart(s.before_restart.what), since: s.before_restart.since } : null;
}
