// The CI mode, one choice of four (#798): its row on Project settings › Delivery and its line on the Project page's
// Loft CI panel. Pure, so the words and states the tests check are the ones the pages show.
// No runtime imports of other lib files: `node --test` loads this file on its own.

/** Who to ask for a CI recipe and what to send, as the server words it. */
export type RecipeAsk = { agent_id: string; agent_name: string; message: string };

/** How a project's Deliveries are checked, as Project settings sends it (`ci`). */
export type CiModeView = {
  /** One of `modes`' values. */
  mode: string;
  modes: { value: string; label: string; help: string; cost: string }[];
  /** Whether Loft CI is on: as saved, else on with a recipe. */
  loft_ci: boolean;
  loft_ci_default: boolean;
  /** Whether the base branch has a CI recipe; null when Loft can't tell (`recipe_error` says why). */
  has_recipe: boolean | null;
  recipe_error?: string | null;
  /** Loft CI is on without a recipe. */
  waiting_for_recipe: boolean;
  /** Waiting, the Lead to ask for one now; null without a Lead. */
  ask_lead?: RecipeAsk | null;
  /** What the next Delivery's tickets and ready PR will really wait for, as the server words it, names between
   *  backticks; `warning` when nothing can run. Null for a project with no GitHub repo. */
  will_run?: { warning: string | null; text: string } | null;
};

/** The settings the CI mode is made of: one row on the page. */
export const CI_MODE_KEYS = ["ci_mode", "loft_ci", "github_ci_with_loft_ci"];

/** The CI mode's values that run the CI recipe. */
const LOFT_CI_MODES = ["loft_ci", "loft_ci_and_github"];

/** The recipe's file. */
export const RECIPE_FILE = "loft-ci.toml";

/** The CI mode row's line under its name. */
export const CI_MODE_LINE = "How each ticket of a Delivery is checked, and what it costs in GitHub Actions minutes.";

/** What the CI mode row's (?) explains. */
export const CI_MODE_HELP =
  "Loft CI runs the project's CI recipe (loft-ci.toml) on this machine for each ticket; GitHub's CI is the repo's workflows on GitHub. The CI mode only changes what Loft waits for, never which workflows GitHub runs. Only you turn Loft CI off.";

/** Always under the list. */
export const APPLIES_NEXT = "Applies from the next Delivery. Deliveries under way keep the CI mode they started with.";

/** One option of the CI mode row. */
export type CiModeOption = {
  value: string;
  label: string;
  help: string;
  /** "Actions: " then the value (shown brighter) and the rest: ["1 run", " per Delivery"]. */
  cost: [string, string];
  chosen: boolean;
  /** A Loft CI option while the base branch has no recipe: it stays choosable, with the chip. */
  needsRecipe: boolean;
  /** The chosen Loft CI option while it waits for its recipe: the warn block opens in it. */
  waiting: boolean;
};

/** A mode's cost split so its value shows apart: "1 run per Delivery" is ["1 run", " per Delivery"]. */
export function costParts(cost: string): [string, string] {
  const at = cost.indexOf(" per ");
  return at < 0 ? [cost, ""] : [cost.slice(0, at), cost.slice(at)];
}

/** The CI mode row's options, in the server's order. `mode` is the one to show chosen. */
export function ciModeOptions(ci: CiModeView, mode = ci.mode): CiModeOption[] {
  return ci.modes.map((m) => {
    const loft = LOFT_CI_MODES.includes(m.value);
    return {
      value: m.value,
      label: m.label,
      help: m.help,
      cost: costParts(m.cost),
      chosen: m.value === mode,
      needsRecipe: loft && ci.has_recipe === false,
      waiting: m.value === mode && loft && ci.waiting_for_recipe,
    };
  });
}

/** The line before the CI mode row's notice when the repo has a recipe and Loft CI is off, null otherwise. Its file
 *  name sits between backticks, to show in mono. */
export function recipeIgnored(ci: Pick<CiModeView, "has_recipe" | "loft_ci">): string | null {
  return ci.has_recipe === true && !ci.loft_ci ? `\`${RECIPE_FILE}\` stays in the repo: Loft ignores it while Loft CI is off.` : null;
}

