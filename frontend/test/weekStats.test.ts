import { test } from "node:test";
import assert from "node:assert/strict";
import { countUpAt } from "../src/hooks/useCountUp.ts";
import { comparedLabel, fmtCost, githubGap, lastWeekSameMoment, sparkIndex, sparkPoints, weekKpis, weekStart, weekStartLabel, weekTip, type WeekStats } from "../src/lib/weekStats.ts";

const local = (y: number, m: number, d: number, h = 0, min = 0) => new Date(y, m - 1, d, h, min);

test("a week starts on Monday at midnight, local time", () => {
  assert.deepEqual(weekStart(local(2026, 12, 3, 15, 40)), local(2026, 11, 30));
  assert.deepEqual(weekStart(local(2026, 11, 30, 0, 0)), local(2026, 11, 30), "Monday 00:00 starts its own week");
  assert.deepEqual(weekStart(local(2026, 11, 29, 23, 59)), local(2026, 11, 23), "Sunday is the week's last day");
  assert.deepEqual(weekStart(local(2027, 1, 1, 10)), local(2026, 12, 28), "across a year");
  assert.deepEqual(weekStart(local(2026, 3, 1, 9)), local(2026, 2, 23), "across a month");
});

test("last week is compared up to the same weekday and time", () => {
  assert.deepEqual(lastWeekSameMoment(local(2026, 12, 3, 15, 40)), local(2026, 11, 26, 15, 40));
  assert.deepEqual(lastWeekSameMoment(local(2026, 12, 1, 0, 5)), local(2026, 11, 24, 0, 5), "into the month before");
  // Whatever DST does in between, the wall clock stays the same.
  const after = lastWeekSameMoment(local(2026, 11, 5, 9, 30));
  assert.equal(after.getHours(), 9);
  assert.equal(after.getMinutes(), 30);
  assert.equal(after.getDay(), local(2026, 11, 5).getDay());
});

test("the strip's labels", () => {
  assert.equal(weekStartLabel(local(2026, 12, 3, 15, 40)), "Mon Nov 30");
  assert.equal(comparedLabel(local(2026, 12, 3, 15, 40)), "Thu 15:40");
  assert.equal(comparedLabel(local(2026, 12, 3, 9, 5)), "Thu 09:05");
  const starts = [local(2026, 11, 23).toISOString(), local(2026, 11, 30).toISOString()];
  assert.equal(weekTip(starts, 0), "week of Nov 23");
  assert.equal(weekTip(starts, 1), "this week so far");
  assert.equal(fmtCost(61.4), "$61");
  assert.equal(fmtCost(1240.2), "$1,240");
  assert.equal(fmtCost(4.3), "$4.30");
  assert.equal(fmtCost(0), "$0.00");
});

test("five KPIs: this week's value, last week up to now, 12 weeks", () => {
  const series = (last: number, previous: number) => ({ weeks: [...Array(11).fill(1), last], previous, by: {} });
  const s: WeekStats = {
    now: "", weeks: [], previous_until: "", agents: [], daily: { days: [], by: {} }, github_repos: 1, github_errors: [],
    commits: series(128, 97), prs_merged: series(14, 11), tickets_closed: series(19, 22), runs: series(342, 288), cost_usd: series(61.2, 48),
  };
  const k = weekKpis(s);
  assert.deepEqual(k.map((t) => t.label), ["Commits", "PRs merged", "Tickets closed", "Agent runs", "Estimated cost"]);
  assert.deepEqual(k.map((t) => [t.value, t.previous]), [[128, 97], [14, 11], [19, 22], [342, 288], [61.2, 48]]);
  assert.ok(k.every((t) => t.weeks.length === 12));
  assert.equal(k[4].fmt(k[4].previous), "$48");
  assert.equal(k[3].fmt(1204), "1,204");
  assert.ok(k.every((t) => t.gap === null));
  const failed = weekKpis({ ...s, github_errors: ["octo/app: GitHub answered 403"] });
  assert.deepEqual(failed.map((t) => t.gap?.kind ?? null), [null, "missing", "missing", null, null], "only PRs and tickets come from GitHub");
});

test("what GitHub left out: everything, part, or nothing", () => {
  assert.equal(githubGap({ github_repos: 2, github_errors: [] }), null);
  assert.equal(githubGap({ github_repos: 0, github_errors: [] }), null, "no repo on GitHub: nothing is missing");
  assert.deepEqual(githubGap({ github_repos: 2, github_errors: ["a/b: 503", "a/c: 503"] }), { kind: "missing", errors: ["a/b: 503", "a/c: 503"] });
  assert.deepEqual(githubGap({ github_repos: 3, github_errors: ["a/b: 403"] }), { kind: "partial", errors: ["a/b: 403"] });
});

test("the count-up never goes below 0 or past its target", () => {
  assert.equal(countUpAt(900, -4), 0, "a first frame stamped before the start");
  assert.equal(countUpAt(0.3, -4, false), 0);
  assert.equal(countUpAt(900, 0), 0);
  assert.equal(countUpAt(900, 350), 788);
  assert.equal(countUpAt(900, 700), 900);
  assert.equal(countUpAt(900, 900), 900);
  assert.equal(countUpAt(61.2, 10_000, false), 61.2);
});

test("sparkline points fill the box; a flat line sits at the bottom", () => {
  assert.deepEqual(sparkPoints([0, 5, 10], 100, 34), [[0, 31], [50, 17], [100, 3]]);
  assert.deepEqual(sparkPoints([0, 0], 10, 34), [[0, 31], [10, 31]]);
  assert.equal(sparkIndex(0, 100, 12), 0);
  assert.equal(sparkIndex(100, 100, 12), 11);
  assert.equal(sparkIndex(52, 100, 12), 6);
  assert.equal(sparkIndex(-20, 100, 12), 0);
});
