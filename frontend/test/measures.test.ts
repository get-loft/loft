// A Delivery's measures line on its cards and its spec page's detail (#701).
import { test } from "node:test";
import assert from "node:assert/strict";
import { flakyLine, measuresLine, roundsByWho, roundsText } from "../src/lib/measures.ts";
import { fmtSpan } from "../src/lib/time.ts";
import type { DeliveryMeasures } from "../src/lib/api.ts";

const START = "2026-12-11T10:00:00Z";
const t0 = Date.parse(START);
const measures = (more: Partial<DeliveryMeasures> = {}): DeliveryMeasures => ({ started_at: START, ended_at: null, elapsed_secs: 60, live: true, change_rounds: 0, by: {}, ...more });

test("a span reads in its two largest units, as DESIGN.md writes times", () => {
  assert.equal(fmtSpan(45), "45s");
  assert.equal(fmtSpan(12 * 60 + 30), "12m");
  assert.equal(fmtSpan(3 * 3600 + 5 * 60 + 59), "3h 5m");
  assert.equal(fmtSpan(3 * 3600), "3h");
  assert.equal(fmtSpan(2 * 86400 + 4 * 3600 + 120), "2d 4h");
  assert.equal(fmtSpan(2 * 86400), "2d");
  assert.equal(fmtSpan(-5), "0s");
});

test("while it runs, the line says how long so far, and the time moves with the clock", () => {
  const d = { started: true, actions_minutes: 18, measures: measures({ elapsed_secs: 72 * 60, change_rounds: 1, by: { qa: 1 } }) };
  assert.equal(measuresLine(d, t0 + 72 * 60_000)?.text, "1h 12m so far · 1 Change round · 18 min of Actions");
  assert.equal(measuresLine(d, t0 + 80 * 60_000)?.text, "1h 20m so far · 1 Change round · 18 min of Actions");
  // A clock behind the server's never takes the time back.
  assert.equal(measuresLine(d, t0)?.text, "1h 12m so far · 1 Change round · 18 min of Actions");
});

test("once it ended, the line has the final values, whatever the clock", () => {
  const d = { started: true, actions_minutes: 41, measures: measures({ ended_at: "2026-12-11T13:05:00Z", elapsed_secs: 185 * 60, live: false, change_rounds: 2, by: { qa: 1, ci: 1 } }) };
  const line = measuresLine(d, t0 + 10 * 86_400_000);
  assert.equal(line?.text, "Took 3h 5m · 2 Change rounds · 41 min of Actions");
  // The numbers are the parts' mono slots.
  assert.deepEqual(line?.parts.map((p) => p.num), ["3h 5m", "2", "41 min"]);
});

test("no round reads 0 Change rounds", () => {
  const d = { started: true, actions_minutes: 9, measures: measures({ elapsed_secs: 48 * 60, live: false, ended_at: "2026-12-11T10:48:00Z" }) };
  assert.equal(measuresLine(d)?.text, "Took 48m · 0 Change rounds · 9 min of Actions");
});

test("a plan kept in Loft has no Actions part", () => {
  const d = { started: true, actions_minutes: null, measures: measures({ elapsed_secs: 185 * 60, live: false, ended_at: "2026-12-11T13:05:00Z", change_rounds: 2 }) };
  assert.equal(measuresLine(d)?.text, "Took 3h 5m · 2 Change rounds");
});

test("the Actions part carries the Included usage tooltip when macOS or Windows jobs weigh more", () => {
  const d = { started: true, actions_minutes: 7, actions_weighted: 28, measures: measures({ elapsed_secs: 600, live: false, ended_at: "2026-12-11T10:10:00Z" }) };
  assert.equal(measuresLine(d)?.parts[2].title, "28 of the Included usage (macOS and Windows jobs count by their runner's price)");
});

