// Run with `pnpm test` (Node's own test runner; Node strips the types).
import { test } from "node:test";
import assert from "node:assert/strict";
import { highlight, type Kind } from "../src/lib/syntax.ts";

/** The coloured pieces only, as [text, kind]. */
const coloured = (code: string, lang: string) => highlight(code, lang)!.filter((t) => t.kind).map((t) => [t.text, t.kind] as [string, Kind]);

test("TypeScript: keywords, names, numbers, strings, comments and punctuation", () => {
  const code = `// Retry a request.\nexport async function retry<T>(run: () => Promise<T>, tries = 3) {\n  throw new Error("unreachable");\n}`;
  const t = highlight(code, "TypeScript")!;
  assert.equal(t.map((p) => p.text).join(""), code, "nothing is lost");
  const kinds = new Map(t.map((p) => [p.text.trim(), p.kind]));
  assert.equal(kinds.get("// Retry a request."), "comment");
  assert.equal(kinds.get("export"), "keyword");
  assert.equal(kinds.get("throw"), "keyword");
  assert.equal(kinds.get("Promise"), "name", "a type name");
  assert.equal(kinds.get("Error"), "name");
  assert.equal(kinds.get("3"), "number");
  assert.equal(kinds.get('"unreachable"'), "string");
  assert.equal(kinds.get("retry"), null, "a name not called stays plain");
  assert.equal(kinds.get("=>"), "punctuation");
});

test("a call is a name; true and null are constants", () => {
  assert.deepEqual(coloured("run(x)", "js"), [["run", "name"], ["(", "punctuation"], [")", "punctuation"]]);
  assert.deepEqual(coloured("a = null", "ts").map((p) => p[1]), ["punctuation", "number"]);
});

test("Python, Rust, SQL and the shell", () => {
  assert.deepEqual(coloured("def f():  # done", "python").map((p) => p[1]), ["keyword", "name", "punctuation", "comment"]);
  assert.deepEqual(coloured('x = """a\nb"""', "py"), [["=", "punctuation"], ['"""a\nb"""', "string"]]);
  assert.deepEqual(coloured("fn main() {}", "rust").map((p) => p[1]), ["keyword", "name", "punctuation", "punctuation"]);
  assert.deepEqual(coloured("SELECT count(*) FROM t -- all", "sql").map((p) => p[0]), ["SELECT", "count", "(*)", "FROM", "-- all"]);
  // In the shell a path or `db:migrate` stays plain, and `#` starts a comment only at a word's start.
  assert.deepEqual(coloured(`pnpm db:migrate\npsql -c "select 1" # go\necho $#`, "bash"), [['"select 1"', "string"], ["# go", "comment"]]);
});

test("an unterminated string or comment runs to its end, never past the code", () => {
  assert.deepEqual(coloured('x = "open\ny', "js"), [["=", "punctuation"], ['"open', "string"]]);
  assert.deepEqual(coloured("/* open", "js"), [["/* open", "comment"]]);
});

test("a language it doesn't know, or none, isn't highlighted", () => {
  assert.equal(highlight("x = 1", "brainfuck"), null);
  assert.equal(highlight("x = 1", undefined), null);
  assert.equal(highlight("x = 1", ""), null);
});
