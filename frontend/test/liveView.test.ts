import { test } from "node:test";
import assert from "node:assert/strict";
import { asksSince, cardOf, liveTeam, loadTeam, pickTeam, saveTeam, sinceOf, stateOf, teamsOf, type LiveAgent } from "../src/lib/liveView.ts";

const agent = (id: string, over: Partial<LiveAgent> = {}): LiveAgent => ({
  id, name: id, project: "loft", group: "loft", role: "dev", avatar: { svg: "<svg/>" }, status: "idle", status_text: "", last_run_at: "2026-12-07T10:00:00Z", ...over,
});

test("each state: Needs you, Working, Waiting and Idle", () => {
  assert.equal(stateOf(agent("a", { status: "waiting", running: true })), "needs_you", "a permission or answers it waits for");
  assert.equal(stateOf(agent("a", { status: "running", running: true })), "working");
  assert.equal(stateOf(agent("a", { status: "running", running: true, waiting_on: ["CI"] })), "waiting");
  assert.equal(stateOf(agent("a", { status: "idle" })), "idle");
  assert.equal(stateOf(agent("a", { status: "running", running: false })), "idle", "a saved status alone isn't Working");
});

test("since: the oldest pending ask, the wait, the run's start, and none when Idle", () => {
  const asks = asksSince([
    { agent_id: "a", status: "pending", created_at: "2026-12-07T11:40:00Z" },
    { agent_id: "a", status: "pending", created_at: "2026-12-07T11:20:00Z" },
    { agent_id: "a", status: "denied", created_at: "2026-12-07T09:00:00Z" },
  ]);
  assert.equal(sinceOf(agent("a", { status: "waiting" }), undefined, asks), "2026-12-07T11:20:00Z", "the oldest ask still pending");
  assert.equal(sinceOf(agent("b", { status: "waiting" }), undefined, asks), null, "no pending ask known yet: no since");
  assert.equal(sinceOf(agent("a", { running: true, waiting_on: ["x"], waiting_since: "2026-12-07T11:00:00Z" })), "2026-12-07T11:00:00Z");
  assert.equal(sinceOf(agent("a", { running: true })), "2026-12-07T10:00:00Z");
  assert.equal(sinceOf(agent("a")), null, "Idle: when the last run ended isn't known, so no since");
  assert.equal(cardOf(agent("a", { status: "waiting" }), asks).since, "2026-12-07T11:20:00Z");
});

test("a card: its state's word, its status line, dimmed when Idle, and it opens the chat", () => {
  const c = cardOf(agent("a1", { name: "Moss", running: true, status_text: " Building #982 " }));
  assert.deepEqual([c.label, c.line, c.dim, c.href], ["Working", "Building #982", false, "/agents/a1"]);
  const idle = cardOf(agent("a2"));
  assert.deepEqual([idle.label, idle.dim], ["Idle", true]);
  assert.equal(cardOf(agent("a3", { status: "waiting" })).label, "Needs you");
});

test("cards go Needs you, Working, Waiting, Idle, then by name; the Lead is the hub, not a card", () => {
  const v = liveTeam([
    agent("zed"),
    agent("lead", { role: "lead", running: true }),
    agent("bea", { running: true, waiting_on: ["CI"] }),
    agent("cal", { running: true }),
    agent("amy", { running: true }),
    agent("dot", { status: "waiting" }),
    agent("other", { group: "acme", status: "waiting" }),
  ], "loft");
  assert.deepEqual(v.cards.map((c) => c.agent.id), ["dot", "amy", "cal", "bea", "zed"]);
  assert.ok("lead" in v.hub && v.hub.lead.agent.id === "lead" && v.hub.lead.label === "Working");
});

test("a team with no Lead has its name as the hub", () => {
  const v = liveTeam([agent("a", { group: "acme" })], "acme");
  assert.deepEqual(v.hub, { name: "acme" });
  assert.equal(v.cards.length, 1);
});

test("teams are the named groups A–Z; the pick is the last one, else the first with a Lead, else the first", () => {
  const as = [agent("a", { group: "zeta", role: "lead" }), agent("b", { group: "alpha" }), agent("c", { group: "" }), agent("d", { group: "Beta", role: "lead" })];
  assert.deepEqual(teamsOf(as), ["alpha", "Beta", "zeta"]);
  assert.equal(pickTeam(as, null), "Beta");
  assert.equal(pickTeam(as, "alpha"), "alpha");
  assert.equal(pickTeam(as, "gone"), "Beta", "a team that's gone falls back");
  assert.equal(pickTeam([agent("x", { group: "solo" })], null), "solo");
  assert.equal(pickTeam([agent("x", { group: "" })], null), null);
});

test("the pick is remembered in the browser, and blocked storage is no error", () => {
  const m = new Map<string, string>();
  const store = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
  assert.equal(loadTeam(store), null);
  saveTeam("loft", store);
  assert.equal(loadTeam(store), "loft");
  const blocked = { getItem: () => { throw new Error("blocked"); }, setItem: () => { throw new Error("blocked"); } };
  assert.equal(loadTeam(blocked), null);
  saveTeam("loft", blocked);
});
