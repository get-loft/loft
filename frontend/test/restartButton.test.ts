import assert from "node:assert/strict";
import { test } from "node:test";
import { heldRestart, restartDisabled } from "../src/lib/restartButton.ts";

const s = (running_agents: number, why: string | null = null) => ({ running_agents, why });

test("the button is on when idle", () => assert.equal(restartDisabled(s(0), false), false));
test("it is off while agents run", () => assert.equal(restartDisabled(s(2, "2 agents are running; restarts when they finish"), false), true));
test("it is off while a restart is in progress", () => assert.equal(restartDisabled(s(0), true), true));
test("a failed restart frees it", () => assert.equal(restartDisabled(s(0, "restart failed: boom"), true), false));

test("a restart held by a sweep or clean says which and links to that run's log", () => {
  assert.deepEqual(heldRestart("sweeping"), { text: "Sweeping workspaces before the restart", log: "/settings?log=sweep#workspaces" });
  assert.deepEqual(heldRestart("sweep"), { text: "Waiting for a sweep before the restart", log: "/settings?log=sweep#workspaces" });
  assert.deepEqual(heldRestart("clean"), { text: "Waiting for a clean before the restart", log: "/settings?log=clean#workspaces" });
});
