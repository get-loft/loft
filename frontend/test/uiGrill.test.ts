// Run with `npm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { endCardHeading, UI_GRILL_HINT, uiGrillCommand, uiGrillHold, uiGrillStartedLabel, uiGrillState } from "../src/lib/uiGrill.ts";
import { splitCommand } from "../src/lib/commandHighlight.ts";

const grill = { agent_id: "d1", agent_name: "Iris", message: "Grill me on the UI of spec #40: Offline mode" };

test("a spec with a UI grill offers the button until it starts", () => {
  assert.equal(uiGrillState(grill, false), "offer");
  assert.equal(uiGrillState(grill, true), "started", "started from this card");
  assert.equal(uiGrillState({ ...grill, sent_at: "2026-12-01T10:00:00Z" }, false), "started", "started elsewhere, or before a reload");
});

test("a spec without UI tickets or without a Designer has no UI grill", () => {
  assert.equal(uiGrillState(undefined, false), null);
  assert.equal(uiGrillState(null, true), null);
});

test("once started, the card links to the Designer's chat", () => {
  assert.equal(uiGrillStartedLabel(grill), "UI grill started · open Iris's chat");
});

test("the card of a UI grill's end says so; a planning grill's stays as it was", () => {
  assert.equal(endCardHeading({ kind: "ui", repo: "octo/app" }, 1), "UI grill done · octo/app");
  assert.equal(endCardHeading({ kind: "ui", repo: "" }, 1), "UI grill done · kept in Loft");
  assert.equal(endCardHeading({ repo: "octo/app" }, 1), "Planning done · octo/app");
  assert.equal(endCardHeading({ repo: "octo/app" }, 2), "Planning done");
});

test("while the spec's UI grill runs, Start delivery waits and says why", () => {
  const hold = uiGrillHold({ started: false, ui_grill: { agent_id: "d1", agent_name: "Iris" } });
  assert.deepEqual(hold, { agent_id: "d1", label: "UI grill in progress · open Iris's chat", title: "Start delivery waits for Iris's UI grill on this spec: it starts once that grill ends or is stopped." });
});

test("with no UI grill running, or once started, nothing holds Start delivery", () => {
  assert.equal(uiGrillHold({ started: false }), null, "no UI grill, or an older server");
  assert.equal(uiGrillHold({ started: false, ui_grill: null }), null, "ended or stopped");
  assert.equal(uiGrillHold({ started: true, ui_grill: { agent_id: "d1", agent_name: "Iris" } }), null);
  assert.equal(uiGrillHold(null), null, "no Delivery");
});

test("/grill-ui takes the text after it as the topic, and waits for one without it", () => {
  const names = ["/grill", "/grill-ui", "/compact"];
  const cmd = splitCommand("/grill-ui o card de PR", names)!;
  assert.deepEqual(cmd, { command: "/grill-ui", rest: "o card de PR" });
  assert.deepEqual(uiGrillCommand(cmd.rest), { topic: "o card de PR" });
  assert.deepEqual(splitCommand("/grill the login flow", names), { command: "/grill", rest: "the login flow" }, "/grill stays a planning grill");
  assert.deepEqual(uiGrillCommand(splitCommand("/GRILL-UI   ", names)!.rest), { hint: UI_GRILL_HINT });
  assert.equal(UI_GRILL_HINT, "Add what to design, like the PR card, then press Enter.");
});

test("the end of a UI grill on a free topic shows its ticket's repo", () => {
  assert.equal(endCardHeading({ kind: "ui", repo: "octo/app" }, 1), "UI grill done · octo/app");
});
