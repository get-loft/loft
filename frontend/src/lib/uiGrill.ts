/** A spec's UI grill on the end card (`ui_grill`): the team's Designer and the message that starts it; `sent_at` once
 *  it started, from this browser, another one or the phone. */
export type UiGrill = { agent_id: string; agent_name: string; message: string; sent_at?: string };

/** What the card shows for a spec's UI grill: the button, the link to the Designer's chat once it started (here or
 *  elsewhere), or nothing for a spec without one. */
export function uiGrillState(g: UiGrill | null | undefined, startedHere: boolean): "offer" | "started" | null {
  if (!g) return null;
  return startedHere || g.sent_at ? "started" : "offer";
}

/** The link that replaces the button once the UI grill started. */
export const uiGrillStartedLabel = (g: UiGrill) => `UI grill started · open ${g.agent_name}'s chat`;

/** The end card's heading: a UI grill's (`kind: "ui"`) offers its spec's Start delivery; a planning grill's lists
 *  what it published. One spec names its repo, or "kept in Loft". */
export function endCardHeading(card: { kind?: string; repo: string }, specs: number): string {
  const what = card.kind === "ui" ? "UI grill done" : "Planning done";
  return specs === 1 ? `${what} · ${card.repo || "kept in Loft"}` : what;
}
