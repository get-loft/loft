/* A ticket's or a spec's Priority: high, normal (the default) or low, mirrored on GitHub as a `priority:high` or `priority:low` label. */

export type Priority = "low" | "normal" | "high" | "urgent";

/** The control's choices, highest first. */
export const PRIORITIES = [
  ["high", "High"],
  ["normal", "Normal"],
  ["low", "Low"],
] as const;

/** Where a priority sits in the control: an older Loft issue's urgent is High. */
export const priorityChoice = (p: Priority): "high" | "normal" | "low" => (p === "urgent" ? "high" : p);

/** The line under the control: the GitHub label the priority sets. */
export function priorityLabelLine(p: Priority): string {
  const c = priorityChoice(p);
  return c === "normal" ? "No GitHub label" : `GitHub label: priority:${c}`;
}

/** A board card's chip: "↑ High" or "↓ Low", neutral, and nothing for Normal. */
export function priorityChip(p: Priority | undefined): { text: string; className: string } | null {
  const c = p ? priorityChoice(p) : "normal";
  if (c === "high") return { text: "↑ High", className: "text-fg-2" };
  if (c === "low") return { text: "↓ Low", className: "text-fg-3" };
  return null;
}
