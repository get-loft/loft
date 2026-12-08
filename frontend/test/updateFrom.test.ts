import assert from "node:assert/strict";
import { test } from "node:test";
import type { UpdateStatus } from "../src/lib/api.ts";
import { runningOn, switchWarning, updateView } from "../src/lib/updateFrom.ts";

const status = (s: Partial<UpdateStatus>): UpdateStatus => ({ phase: "up_to_date", current: "abc1234", latest: null, running_agents: 0, error: null, why: null, ...s });

test("the status names the branch Loft follows and the commit it runs", () => {
  assert.equal(runningOn(status({ branch: "develop" })), "follows develop · runs abc1234");
  assert.equal(runningOn(status({ branch: null })), "runs abc1234", "detached");
  assert.equal(runningOn(status({})), "runs abc1234", "an older server");
  assert.equal(updateView(status({ branch: "main" }))?.title, "Running abc1234 from main, the latest commit.");
  assert.equal(updateView(status({ phase: "waiting", branch: "develop", latest: "def5678", running_agents: 2 }))?.title, "def5678 from develop is available. Installs once 2 agents finish.");
});

test("a refused switch or a failed build says why", () => {
  assert.equal(updateView(status({ phase: "blocked", why: "There's no branch nope on origin." }))?.title, "There's no branch nope on origin.");
  assert.equal(updateView(status({ phase: "error", error: "`cargo build` failed" }))?.label, "update failed");
  assert.equal(updateView(status({ phase: "disabled" })), null);
});

test("a switch is warned about before it's saved, also going back", () => {
  assert.equal(switchWarning("main", "main"), null, "the branch it follows");
  assert.equal(switchWarning(" ", "main"), null, "empty follows the checkout");
  assert.match(switchWarning("develop", "main") ?? "", /^Saving switches Loft to develop: it rebuilds from it and restarts once no agent runs\./);
  assert.match(switchWarning(" main ", "develop") ?? "", /Data the newer build wrote may not read on it\.$/);
});
