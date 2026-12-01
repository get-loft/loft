// Run with `npm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { endCardHeading, uiGrillHold, uiGrillStartedLabel, uiGrillState } from "../src/lib/uiGrill.ts";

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
