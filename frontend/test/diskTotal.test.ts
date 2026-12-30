// Settings → Disk's total of what Loft keeps on disk (#726): the legend and bar, Clean filtered by a category, the
// warning's field, and its Needs you item.
import { test } from "node:test";
import assert from "node:assert/strict";
import { LOFT_WARN_GB, fmtBytes, loftWarnGbError } from "../src/lib/format.ts";
import { DISK_CATEGORIES, diskCategories, filterClean, initialFilter } from "../src/lib/clean.ts";
import { kindTag, opensPrimary } from "../src/lib/needsYou.ts";
import type { CleanItem, LoftDisk } from "../src/lib/api.ts";

const GB = 1_000_000_000;
const disk: LoftDisk = {
  total_bytes: 40.2 * GB,
  categories: [
    { key: "devices", bytes: 16.1 * GB },
    { key: "clones", bytes: 7.9 * GB },
    { key: "scratch", bytes: 5.3 * GB },
    { key: "transcripts", bytes: 4.1 * GB },
    { key: "models", bytes: 2.6 * GB },
    { key: "other_lofts", bytes: 1.8 * GB },
    { key: "derived", bytes: 1.2 * GB },
    { key: "build", bytes: 0.9 * GB },
    { key: "notes", bytes: 0.3 * GB },
  ],
};

test("the legend names every category, biggest first, coloured by size: the five biggest chart-1 to chart-5, the others chart-other", () => {
  const c = diskCategories(disk);
  assert.deepEqual(c.map((x) => x.name), ["Simulator devices", "Clones", "scratch/", "Transcripts", "Models", "Other Lofts' data", "DerivedData", "Build output", "notes/ and uploads"]);
  assert.deepEqual(c.map((x) => x.color), ["bg-chart-1", "bg-chart-2", "bg-chart-3", "bg-chart-4", "bg-chart-5", "bg-chart-other", "bg-chart-other", "bg-chart-other", "bg-chart-other"]);
  assert.equal(c.reduce((n, x) => n + x.bytes, 0), disk.total_bytes, "the categories add up to the total");
  assert.equal(fmtBytes(disk.total_bytes), "40 GB");
});

test("each category leads to Clean with only its rows; the models lead nowhere", () => {
  const c = diskCategories(disk);
  for (const x of c.filter((x) => x.key !== "models")) assert.equal(x.to, `/settings/mac/clean?category=${x.key}`, x.key);
  assert.equal(c.find((x) => x.key === "models")!.to, null);
});

test("off the Mac, the server sends no Simulator devices or DerivedData, and the legend shows none", () => {
  const off = { total_bytes: 3, categories: [{ key: "clones" as const, bytes: 2 }, { key: "models" as const, bytes: 1 }] };
  assert.deepEqual(diskCategories(off).map((x) => x.key), ["clones", "models"]);
});

test("Clean opened from a category shows only that category's rows; an unknown key or the models show all", () => {
  const row = (rel: string, category: CleanItem["category"]): CleanItem => ({
    agent: "a", path: `/s/a/${rel}`, rel, name: rel, kind: "folder", bytes: 1, changed: "", command: "", label: "", note: "",
    warning: "", ticked: false, blocked: "", opens: false, doubt: false, category,
  });
  const rows = [row("loft", "clones"), row("wt", "clones"), row("notes", "notes"), row("uploads", "notes"), row("scratch/12", "scratch"), row(".cargo", "")];
  const f = initialFilter("?category=clones");
  assert.deepEqual(f, { agent: "", type: "", category: "clones", deletable: false });
  assert.deepEqual(filterClean(rows, f).map((i) => i.rel), ["loft", "wt"]);
  assert.deepEqual(filterClean(rows, initialFilter("?category=notes")).map((i) => i.rel), ["notes", "uploads"]);
  assert.equal(initialFilter("?category=models").category, "");
  assert.equal(initialFilter("?category=nope").category, "");
  assert.equal(filterClean(rows, initialFilter("")).length, rows.length);
  assert.equal(DISK_CATEGORIES.clones, "Clones");
});

test("the warning defaults to 30 GB and takes only a whole number of GB from 1 to 100000", () => {
  assert.equal(LOFT_WARN_GB.default, 30);
  for (const ok of [1, 30, 100_000]) assert.equal(loftWarnGbError(ok), null, String(ok));
  for (const bad of [0, 2.5, 100_001, NaN]) assert.equal(loftWarnGbError(bad), "Loft's total warning must be a whole number of GB from 1 to 100000", String(bad));
});

test("Needs you tags the total's item Disk (warn), and its Open Clean is the primary action", () => {
  assert.deepEqual(kindTag("loft_big"), { label: "Disk", tone: "warn" });
  assert.equal(opensPrimary("loft_big"), true);
  assert.equal(opensPrimary("notes_big"), false);
});
