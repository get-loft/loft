import { test } from "node:test";
import assert from "node:assert/strict";
import { APPLIES_NEXT, ciModeChanged, ciModeOptions, costParts, modeLine, PANEL_CHIP, panelOff, panelState, panelWaiting, recipeIgnored, recipeUnknown, saveFailed, waitingBlock, type CiModeView } from "../src/lib/ciMode.ts";

// The server's four modes, in its order (project_settings::CI_MODES).
const MODES = [
  { value: "loft_ci", label: "Loft CI", help: "The CI recipe runs on your machine for each ticket. GitHub runs once, on the ready PR.", cost: "1 run per Delivery" },
  { value: "loft_ci_and_github", label: "Loft CI and GitHub", help: "Each ticket waits for the CI recipe and for GitHub's CI.", cost: "every push" },
  { value: "per_ticket", label: "GitHub per ticket", help: "Each ticket waits for GitHub's CI.", cost: "every push" },
  { value: "at_the_end", label: "At the end", help: "No CI per ticket: tickets close on their reviewers. GitHub runs once, on the ready PR.", cost: "1 run per Delivery" },
];
const view = (o: Partial<CiModeView>): CiModeView => ({ mode: "loft_ci", modes: MODES, loft_ci: true, loft_ci_default: true, has_recipe: true, waiting_for_recipe: false, ask_lead: null, ...o });

test("the CI mode row lists the four modes in order, the project's one chosen, each with what it does and its cost", () => {
  const o = ciModeOptions(view({ mode: "per_ticket", loft_ci: false }));
  assert.deepEqual(o.map((x) => [x.label, x.chosen]), [["Loft CI", false], ["Loft CI and GitHub", false], ["GitHub per ticket", true], ["At the end", false]]);
  assert.deepEqual(o.map((x) => x.cost), [["1 run", " per Delivery"], ["every push", ""], ["every push", ""], ["1 run", " per Delivery"]]);
  assert.equal(o[3].help, "No CI per ticket: tickets close on their reviewers. GitHub runs once, on the ready PR.");
  assert.ok(o.every((x) => !x.needsRecipe && !x.waiting), "with a recipe nothing needs one");
  assert.deepEqual(costParts("every push"), ["every push", ""]);
});

test("without a recipe the Loft CI modes stay choosable and say they need one; chosen, Loft CI waits for it", () => {
  const off = ciModeOptions(view({ mode: "per_ticket", loft_ci: false, has_recipe: false }));
  assert.deepEqual(off.map((x) => x.needsRecipe), [true, true, false, false]);
  assert.ok(off.every((x) => !x.waiting));

  const waiting = ciModeOptions(view({ mode: "loft_ci_and_github", has_recipe: false, waiting_for_recipe: true }));
  assert.deepEqual(waiting.map((x) => x.waiting), [false, true, false, false], "only the chosen one opens the block");
  // Unknown (GitHub couldn't be read): no chip.
  assert.ok(ciModeOptions(view({ has_recipe: null })).every((x) => !x.needsRecipe));
  // While a choice saves, the list still shows the server's mode.
  assert.equal(ciModeOptions(view({ mode: "at_the_end", loft_ci: false })).find((x) => x.chosen)?.value, "at_the_end");
});

test("waiting for the recipe says so, who proposes it, and without a Lead how to add one", () => {
  assert.deepEqual(waitingBlock("Harbor Lead"), {
    title: "On, waiting for the CI recipe.",
    text: "Until it applies, tickets wait for GitHub's CI. If no one asks first, the next Delivery starts with Harbor Lead proposing it.",
    noLead: null,
  });
  const none = waitingBlock(null);
  assert.equal(none.text, "Until it applies, tickets wait for GitHub's CI.");
  assert.equal(none.noLead, "Add loft-ci.toml to the base branch: docs/loft-ci.md has its format.");
});