test("a Delivery with no measures, or none from its start, has no line", () => {
  assert.equal(measuresLine(null), null);
  assert.equal(measuresLine({ started: true, actions_minutes: 3 }), null);
  assert.equal(measuresLine({ started: true, actions_minutes: 3, measures: null }), null);
  assert.equal(measuresLine({ started: true, actions_minutes: 3, measures: measures({ started_at: null, elapsed_secs: null, change_rounds: 2 }) }), null);
  assert.equal(measuresLine({ started: false, measures: measures() }), null);
});

test("a ticket's sub-row lists its rounds in order with who asked", () => {
  assert.equal(roundsText([]), "");
  assert.equal(roundsText(undefined), "");
  assert.equal(roundsText([{ at: START, by: ["qa"] }]), "1 Change round: QA");
  assert.equal(roundsText([{ at: START, by: ["ci"] }, { at: START, by: ["qa", "security"] }]), "2 Change rounds: CI, then QA and Security");
  assert.equal(roundsText([{ at: START, by: ["qa", "security", "ci"] }, { at: START, by: ["designer"] }, { at: START, by: ["code_reviewer"] }]), "3 Change rounds: QA, Security and CI, then Designer, then Code reviewer");
});

test("the total by who asked lists only who asked, roles in step order and the CI last", () => {
  assert.deepEqual(roundsByWho({}), []);
  assert.deepEqual(roundsByWho(undefined), []);
  assert.deepEqual(roundsByWho({ ci: 1, qa: 2, security: 1, designer: 0 }), [{ who: "QA", count: 2 }, { who: "Security", count: 1 }, { who: "CI", count: 1 }]);
  assert.deepEqual(roundsByWho({ code_reviewer: 1, ci: 2 }), [{ who: "Code reviewer", count: 1 }, { who: "CI", count: 2 }]);
  // A role the web app doesn't know reads as the server sends it.
  assert.deepEqual(roundsByWho({ linter: 1 }), [{ who: "linter", count: 1 }]);
});

test("Loft CI asks by its name, never its key, and goes with GitHub's CI after the roles (#779)", () => {
  assert.equal(roundsText([{ at: START, by: ["qa", "loft_ci"] }]), "1 Change round: QA and Loft CI");
  assert.equal(roundsText([{ at: START, by: ["loft_ci"] }, { at: START, by: ["code_reviewer", "ci", "loft_ci"] }]), "2 Change rounds: Loft CI, then Code reviewer, CI and Loft CI");
  assert.deepEqual(roundsByWho({ loft_ci: 2, qa: 2 }), [{ who: "QA", count: 2 }, { who: "Loft CI", count: 2 }]);
  assert.deepEqual(roundsByWho({ loft_ci: 1, ci: 1, linter: 1, security: 3 }), [{ who: "Security", count: 3 }, { who: "linter", count: 1 }, { who: "CI", count: 1 }, { who: "Loft CI", count: 1 }]);
  // GitHub's CI still reads CI.
  assert.equal(roundsText([{ at: START, by: ["ci"] }]), "1 Change round: CI");
  assert.deepEqual(roundsByWho({ ci: 2 }), [{ who: "CI", count: 2 }]);
});

test("a flaky job names its commit and the tickets that waited on it, or the ready spec PR", () => {
  assert.deepEqual(flakyLine({ at: START, head: "c1c1c1c1c1c1c1", job: "e2e / webkit", url: "https://github.com/o/r/actions/runs/1/job/2", tickets: [41] }), { job: "e2e / webkit", head: "c1c1c1c", of: "for #41", url: "https://github.com/o/r/actions/runs/1/job/2" });
  assert.equal(flakyLine({ at: START, head: "9f3e2a1ff", job: "test (windows)", url: "u", tickets: [41, 42] }).of, "for #41 and #42");
  assert.equal(flakyLine({ at: START, head: "9f3e2a1ff", job: "test (windows)", url: "u" }).of, "of the ready spec PR");
});
