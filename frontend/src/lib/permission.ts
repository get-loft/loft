import type { PermissionRequest } from "./api.ts";

/** Whether "Always allow" can save something. A Kill's rule is only ever one Loft made for a program it can name
 * (the backend checks it, and the answer can't post another), so an empty rule means none: only Allow once and Deny.
 * A change to the user's checkout (`Checkout`) and a new heartbeat probe or watch command (`Probe`) are only ever
 * allowed once: each new command is shown to the user. */
export function canAlwaysAllow(req: Pick<PermissionRequest, "tool_name" | "rule">): boolean {
  if (req.tool_name === "Checkout" || req.tool_name === "Probe") return false;
  return req.tool_name !== "Kill" || req.rule !== "";
}
