//! Which changed files are tests or docs, by stack: one table, `PATTERNS`, and the files that never are, `NEVER`.
//! A Delivery reads it when a fix comes back from a Change round: a fix that changes only tests and docs is re-reviewed
//! only by the roles that asked for changes. It also locks what a reviewer that can fix tests and docs commits itself.
//! Nothing else in Loft names a test or docs path. See
//! docs/test-and-docs-files.md to teach it a new stack.

/// What a changed file is to a Change round's re-review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Test,
    Docs,
    /// Anything else: product code, config, build files, CI. Any one of them has every reviewer look again.
    Other,
}

/// A path pattern of [`Kind`] `kind`. A pattern ending with `/` is a folder, or a run of folders (`src/test/`), at any
/// depth: every file under it matches. A leading `/` keeps it to the repo root (`/tests/`). Any other pattern is a file
/// name, in any folder. A `*` matches any run of characters inside one name (`*.test.*`, `test_*.py`, `*Tests/`).
struct Pattern {
    path: &'static str,
    kind: Kind,
}

const fn test(path: &'static str) -> Pattern {
    Pattern { path, kind: Kind::Test }
}

const fn docs(path: &'static str) -> Pattern {
    Pattern { path, kind: Kind::Docs }
}

/// Every test and docs file Loft knows. To teach it a new stack, add its rows here and a case to `CASES` in the tests;
/// see docs/test-and-docs-files.md.
const PATTERNS: &[Pattern] = &[
    // Any stack: docs
    docs("*.md"),
    docs("*.markdown"),
    docs("*.rst"),
    docs("*.adoc"),
    docs("docs/"),
    docs("doc/"),
    // Any stack: test folders at the repo root (Rust's integration tests, Python, Ruby, Elixir, PHP, Dart, Node…). Deeper,
    // a folder of these names may be the app's own (Next.js `app/tests/page.tsx`): a file there is a test by its name.
    test("/tests/"),
    test("/test/"),
    test("/e2e/"),
    // JavaScript, TypeScript (Jest, Vitest, Mocha, Playwright)
    test("*.test.*"),
    test("*.spec.*"),
    test("__tests__/"),
    test("__snapshots__/"),
    test("__mocks__/"),
    // Python (pytest, unittest)
    test("test_*.py"),
    test("*_test.py"),
    test("conftest.py"),
    // Go
    test("*_test.go"),
    test("testdata/"),
    // Swift, Xcode (`LoftTests/`, `LoftUITests/`, SwiftPM's `Tests/`) and .NET (`Api.Tests/`)
    test("*Tests/"),
    test("*Tests.swift"),
    test("*Tests.cs"),
    // Kotlin, Java (Gradle, Maven)
    test("src/test/"),
    test("src/androidTest/"),
    // Ruby (RSpec, Minitest)
    test("*_spec.rb"),
    test("*_test.rb"),
    test("spec_helper.rb"),
    test("rails_helper.rb"),
    // Elixir
    test("*_test.exs"),
    // PHP (PHPUnit)
    test("*Test.php"),
    // Dart, Flutter
    test("*_test.dart"),
    test("integration_test/"),
];

/// Files that steer agents, the look or the CI: they match `PATTERNS` (`*.md`) but change what the product or its
/// agents do, so they are never tests or docs, whatever else matches.
/// Read ignoring case: `claude.md` and `.Claude/` steer agents just the same.
const NEVER: &[&str] = &["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", "SKILL.md", "DESIGN.md", ".claude/", ".github/"];

/// Extensions of images. A docs folder (`docs/`, `doc/`) holds docs, but also what builds or serves them (scripts, a
/// site's pages and its `package.json`, a `Makefile`): only an image is docs because of its folder. Markdown there is
/// docs by its own name row (`*.md`), and the test rows still apply.
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp"];