/** The line before the CI mode row's notice when Loft can't tell whether the base branch has a recipe (GitHub failing
 *  and nothing known yet), null otherwise: the mode shown then assumes there's none. */
export function recipeUnknown(ci: Pick<CiModeView, "has_recipe" | "recipe_error">): string | null {
  if (ci.has_recipe !== null) return null;
  const why = ci.recipe_error?.trim().replace(/\.$/, "");
  return `Loft couldn't tell whether the repo has a CI recipe${why ? ` (${why})` : ""}, so the mode shown may not be the one the next Delivery starts with.`;
}

/** The warn block of Loft CI waiting for its recipe: its title, its text, and, without a Lead to ask, what to do
 *  instead of the button. Its text says what the next Delivery will really wait for (`willRun`, the server's) when Loft
 *  can tell. */
export function waitingBlock(lead: string | null | undefined, willRun?: string): { title: string; text: string; noLead: string | null } {
  return {
    title: "On, waiting for the CI recipe.",
    text: `${willRun ?? "Until it applies, tickets wait for GitHub's CI."}${lead ? ` If no one asks first, the next Delivery starts with ${lead} proposing it.` : ""}`,
    noLead: lead ? null : `Add ${RECIPE_FILE} to the base branch: docs/loft-ci.md has its format.`,
  };
}

/** Saving the CI mode failed. */
export const saveFailed = (error: string) => `Couldn't save the CI mode: ${error.replace(/\.$/, "")}.`;

/** Who last changed the CI mode: the latest change of the settings it's made of, null when none was changed. */
export function ciModeChanged<C extends { at: string }>(settings: { key: string; changed: C | null }[]): C | null {
  return settings
    .filter((s) => CI_MODE_KEYS.includes(s.key) && s.changed)
    .map((s) => s.changed!)
    .reduce<C | null>((last, c) => (!last || Date.parse(c.at) > Date.parse(last.at) ? c : last), null);
}

/** Each CI mode as the Loft CI panel's last line names it, and what it does. */
const MODE_LINES: Record<string, [string, string]> = {
  loft_ci: ["Loft CI", "GitHub runs once, on the ready PR."],
  loft_ci_and_github: ["Loft CI and GitHub", "Each ticket also waits for GitHub's CI."],
  per_ticket: ["GitHub per ticket", "Each ticket waits for GitHub's CI."],
  at_the_end: ["At the end", "No CI per ticket; GitHub runs once, on the ready PR."],
};

/** The Loft CI panel's last line, before Change: the project's CI mode, and what it does. */
export function modeLine(mode: string): { mode: string; does: string } {
  const [label, does] = MODE_LINES[mode] ?? [mode, ""];
  return { mode: `CI mode: ${label}.`, does };
}

/** The Loft CI panel's state: on with a recipe, on and waiting for one, or off. */
export type PanelState = "on" | "waiting" | "off";
export const panelState = (c: { loft_ci: boolean; has_recipe: boolean }): PanelState => (!c.loft_ci ? "off" : c.has_recipe ? "on" : "waiting");

/** The panel's chip word in each state. */
export const PANEL_CHIP: Record<PanelState, string> = { on: "on", waiting: "waiting for a recipe", off: "off" };

/** The panel's text waiting for a recipe: what it means, then who proposes it (null without a Lead, whose place takes
 *  how to add one). */
export function panelWaiting(project: string, lead: string | null | undefined): [string, string] {
  return [
    `${project} has no CI recipe yet. Until it applies, tickets wait for GitHub's CI.`,
    lead ? `If no one asks first, the next Delivery starts with ${lead} proposing it.` : `Add ${RECIPE_FILE} to the base branch: docs/loft-ci.md has its format.`,
  ];
}

/** The panel's text with Loft CI off, and with a recipe in the repo, that Loft ignores it. */
export function panelOff(project: string, hasRecipe: boolean): string[] {
  return [`Off: Loft runs no CI recipe for ${project}. Turn it on in the CI mode.`, ...(hasRecipe ? [`Loft ignores ${RECIPE_FILE} while off.`] : [])];
}
