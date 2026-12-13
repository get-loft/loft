# Teaching Loft a stack's test and docs files

When a Change round sends a ticket back to its Dev, Loft looks at the files the fix changed before it wakes anyone:

- **Only test or docs files**: only the roles that didn't pass it review it again (those that asked for changes, and
  those whose step it hadn't reached). The others keep their pass.
- **Any other file**: every role that reviews the ticket reviews it again, in the order of the LoftFlow's check steps.
- **Loft can't tell** (GitHub can't give a commit's files, a commit lists 300 files or more, or the Dev hands in the
  same commits again): every role reviews it again.

A check step left with no role to review it again is skipped, and a role with no agent on the team is never woken.
The CI of the new commits is waited for as always. The rule goes by role and changes nothing in the LoftFlow.

The files a fix changed are those of each commit in the new submit that the last submit didn't have, each from its
first parent (a renamed file counts under both names). On GitHub Loft reads them with the commits API; for a plan kept
in Loft, with `git diff` in the project's own repo.

The same table locks what a reviewer commits itself. An agent's "What this reviewer can fix" is nothing, tests and docs
(the default for QA and the Code reviewer), or any file; Security and the Designer default to nothing. A reviewer lists
its own commits with its verdict (`review_ticket`'s `commits`), and Loft refuses the verdict, naming the files, when a
commit isn't on the branch or changes a file the agent can't fix. Nothing is posted then. The option is in the agent's
Config tab, for those four roles only (`PATCH /api/agents/<id>` with `can_fix`: `nothing`, `tests_docs` or
`anything`), and holds from its next verdict and brief.

A reviewer set to any file whose commits change another file than tests and docs fixed the ticket like the Dev would,
so the same rule applies: every other role reviewing the ticket this round, those that passed it and those still
reviewing, reviews it again. With a pass, Loft wakes them at once and the ticket waits for their verdicts; a verdict
from a run woken before the commit is refused. With changes, no verdict of theirs, given before the commit or after,
keeps a pass at the Dev's next submit: they review it again even when the fix changes only tests and docs.

What counts as a test or docs file is one table, `PATTERNS` in `backend/src/test_docs.rs`, and the files that never
do, `NEVER`, and the images, `IMAGES`, the only files a docs folder covers by itself. Nothing else in Loft names a test or docs path.

## A row

```rust
docs("*.md"),        // a file name, in any folder
test("*.test.*"),    // every `*` is any run of characters inside one name
test("/tests/"),     // a folder at the repo root: every file under it
test("src/test/"),   // a run of folders, at any depth
```

- **A name** (no `/` at the end) matches the file's own name, wherever it is: `*_test.go` matches `pkg/store_test.go`.
- **A folder** (ending with `/`) matches every file under a folder of that name at any depth: `__tests__/` matches
  `src/__tests__/card.js`, never a file called `__tests__` or a folder called `__testing__/`. A run of folders
  (`src/test/`) needs them one inside the other. A leading `/` keeps it to the repo root: `/tests/` matches
  `tests/delivery.rs`, not `backend/tests/delivery.rs`.
- `test(…)` and `docs(…)` read the same to the rule; the kind only changes what Loft tells the Dev ("the fix changes
  only tests and docs").

| Stack | Tests | Docs |
| --- | --- | --- |
| Any | `/tests/`, `/test/`, `/e2e/` (repo root only) | `*.md`, `*.markdown`, `*.rst`, `*.adoc`, `docs/`, `doc/` (images only) |
| JavaScript, TypeScript | `*.test.*`, `*.spec.*`, `__tests__/`, `__snapshots__/`, `__mocks__/` | |
| Python | `test_*.py`, `*_test.py`, `conftest.py` | |
| Go | `*_test.go`, `testdata/` | |
| Swift, Xcode, .NET | `*Tests/` (`LoftTests/`, `LoftUITests/`, `Tests/`, `Api.Tests/`), `*Tests.swift`, `*Tests.cs` | |
| Kotlin, Java | `src/test/`, `src/androidTest/` | |
| Ruby | `*_spec.rb`, `*_test.rb`, `spec_helper.rb`, `rails_helper.rb` | |
| Elixir | `*_test.exs` | |
| PHP | `*Test.php` | |
| Dart, Flutter | `*_test.dart`, `integration_test/` | |

A docs folder row (`docs/`, `doc/`) matches only images (`IMAGES`: `.png`, `.jpg`, `.jpeg`, `.gif`, `.svg`, `.webp`):
a docs folder also holds what builds or serves the docs. So `docs/tools/build.py`, Next.js `app/docs/page.tsx`,
`docs/index.html`, `docs/package.json`, `docs/Makefile` and `docs/fixtures/a.json` are product, while `docs/guide.md`
(its name row) and `docs/shots/home.png` are docs, and `docs/api/store.test.ts` is a test (the other rows still apply).
MDX (`*.mdx`) is never docs: it's a page that runs code.

The test folders `tests/`, `test/` and `e2e/` count only at the repo root. Deeper, a folder of those names may be the
app's own (a Next.js route `app/tests/page.tsx`), so a file there is a test only by its name (`*.test.*`, `*.spec.*`,
`test_*.py`, `*_test.go`…). A Rust crate's integration tests in a subfolder (`backend/tests/delivery.rs`) are then
product: one more review, never a product change nobody reviewed.

## Never tests or docs

Some files match a row but change what the product or its agents do: `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`,
`SKILL.md`, `DESIGN.md`, and anything under `.claude/` or `.github/` (workflows, PR templates). `NEVER` is read first,
with the same syntax but ignoring case (`claude.md`, `.Claude/`): a file it matches is product, whatever else matches.

## What the table can't see

Rust's unit tests live in the source file they test (`#[cfg(test)] mod tests`), and so do Swift's `#Preview`s and
Elixir's doctests: a change there is a change to a product file, and every role reviews it again. A generic name is
in the table only when people hardly ever give it to product code: `spec/` isn't (an OpenAPI spec is product), only
RSpec's `*_spec.rb` and its helpers are. When in doubt, leave a path out: the cost of a missing row is one more review,
the cost of a wrong one is a product change nobody reviewed.

## Worked example: adding Scala

sbt keeps tests in `src/test/` (already a row) and names them `*Spec.scala` or `*Test.scala`.

1. Add the rows to `PATTERNS`:

   ```rust
   // Scala (sbt, ScalaTest, MUnit)
   test("*Spec.scala"),
   test("*Test.scala"),
   ```

2. Add a case for each to `CASES` in the tests of `test_docs.rs`:

   ```rust
   ("core/src/main/scala/StoreSpec.scala", Kind::Test),
   ("core/src/main/scala/StoreTest.scala", Kind::Test),
   ```

That is all. `every_pattern_has_a_case_and_each_case_is_what_its_row_says` checks each case is what its row says, and
fails when a row of `PATTERNS` has no case, so a row can't be added without one.
