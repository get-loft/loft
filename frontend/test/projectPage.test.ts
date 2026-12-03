import { test } from "node:test";
import assert from "node:assert/strict";
import { ago, byContributor, initial, monthOnly, projectDeliveries, projectHref, projectSettingsHref, resetDay, codeParts, shortPath } from "../src/lib/projectPage.ts";
import type { DeliverySummary } from "../src/lib/specViews.ts";
import type { Task } from "../src/lib/api.ts";

const delivery = (d: Partial<DeliverySummary>): DeliverySummary =>
  ({ state: "running", started: true, agent_id: null, agent_name: null, pr: null, repo: "octo/harbor", spec: 205, spec_id: "", local: false, tickets: [], ...d }) as DeliverySummary;
const ticket = (number: number, state: string) => ({ number, title: `T${number}`, state, skipped: "" });
const task = (t: Partial<Task>) => ({ id: "t1", title: "Voice notes in chat", github: null, ...t }) as Task;

test("a project's links: Overview and Settings, its name encoded", () => {
  assert.equal(projectHref("harbor"), "/projects/harbor");
  assert.equal(projectSettingsHref("work/isa"), "/projects/work%2Fisa/settings");
});

test("a project's Deliveries are its started ones, by GitHub repo in any case or its plan kept in Loft, titled from their issue", () => {
  const all = [
    delivery({ repo: "Octo/Harbor", tickets: [ticket(1, "closed"), ticket(2, "started"), ticket(3, "ready")] }),
    delivery({ spec: 300, state: "planned", started: false }),
    delivery({ spec: 301, state: "merged" }),
    delivery({ spec: 302, state: "settled" }),
    delivery({ repo: "octo/other", spec: 9 }),
    delivery({ repo: "loft:harbor", spec: 2, local: true, spec_id: "local-spec" }),
    delivery({ spec: 77, standalone: true }),
  ];
  const tasks = [
    task({ id: "spec-205", github: { repo: "octo/harbor", number: 205, url: "", state: "open", updated_at: "" } }),
    task({ id: "local-spec", title: "Offline mode" }),
  ];
  const got = projectDeliveries(all, { name: "harbor", github: "octo/harbor" }, tasks);
  assert.deepEqual(
    got.map((p) => [p.title, p.ref, p.issueId, p.done, p.total]),
    [
      ["Voice notes in chat", "spec #205", "spec-205", 1, 3],
      ["Offline mode", "spec #2", "local-spec", 0, 0],
      ["Ticket #77", "ticket #77", null, 0, 0],
    ],
  );
  assert.deepEqual(projectDeliveries(all, { name: "solo", github: null }, tasks), [], "a project off GitHub matches no GitHub Delivery");
});

test("a contributor's commits match by login when both have one, else by name", () => {
  assert.ok(byContributor({ author: "Rosa", login: "Rosa-Lima" }, { name: "Rosa Lima", login: "rosa-lima" }));
  assert.ok(!byContributor({ author: "Rosa Lima", login: "someone" }, { name: "Rosa Lima", login: "rosa-lima" }));
  assert.ok(byContributor({ author: "Mara" }, { name: "Mara", login: "mara-v" }));
  assert.ok(!byContributor({ author: "Kenji" }, { name: "Mara", login: null }));
});

test("initials, short ages and the month name", () => {
  assert.deepEqual([initial("rosa-lima"), initial("  émile"), initial("_x"), initial("")], ["R", "É", "X", "?"]);
  const now = Date.UTC(2026, 11, 3, 12);
  const s = now / 1000;
  assert.deepEqual([ago(s - 10, now), ago(s - 40 * 60, now), ago(s - 3 * 3600, now), ago(s - 5 * 86400, now), ago(s - 60 * 86400, now)], ["now", "40m", "3h", "5d", "2mo"]);
  assert.equal(monthOnly("2026-12"), "December");
  assert.equal(monthOnly("bad"), "bad");
});

test("a project's folder shows the home folder as ~", () => {
  assert.equal(shortPath("/Users/me/projects/harbor"), "~/projects/harbor");
  assert.equal(shortPath("/home/me/work/isa"), "~/work/isa");
  assert.equal(shortPath("C:/Users/me/projects/x"), "~/projects/x");
  assert.equal(shortPath("/Users/me"), "~");
  assert.equal(shortPath("/srv/projects/x"), "/srv/projects/x");
  assert.equal(shortPath("/Usersmith/x"), "/Usersmith/x");
});

test("the Actions minutes reset by day, and code spans in a why", () => {
  const now = new Date(2026, 11, 3, 13, 0);
  assert.equal(resetDay(new Date(2026, 11, 31, 21, 0).toISOString(), now), "resets Dec 31 (in 28 days)");
  assert.equal(resetDay(new Date(2026, 11, 4, 0, 0).toISOString(), now), "resets Dec 4 (tomorrow)");
  assert.equal(resetDay("nope", now), "");
  assert.deepEqual(codeParts("The project x has no `origin` remote."), ["The project x has no ", "origin", " remote."]);
});
