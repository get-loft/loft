import type { PermissionRequest } from "./api.ts";

/** Where the user's answer leaves a probe or watch, when it isn't simply on or off: Loft waits for them to allow its
 * command, or turned it off because they denied it or didn't answer (`refused`). */
export function approvalNote(x: { enabled?: boolean; approved?: boolean; refused?: string | null }): string | null {
  if (x.enabled === false) return x.refused ? `not approved (${x.refused})` : null;
  return x.approved === false ? "waiting for you to allow its command" : null;
}

/** A new probe or watch command: allowing it is remembered for the agent (not "once"), but it's no saved rule either. */
export const remembersAllow = (req: Pick<PermissionRequest, "tool_name" | "source">): boolean => req.tool_name === "Probe" && req.source === "prompt";

/** Whether "Always allow" can save something. An empty rule means there is none to save (a Kill with no program Loft can
 * name, a heavy job whose command it can't read), and the backend refuses one: only Allow once and Deny.
 * A change to the user's checkout (`Checkout`), a new heartbeat probe or watch command (`Probe`) and a CI recipe a
 * Lead tries (`LoftCiTry`) are only ever allowed once: each new one is shown to the user. */
export function canAlwaysAllow(req: Pick<PermissionRequest, "tool_name" | "rule">): boolean {
  if (req.tool_name === "Checkout" || req.tool_name === "Probe" || req.tool_name === "LoftCiTry") return false;
  return req.rule.trim() !== "";
}
