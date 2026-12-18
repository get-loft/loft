// Run with `pnpm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { attachable, isFile, isVideo, MAX_FILE_BYTES, MAX_VIDEO_BYTES, parseTypes, pickerAccept } from "../src/lib/video.ts";

const f = (type: string, size = 1000) => ({ type, size });

test("the chat takes images and MP4, MOV and WebM videos", () => {
  const all = [f("image/png"), f("video/mp4"), f("video/quicktime"), f("video/webm")];
  assert.deepEqual(attachable(all, true), { ok: all, why: null });
});

test("other videos, and videos over 200 MB, are left out with a reason", () => {
  assert.deepEqual(attachable([f("video/x-matroska"), f("image/png")], true), { ok: [f("image/png")], why: "Only images and MP4, MOV or WebM videos can be attached." });
  assert.deepEqual(attachable([f("video/mp4", MAX_VIDEO_BYTES + 1)], true), { ok: [], why: "Videos can be up to 200 MB." });
  assert.equal(attachable([f("video/mp4", MAX_VIDEO_BYTES)], true).ok.length, 1);
});

test("where videos aren't taken (grill answers), only images are", () => {
  assert.deepEqual(attachable([f("video/mp4"), f("image/jpeg")], false), { ok: [f("image/jpeg")], why: "Only images can be attached." });
});

test("stored uploads are told apart by name", () => {
  assert.equal(isVideo("2f1c4a8e-1d7b-4c43-9a43-0f6f0d7c1a11.mov"), true);
  assert.equal(isVideo("2f1c4a8e-1d7b-4c43-9a43-0f6f0d7c1a11.png"), false);
});

test("the chat's picker takes files of the types Settings allows, up to 10 MB", () => {
  const types = ["log", "txt", "json"];
  const file = (name: string, size = 1000) => ({ type: "", size, name });
  const ok = [file("build.LOG"), file("notes.txt"), { ...file("data.json"), type: "application/json" }, f("image/png")];
  assert.deepEqual(attachable(ok, true, types), { ok, why: null });
  assert.deepEqual(attachable([file("tool.exe"), file("a.log")], true, types), { ok: [file("a.log")], why: "Only images, MP4, MOV or WebM videos and .log, .txt, .json files can be attached. Settings → General → Chat adds file types." });
  assert.deepEqual(attachable([file("big.log", MAX_FILE_BYTES + 1)], true, types), { ok: [], why: "Files can be up to 10 MB." });
  assert.equal(attachable([file("big.log", MAX_FILE_BYTES)], true, types).ok.length, 1);
  // A type Settings no longer allows is refused again; one it added is taken.
  assert.equal(attachable([file("t.csv")], true, types).ok.length, 0);
  assert.equal(attachable([file("t.csv")], true, [...types, "csv"]).ok.length, 1);
  assert.equal(pickerAccept(["log", "csv"]), "image/png,image/jpeg,image/gif,image/webp,video/mp4,video/quicktime,video/webm,.log,.csv");
  assert.equal(isFile(file("x.png"), types), false);
});

test("Settings reads file types as typed: each once, lowercase, without its dot", () => {
  assert.deepEqual(parseTypes(" csv, .MD  yaml,,csv "), ["csv", "md", "yaml"]);
  assert.deepEqual(parseTypes(""), []);
});
