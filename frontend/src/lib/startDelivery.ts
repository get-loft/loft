/** The Start delivery button's label: while the request runs (it can take several GitHub calls) it says so. */
export function startDeliveryLabel(pending: boolean): string {
  return pending ? "Starting delivery…" : "Start delivery";
}

/** The Start delivery button's hover text on an end card: a spec starts its first ready ticket; a standalone ticket on
 *  GitHub gets its branch and draft PR first; one kept in Loft (a Loft issue, no number on GitHub) is named by title. */
export function startDeliveryTitle(d: { spec: number; standalone?: boolean; local?: boolean }, ticketTitle?: string): string {
  if (d.standalone && d.local) return `Starts “${ticketTitle || "the ticket"}” on the team's Dev.`;
  if (d.standalone) return `Opens #${d.spec}'s branch and draft PR and starts it on the team's Dev.`;
  return `Starts spec #${d.spec}'s first ready ticket on the team's Dev.`;
}
