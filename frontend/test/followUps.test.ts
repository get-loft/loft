// Follow-ups on the Issues page (#738): which issues are Follow-ups, their severity and order, what their card says about
// who found them, how a closed one reads, and whether the board shows their column.
import { test } from "node:test";
import assert from "node:assert/strict";
import { byFollowUpOrder, closingOf, foundOn, isFollowUp, rememberFollowUps, seenTimes, severityOf, severityWord, showFollowUps } from "../src/lib/followUps.ts";
import { boardFollowUps, boardIssues, parseBoard } from "../src/lib/specViews.ts";
import type { FollowUp, Task } from "../src/lib/api.ts";

const fu = (o: Partial<FollowUp> = {}): FollowUp => ({ severity: "low", found_by: "qa1", found_by_name: "Kiln QA", role: "qa", ticket: 417, ticket_title: "", spec_id: "", seen: 1, seen_again: [], ...o });
const task = (id: string, o: Partial<Task> = {}): Task =>
  ({ id, title: id, labels: [], state: "open", status: "inbox", created_at: "2026-12-14T10:00:00Z", updated_at: "2026-12-14T10:00:00Z", completed_at: null, github: null, ...o }) as Task;
const followUp = (id: string, f: Partial<FollowUp>, o: Partial<Task> = {}) => task(id, { labels: ["follow-up"], follow_up: fu(f), ...o });
const sighting = (at: string, ticket = 420) => ({ by: "a", by_name: "A", role: "qa", ticket, ticket_title: "", at });

test("a Follow-up is an issue labelled follow-up, in any case; its severity is low unless it says medium or high", () => {
  assert.ok(isFollowUp(task("a", { labels: ["Follow-Up"] })));
  assert.ok(!isFollowUp(task("b", { labels: ["bug"] })));
  assert.equal(severityOf(task("c", { labels: ["follow-up"] })), "low", "labelled by hand, no record");
  assert.equal(severityOf(followUp("d", { severity: "urgent" })), "low");
  assert.deepEqual(["low", "medium", "high"].map((s) => severityWord(severityOf(followUp("x", { severity: s })))), ["Low", "Medium", "High"]);
});

test("the column's order: high, medium, low, and within each the most recently seen first; closed ones last", () => {
  const ts = [
    followUp("low", { severity: "low" }, { created_at: "2026-12-14T12:00:00Z" }),
    followUp("med-old", { severity: "medium" }, { created_at: "2026-12-14T08:00:00Z" }),
    followUp("high", { severity: "high" }),
    followUp("med-seen", { severity: "medium", seen: 2, seen_again: [sighting("2026-12-14T11:00:00Z")] }, { created_at: "2026-12-13T08:00:00Z" }),
    followUp("high-closed", { severity: "high" }, { state: "closed", status: "cancelled" }),
  ];
  assert.deepEqual([...ts].sort(byFollowUpOrder).map((t) => t.id), ["high", "med-seen", "med-old", "low", "high-closed"]);
});

test("the card says who found it and on which ticket, and how many times it was seen from 2", () => {
  assert.equal(foundOn(fu({ role: "security", ticket: 416 })), "Security on #416");
  assert.equal(foundOn(fu({ role: "qa", ticket: 417, seen: 4 })), "QA on #417 · seen 4×");
  assert.equal(foundOn(fu({ role: "code_reviewer", ticket: 0, seen: 2 })), "Code reviewer · seen 2×", "found in the final review: no ticket");
  assert.equal(seenTimes(fu({ seen: 1 })), null);
  assert.equal(seenTimes(fu({ seen: 3 })), "seen 3 times");
});

test("a closed Follow-up reads as dismissed by the user with the reason, or closed by an agent at a commit", () => {
  const at = "2026-12-12T10:00:00Z";
  assert.deepEqual(closingOf(followUp("a", { closed: { by: "user", by_name: "", role: "", commit: "", reason: "Only debug builds.", at } }, { state: "closed", status: "cancelled" })), { kind: "dismissed", reason: "Only debug builds.", at });
  assert.deepEqual(closingOf(followUp("b", { closed: { by: "qa1", by_name: "Kiln QA", role: "qa", commit: "a1b2c3d4e5", reason: "", at } }, { state: "closed", status: "done" })), { kind: "no_longer", by: "qa1", name: "Kiln QA", role: "qa", commit: "a1b2c3d" });
  // Cancelled before Loft kept how: dismissed, without a reason.
  assert.equal(closingOf(followUp("c", {}, { state: "closed", status: "cancelled", completed_at: at })).kind, "dismissed");
  assert.equal(closingOf(followUp("d", {}, { state: "closed", status: "done" })).kind, "closed");
});

test("Follow-ups leave the Issues column for their own, which keeps the shared filters, Show closed and Needs you", () => {
  const plain = task("plain"), open = followUp("fu", { severity: "high" }), closed = followUp("gone", {}, { state: "closed", status: "cancelled" });
  const all = [plain, open, closed], o = parseBoard(new URLSearchParams());
  assert.deepEqual(boardIssues(all, [], true, o, true).map((t) => t.id), ["plain"]);
  assert.deepEqual(boardFollowUps(all, true, o, false).map((t) => t.id), ["fu"]);
  assert.deepEqual(boardFollowUps(all, true, o, true).map((t) => t.id), ["fu", "gone"]);
  assert.deepEqual(boardFollowUps(all, false, o, true), [], "empty until the Deliveries load, like the Issues column");
  assert.deepEqual(boardFollowUps(all, true, parseBoard(new URLSearchParams("needsme=1")), true), []);
});

test("the board shows the Follow-ups column until it's turned off, remembered in the browser; storage that throws reads as on", () => {
  const m = new Map<string, string>();
  const store = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) } as Storage;
  assert.equal(showFollowUps(store), true);
  rememberFollowUps(false, store);
  assert.equal(showFollowUps(store), false);
  rememberFollowUps(true, store);
  assert.equal(showFollowUps(store), true);
  const blocked = { getItem: () => { throw new Error("blocked"); }, setItem: () => { throw new Error("blocked"); }, removeItem: () => { throw new Error("blocked"); } } as unknown as Storage;
  assert.equal(showFollowUps(blocked), true);
  assert.doesNotThrow(() => rememberFollowUps(false, blocked));
});