impl Pattern {
    fn matches(&self, path: &str) -> bool {
        if self.kind == Kind::Docs && self.path.ends_with('/') && !is_image(path) {
            return false;
        }
        matches(self.path, path)
    }
}

/// Whether `path` (a repo path, `/`-separated) matches `pattern`, a [`Pattern`]'s path.
fn matches(pattern: &str, path: &str) -> bool {
    let path = path.trim_start_matches("./");
    let names: Vec<&str> = path.split('/').filter(|n| !n.is_empty()).collect();
    let Some((file, folders)) = names.split_last() else { return false };
    match pattern.strip_suffix('/') {
        Some(run) => {
            let (root, run) = run.strip_prefix('/').map_or((false, run), |r| (true, r));
            let parts: Vec<&str> = run.split('/').collect();
            let same = |w: &[&str]| w.iter().zip(&parts).all(|(n, p)| glob(p, n));
            if root {
                folders.len() >= parts.len() && same(&folders[..parts.len()])
            } else {
                folders.windows(parts.len()).any(same)
            }
        }
        None => glob(pattern, file),
    }
}

/// Whether `path`'s file name ends with one of [`IMAGES`]' extensions.
fn is_image(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(_, ext)| IMAGES.iter().any(|c| ext.eq_ignore_ascii_case(c)))
}

