// Run with `pnpm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { startDeliveryLabel, startDeliveryTitle } from "../src/lib/startDelivery.ts";

test("idle, the button offers to start; pending, it says it's starting", () => {
  assert.equal(startDeliveryLabel(false), "Start delivery");
  assert.equal(startDeliveryLabel(true), "Starting delivery…");
});

test("the hover text says what Start delivery starts: a spec, a ticket on GitHub, or a ticket kept in Loft", () => {
  assert.equal(startDeliveryTitle({ spec: 40 }), "Starts spec #40's first ready ticket on the team's Dev.");
  assert.equal(startDeliveryTitle({ spec: 41, standalone: true }), "Opens #41's branch and draft PR and starts it on the team's Dev.");
  assert.equal(startDeliveryTitle({ spec: 1, standalone: true, local: true }, "PR card"), "Starts “PR card” on the team's Dev.", "no spec, and no number on GitHub");
  assert.equal(startDeliveryTitle({ spec: 1, local: true }), "Starts spec #1's first ready ticket on the team's Dev.", "a plan kept in Loft stays a spec");
});
