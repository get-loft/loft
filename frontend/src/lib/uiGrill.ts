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

/** What a spec's card shows while its UI grill runs (`ui_grill` on its Delivery): Start delivery disabled, with why and
 *  a link to the Designer's chat. Null when the Delivery can start, or already did. */
export function uiGrillHold(d: { started?: boolean; ui_grill?: { agent_id: string; agent_name: string } | null } | null | undefined): { agent_id: string; label: string; title: string } | null {
  const g = d && !d.started ? d.ui_grill : null;
  if (!g) return null;
  return { agent_id: g.agent_id, label: `UI grill in progress · open ${g.agent_name}'s chat`, title: `Start delivery waits for ${g.agent_name}'s UI grill on this spec: it starts once that grill ends or is stopped.` };
}

/** What the composer shows when `/grill-ui` has no topic yet: picked from the menu, or sent alone. */
export const UI_GRILL_HINT = "Add what to design, like the PR card, then press Enter.";

/** What `/grill-ui` does with the text after it (`rest`): start a UI grill on that free topic, or, with none, wait for
 *  one in the composer. */
export function uiGrillCommand(rest: string): { topic: string } | { hint: string } {
  const topic = rest.trim();
  return topic ? { topic } : { hint: UI_GRILL_HINT };
}