/// Whether `name` matches `pattern`, whose every `*` matches any run of characters.
fn glob(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// What the changed file `path` is: [`NEVER`] first, ignoring case, then the first row of [`PATTERNS`] it matches (a
/// docs folder row matches only images, see [`IMAGES`]).
pub(crate) fn kind(path: &str) -> Kind {
    let path = path.replace('\\', "/");
    let lower = path.to_lowercase();
    if NEVER.iter().any(|p| matches(&p.to_lowercase(), &lower)) {
        return Kind::Other;
    }
    PATTERNS.iter().find(|p| p.matches(&path)).map_or(Kind::Other, |p| p.kind)
}

/// Whether every one of `files` is a test or docs file. Empty `files` aren't: nothing to go by.
pub(crate) fn only_tests_or_docs(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|f| kind(f) != Kind::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One case per row of `PATTERNS` at least: a path and what it is.
    const CASES: &[(&str, Kind)] = &[
        ("README.md", Kind::Docs),
        ("NOTES.markdown", Kind::Docs),
        ("python/docs/index.rst", Kind::Docs),
        ("manual.adoc", Kind::Docs),
        ("docs/shots/home.PNG", Kind::Docs),
        ("doc/diagram.svg", Kind::Docs),
        // Under a docs folder, anything but Markdown and images builds or serves the docs: a script, a site's page, its
        // package, a Makefile, a fixture.
        ("docs/showcase/tools/build.py", Kind::Other),
        ("docs/showcase/tools/shoot_web.js", Kind::Other),
        ("app/docs/page.tsx", Kind::Other),
        ("doc/gen.SH", Kind::Other),
        ("docs/index.html", Kind::Other),
        ("docs/package.json", Kind::Other),
        ("docs/Makefile", Kind::Other),
        ("doc/Dockerfile", Kind::Other),
        ("docs/fixtures/needs-you.json", Kind::Other),
        // MDX is a page that runs code, wherever it is.
        ("frontend/docs/guide.mdx", Kind::Other),
        ("blog/post.mdx", Kind::Other),
        ("docs/api/store.test.ts", Kind::Test),
        ("docs/showcase/notes.md", Kind::Docs),
        ("tests/delivery.rs", Kind::Test),
        ("test/helpers.js", Kind::Test),
        ("e2e/login.ts", Kind::Test),
        // A deeper folder of those names may be the app's own: a file there is a test only by its name.
        ("app/tests/page.tsx", Kind::Other),
        ("backend/tests/delivery.rs", Kind::Other),
        ("web/e2e/login.ts", Kind::Other),
        ("web/e2e/login.spec.ts", Kind::Test),
        ("pkg/tests/test_store.py", Kind::Test),
        ("frontend/src/forYou.test.ts", Kind::Test),
        ("src/app.spec.tsx", Kind::Test),
        ("src/__tests__/card.js", Kind::Test),
        ("src/__snapshots__/card.test.js.snap", Kind::Test),
        ("src/__mocks__/api.js", Kind::Test),
        ("app/test_store.py", Kind::Test),
        ("app/store_test.py", Kind::Test),
        ("conftest.py", Kind::Test),
        ("pkg/store_test.go", Kind::Test),
        ("pkg/testdata/in.json", Kind::Test),
        ("ios/LoftUITests/Shots.swift", Kind::Test),
        ("Sources/LoftKit/StoreTests.swift", Kind::Test),
        ("src/Api/StoreTests.cs", Kind::Test),
        ("app/src/test/kotlin/StoreTest.kt", Kind::Test),
        ("app/src/androidTest/java/Ui.java", Kind::Test),
        ("lib/store_spec.rb", Kind::Test),
        ("lib/store_test.rb", Kind::Test),
        ("spec/spec_helper.rb", Kind::Test),
        ("spec/rails_helper.rb", Kind::Test),
        ("lib/store_test.exs", Kind::Test),
        ("src/StoreTest.php", Kind::Test),
        ("lib/store_test.dart", Kind::Test),
        ("integration_test/app.dart", Kind::Test),
    ];

    #[test]
    fn every_pattern_has_a_case_and_each_case_is_what_its_row_says() {
        for p in PATTERNS {
            assert!(CASES.iter().any(|(path, _)| p.matches(path)), "`{}` has no case in CASES", p.path);
        }
        for (path, want) in CASES {
            assert_eq!(kind(path), *want, "{path}");
        }
    }

    #[test]
    fn product_code_config_ci_and_agent_files_are_other() {
        for path in [
            "backend/src/delivery.rs",
            "frontend/src/forYou.ts",
            "Cargo.toml",
            "package.json",
            "requirements.txt",
            ".github/workflows/ci.yml",
            ".github/PULL_REQUEST_TEMPLATE.md",
            "CLAUDE.md",
            "backend/AGENTS.md",
            ".claude/skills/run/SKILL.md",
            "DESIGN.md",
            // Any case, and the local CLAUDE.md.
            "claude.md",
            "Agents.md",
            ".Claude/notes.md",
            "docs/.GitHub/a.png",
            "CLAUDE.local.md",
            "frontend/claude.LOCAL.md",
            // A file named like a folder pattern is somebody's file, and `testing/` isn't `test/`.
            "src/tests",
            "src/testing/store.rs",
            "src/attest.rs",
            "",
        ] {
            assert_eq!(kind(path), Kind::Other, "{path}");
        }
        // Windows separators and a leading `./` read the same.
        assert_eq!(kind("tests\\a.rs"), Kind::Test);
        assert_eq!(kind("./docs/a.png"), Kind::Docs);
    }

    #[test]
    fn only_tests_or_docs_needs_every_file_and_at_least_one() {
        let files = |fs: &[&str]| fs.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        assert!(only_tests_or_docs(&files(&["src/a.test.ts", "README.md"])));
        assert!(!only_tests_or_docs(&files(&["src/a.test.ts", "src/a.ts"])));
        assert!(!only_tests_or_docs(&[]));
    }

    #[test]
    fn a_star_matches_any_run_inside_one_name() {
        assert!(glob("*.test.*", "a.test.ts") && glob("*.test.*", ".test.") && !glob("*.test.*", "a.test"));
        assert!(glob("test_*.py", "test_.py") && !glob("test_*.py", "test.py"));
        assert!(glob("*Tests", "Tests") && glob("*Tests", "LoftUITests") && !glob("*Tests", "TestsHelp"));
        assert!(glob("a", "a") && !glob("a", "ab"));
    }
}
