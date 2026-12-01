// Run with `npm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { uiGrillStartedLabel, uiGrillState } from "../src/lib/uiGrill.ts";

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
