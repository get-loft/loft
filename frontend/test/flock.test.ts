import { test } from "node:test";
import assert from "node:assert/strict";
import { apart, FLOCK_MAX, flockCast, flockSize, flockSpots, flockTip, onStalled, ticketOf, type Spot } from "../src/lib/flock.ts";

const ticket = (number: number, state: string, agent_id: string | null) => ({ number, title: `T${number}`, state, skipped: "", agent_id });

/** Fliers with the first `working` of `n` working and the Lead at `lead` (-1: none). */
const fliers = (n: number, working: number, lead = -1) => Array.from({ length: n }, (_, i) => ({ working: i < working, lead: i === lead }));
/** The distance between two spots in units of the box's height. */
const dist = (a: Spot, b: Spot, aspect: number) => Math.hypot((a.x - b.x) * aspect, a.y - b.y);
const ASPECTS = { wide: [0.8, 1.2, 1.8, 2.5, 3.2], phone: [0.6, 0.8, 0.95] };

test("stickers are sized like the mockup: working 24% of the box, idle 16.5%, the Lead larger, phones smaller", () => {
  assert.equal(flockSize(true, false, false), 0.24);
  assert.equal(flockSize(false, false, false), 0.165);
  assert.ok(flockSize(true, true, false) > flockSize(true, false, false));
  assert.ok(flockSize(false, true, false) > flockSize(false, false, false));
  assert.ok(flockSize(true, false, true) < flockSize(true, false, false));
  assert.equal(flockSize(false, false, true) / flockSize(true, false, true), flockSize(false, false, false) / flockSize(true, false, false));
  // With room to spare, the spots keep those sizes.
  const spots = flockSpots(fliers(12, 2, 0), false, 2.5);
  assert.equal(spots[0].size, flockSize(true, true, false));
  assert.equal(spots[1].size, 0.24);
  assert.ok(spots.slice(2).every((s) => s.size === 0.165));
});

test("for 1 to 12 agents no two stickers come closer than apart, all inside the box", () => {
  for (const phone of [false, true])
    for (const aspect of ASPECTS[phone ? "phone" : "wide"])
      for (let n = 1; n <= 12; n++)
        for (const working of new Set([0, 1, 2, Math.ceil(n / 2), n]))
          for (const lead of [-1, 0, n - 1]) {
            if (working > n) continue;
            const spots = flockSpots(fliers(n, working, lead), phone, aspect);
            const what = `${phone ? "phone" : "wide"} ${aspect} ${n}/${working} lead ${lead}`;
            assert.equal(spots.length, n);
            for (const [i, s] of spots.entries()) {
              assert.ok(s.x * aspect - s.size / 2 >= 0 && s.x * aspect + s.size / 2 <= aspect, `${what}: ${i} across`);
              assert.ok(s.y - s.size / 2 >= 0 && s.y + s.size / 2 <= 1, `${what}: ${i} down`);
              assert.ok(i < working ? s.depth >= 0.55 : s.depth <= 0.45, `${what}: ${i} depth`);
              for (const t of spots.slice(i + 1)) assert.ok(dist(s, t, aspect) >= apart(s.size, t.size) - 1e-9, `${what}: ${i} overlaps`);
            }
            // Only crowding shrinks them, and all alike.
            assert.ok(spots[0].size <= flockSize(working > 0, lead === 0, phone) + 1e-12);
          }
  assert.deepEqual(flockSpots([], false, 2), []);
});

test("on a wide screen the working stickers leave room for another one between them", () => {
  for (const aspect of [1.5, 1.8, 2.5, 3.2])
    for (let n = 2; n <= 12; n++)
      for (let working = 2; working <= n / 2; working++) {
        const spots = flockSpots(fliers(n, working, 0), false, aspect);
        const idle = spots[n - 1].size;
        for (let i = 0; i < working; i++)
          for (let j = i + 1; j < working; j++)
            assert.ok(dist(spots[i], spots[j], aspect) >= apart(spots[i].size, spots[j].size) + idle, `${aspect} ${n}/${working}: ${i} by ${j}`);
      }
});

test("2 working and 10 idle spread over the whole box, not in a corner", () => {
  const aspect = 2.5;
  const spots = flockSpots(fliers(12, 2, 0), false, aspect);
  const xs = spots.map((s) => s.x);
  const ys = spots.map((s) => s.y);
  assert.ok(Math.max(...xs) - Math.min(...xs) > 0.7, "across");
  assert.ok(Math.max(...ys) - Math.min(...ys) > 0.5, "down");
  // Every quarter of the box holds some.
  for (const [left, top] of [[0, 0], [0.5, 0], [0, 0.5], [0.5, 0.5]])
    assert.ok(spots.some((s) => s.x >= left && s.x < left + 0.5 && s.y >= top && s.y < top + 0.5), `quarter ${left},${top}`);
});

test("on a phone the stickers sit in the bands above and below the title", () => {
  const title: [number, number] = [0.3, 0.72];
  for (let n = 1; n <= 12; n++)
    for (const s of flockSpots(fliers(n, Math.ceil(n / 3), 0), true, 0.8, title))
      assert.ok(s.y + s.size / 2 <= title[0] || s.y - s.size / 2 >= title[1], `${n}: ${s.y}`);
});

test("on a phone the working stickers split between the two bands and aren't side by side", () => {
  const spots = flockSpots(fliers(8, 4), true, 0.8);
  assert.equal(spots.slice(0, 4).filter((s) => s.y < 0.5).length, 2);
  for (let n = 2; n <= 12; n++)
    for (let working = 1; working <= n / 2; working++) {
      const spots = flockSpots(fliers(n, working), true, 0.8);
      for (const top of [true, false]) {
        const band = spots.map((s, i) => ({ s, working: i < working })).filter((b) => b.s.y < 0.5 === top).sort((a, b) => a.s.x - b.s.x);
        for (let k = 1; k < band.length; k++) assert.ok(!(band[k].working && band[k - 1].working), `${n}/${working}`);
      }
    }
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
  assert.deepEqual(flockSpots(fliers(3, 1), false, 2), flockSpots(fliers(3, 1), false, 2));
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
