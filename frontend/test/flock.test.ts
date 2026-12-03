import { test } from "node:test";
import assert from "node:assert/strict";
import { FLOCK_MAX, flockCast, flockSpots, flockTip, onStalled, ticketOf } from "../src/lib/flock.ts";

const ticket = (number: number, state: string, agent_id: string | null) => ({ number, title: `T${number}`, state, skipped: "", agent_id });

test("spots stay in the box, working agents larger and nearer", () => {
  for (const phone of [false, true]) {
    const working = [true, true, false, false, false, true, false];
    const spots = flockSpots(working, phone);
    assert.equal(spots.length, working.length);
    for (const [i, s] of spots.entries()) {
      assert.ok(s.x > 0 && s.x < 1 && s.y > 0 && s.y < 1, `${phone} ${i} in the box`);
      assert.ok(working[i] ? s.depth >= 0.55 : s.depth <= 0.45);
    }
    assert.ok(spots[0].size > spots[2].size);
  }
  assert.deepEqual(flockSpots([], false), []);
});

test("on a phone the stickers sit above and below the title", () => {
  for (const s of flockSpots([true, false, true, false, true], true)) assert.ok(s.y < 0.2 || s.y > 0.8);
});

test("on a phone the working stickers split between the two bands", () => {
  const spots = flockSpots([true, true, true, true, false, false, false, false], true);
  assert.equal(spots.slice(0, 4).filter((s) => s.y < 0.5).length, 2);
});

test("the flock keeps every working agent and only as many idle ones as fit", () => {
  const agents = Array.from({ length: 30 }, (_, i) => ({ id: i, working: i < 4 }));
  for (const phone of [true, false]) {
    const cast = flockCast(agents, phone);
    assert.equal(cast.length, phone ? FLOCK_MAX.phone : FLOCK_MAX.wide);
    assert.deepEqual(cast.slice(0, 4).map((a) => a.id), [0, 1, 2, 3]);
    assert.ok(cast.slice(4).every((a) => !a.working));
  }
  const busy = Array.from({ length: 15 }, (_, i) => ({ id: i, working: true }));
  assert.equal(flockCast([...busy, { id: 99, working: false }], true).length, 15);
  assert.equal(flockCast(agents.slice(0, 5), true).length, 5);
});

test("the flock keeps its shape between visits", () => {
  assert.deepEqual(flockSpots([true, false, false], false), flockSpots([true, false, false], false));
});

test("tooltips name the ticket an agent is on in a running Delivery", () => {
  const ds = [
    { state: "merged", agent_id: null, tickets: [ticket(1, "review", "dev")] },
    { state: "running", agent_id: "dev", tickets: [ticket(603, "closed", "dev"), ticket(604, "open", "dev")] },
  ];
  assert.equal(ticketOf("dev", ds), "#604 T604");
  assert.equal(ticketOf("qa", ds), null);
  assert.equal(flockTip("Dev", true, "#604 Filter chips"), "Dev · on #604 Filter chips");
  assert.equal(flockTip("Scout", true, null), "Scout · working");
  assert.equal(flockTip("QA", false, null), "QA · idle");
});

test("an agent on a Stalled Delivery is marked", () => {
  const ds = [{ state: "stalled", agent_id: "lead", tickets: [ticket(9, "open", "dev")] }];
  assert.equal(onStalled("dev", ds), true);
  assert.equal(onStalled("lead", ds), true);
  assert.equal(onStalled("qa", ds), false);
  assert.equal(onStalled("dev", [{ ...ds[0], state: "running" }]), false);
});