test("the row says a change applies from the next Delivery, that an ignored recipe stays, when Loft can't tell about the recipe, and why a save failed", () => {
  assert.equal(APPLIES_NEXT, "Applies from the next Delivery. Deliveries under way keep the CI mode they started with.");
  assert.equal(recipeIgnored({ has_recipe: true, loft_ci: false }), "`loft-ci.toml` stays in the repo: Loft ignores it while Loft CI is off.");
  assert.equal(recipeIgnored({ has_recipe: true, loft_ci: true }), null);
  assert.equal(recipeIgnored({ has_recipe: false, loft_ci: false }), null);
  assert.equal(recipeIgnored({ has_recipe: null, loft_ci: false }), null);
  assert.equal(
    recipeUnknown({ has_recipe: null, recipe_error: "GitHub answered 403." }),
    "Loft couldn't tell whether the repo has a CI recipe (GitHub answered 403), so the mode shown may not be the one the next Delivery starts with.",
  );
  assert.equal(recipeUnknown({ has_recipe: null }), "Loft couldn't tell whether the repo has a CI recipe, so the mode shown may not be the one the next Delivery starts with.");
  assert.equal(recipeUnknown({ has_recipe: true, recipe_error: null }), null);
  assert.equal(recipeUnknown({ has_recipe: false }), null);
  assert.equal(saveFailed("CI mode takes `loft_ci`."), "Couldn't save the CI mode: CI mode takes `loft_ci`.");
});

test("the CI mode was set by the last change of the settings it's made of", () => {
  const at = (d: string, agent: { id: string; name: string } | null = null) => ({ at: d, agent });
  const s = (key: string, changed: ReturnType<typeof at> | null) => ({ key, changed });
  assert.equal(ciModeChanged([s("ci_mode", null), s("loft_ci", null), s("max_rounds", at("2026-12-16T10:00:00Z"))]), null);
  assert.deepEqual(
    ciModeChanged([s("ci_mode", at("2026-12-10T10:00:00Z")), s("loft_ci", at("2026-12-16T09:00:00Z")), s("github_ci_with_loft_ci", at("2026-12-12T10:00:00Z")), s("max_rounds", at("2026-12-16T11:00:00Z"))]),
    at("2026-12-16T09:00:00Z"),
  );
});

test("the Loft CI panel is on, waiting for a recipe or off, and ends on the project's real CI mode", () => {
  assert.equal(panelState({ loft_ci: true, has_recipe: true }), "on");
  assert.equal(panelState({ loft_ci: true, has_recipe: false }), "waiting");
  assert.equal(panelState({ loft_ci: false, has_recipe: true }), "off");
  assert.equal(panelState({ loft_ci: false, has_recipe: false }), "off");
  assert.deepEqual(PANEL_CHIP, { on: "on", waiting: "waiting for a recipe", off: "off" });

  assert.deepEqual(modeLine("loft_ci"), { mode: "CI mode: Loft CI.", does: "GitHub runs once, on the ready PR." });
  assert.deepEqual(modeLine("loft_ci_and_github"), { mode: "CI mode: Loft CI and GitHub.", does: "Each ticket also waits for GitHub's CI." });
  assert.deepEqual(modeLine("per_ticket"), { mode: "CI mode: GitHub per ticket.", does: "Each ticket waits for GitHub's CI." });
  // Without a recipe, At the end no longer says every ticket waits for GitHub's CI.
  assert.deepEqual(modeLine("at_the_end"), { mode: "CI mode: At the end.", does: "No CI per ticket; GitHub runs once, on the ready PR." });

  assert.deepEqual(panelWaiting("harbor", "Harbor Lead"), ["harbor has no CI recipe yet. Until it applies, tickets wait for GitHub's CI.", "If no one asks first, the next Delivery starts with Harbor Lead proposing it."]);
  assert.equal(panelWaiting("harbor", null)[1], "Add loft-ci.toml to the base branch: docs/loft-ci.md has its format.");
  assert.deepEqual(panelOff("harbor", false), ["Off: Loft runs no CI recipe for harbor. Turn it on in the CI mode."]);
  assert.deepEqual(panelOff("harbor", true), ["Off: Loft runs no CI recipe for harbor. Turn it on in the CI mode.", "Loft ignores loft-ci.toml while off."]);
  for (const t of [...panelOff("harbor", false), modeLine("at_the_end").does]) assert.doesNotMatch(t, /every ticket/);
});
