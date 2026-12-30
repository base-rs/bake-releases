// Released under the MIT License.
// Copyright, 2026, by Samuel Williams.

//! Release notes generated from the history of a fixture repository.

use bake::{Registry, Result, Value};
use bake_releases as _;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const REPOSITORY: &str = "https://github.com/base-rs/fixture";

const MANIFEST: &str = r#"[package]
name = "fixture"
version = "0.1.0"
repository = "https://github.com/base-rs/fixture"

[package.metadata.bake.release]
notes-exclude = ["benchmarks"]
"#;

const RELEASES: &str = "# Releases\n\n## v0.1.0\n\n- First.\n";

struct Fixture {
    directory: TempDir,
}

impl Fixture {
    /// An empty repository whose commits have fixed authors and dates, so the
    /// same steps always produce the same SHAs.
    fn empty() -> Self {
        let fixture = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        fixture.git(&["init", "--quiet", "--initial-branch=main"]);
        fixture
    }

    /// A released v0.1.0 followed by squash merges, a CI-only change, a
    /// release commit, an excluded benchmark, a direct push and a change that
    /// also touches the task package.
    fn new(releases: &str) -> Self {
        let fixture = Self::empty();
        fixture.commit(
            &[
                ("Cargo.toml", MANIFEST),
                ("releases.md", releases),
                ("src/lib.rs", "// Library.\n"),
            ],
            "Initial commit.",
        );
        fixture.git(&["tag", "v0.1.0"]);
        fixture.commit(&[("src/parser.rs", "// Parser.\n")], "Add the parser. (#2)");
        fixture.commit(
            &[(".github/workflows/test.yml", "name: Test\n")],
            "Update CI. (#3)",
        );
        fixture.commit(
            &[("src/parser.rs", "// Parser returning a result.\n")],
            "Change the parser's result. (#4)\n\nCallers now see errors.\r\n\r\nBreaking: `parse` returns a\r\n`Result`.\r\n\r\nCo-authored-by: Someone <someone@example.com>",
        );
        fixture.commit(
            &[("src/lib.rs", "// Library, released.\n")],
            "Release version 0.1.1.\n\nRelease: v0.1.1",
        );
        fixture.commit(
            &[("benchmarks/parse.rs", "// Benchmark.\n")],
            "Measure the parser. (#5)",
        );
        fixture.commit(&[("readme.md", "# Fixture\n")], "Fix a typo.");
        fixture.commit(
            &[
                ("bake/src/main.rs", "// Tasks.\n"),
                ("src/lib.rs", "// Library, shared.\n"),
            ],
            "Share the task package. (#6)",
        );
        fixture
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(self.root())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.com")
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.com")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn commit(&self, files: &[(&str, &str)], message: &str) -> String {
        for (path, contents) in files {
            self.write(path, contents);
        }
        self.git(&["add", "--all"]);
        self.git(&[
            "commit",
            "--quiet",
            "--allow-empty",
            "--cleanup=verbatim",
            "--message",
            message,
        ]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn sha(&self, subject: &str) -> String {
        self.git(&["log", "--format=%H", "--fixed-strings", "--grep", subject])
    }

    fn call(&self, task: &str, arguments: &[&str]) -> Result<Value> {
        let registry = Registry::discover().unwrap();
        registry.context(self.root()).call(task, arguments)
    }

    fn releases(&self) -> String {
        fs::read_to_string(self.root().join("releases.md")).unwrap()
    }

    /// Prepare the release as the release task does: generate, then commit,
    /// with no `Release:` trailer.
    fn release(&self, version: &str) -> String {
        self.call("releases:update", &[version]).unwrap();
        self.commit(&[], "Bump minor version.")
    }
}

fn expected_section(fixture: &Fixture, kept: &str) -> String {
    let typo = fixture.sha("Fix a typo.");
    format!(
        "**Breaking changes**\n\n- `parse` returns a `Result`. ([#4]({REPOSITORY}/pull/4))\n\n**Changes**\n\n{kept}- Share the task package. ([#6]({REPOSITORY}/pull/6))\n- Fix a typo. ([{}]({REPOSITORY}/commit/{typo}))\n- Change the parser's result. ([#4]({REPOSITORY}/pull/4))\n- Add the parser. ([#2]({REPOSITORY}/pull/2))\n",
        &typo[..7]
    )
}

#[test]
fn generates_the_section_newest_first_from_commits_in_scope() {
    let fixture = Fixture::new(RELEASES);
    let preview = fixture.call("releases:notes", &["Unreleased"]).unwrap();
    assert_eq!(preview, expected_section(&fixture, ""));

    fixture.call("releases:update", &["v0.2.0"]).unwrap();
    assert_eq!(
        fixture.releases(),
        format!(
            "# Releases\n\n## v0.2.0\n\n{}\n## v0.1.0\n\n- First.\n",
            expected_section(&fixture, "")
        )
    );
    assert_eq!(
        fixture.call("releases:notes", &["v0.2.0"]).unwrap(),
        format!("\n{}\n", expected_section(&fixture, ""))
    );
}

#[test]
fn keeps_an_existing_unreleased_section_at_switch_over() {
    let releases = "# Releases\n\n## Unreleased\n\n- Hand-written.\n\n## v0.1.0\n\n- First.\n";
    let fixture = Fixture::new(releases);
    let kept = "- Hand-written.\n";
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        expected_section(&fixture, kept)
    );

    fixture.release("v0.2.0");
    assert_eq!(
        fixture.releases(),
        format!(
            "# Releases\n\n## v0.2.0\n\n{}\n## v0.1.0\n\n- First.\n",
            expected_section(&fixture, kept)
        )
    );
    assert_eq!(
        fixture.call("releases:verify", &["v0.2.0"]).unwrap()["commits"],
        4
    );
}

#[test]
fn writes_one_breaking_changes_list_with_kept_breaking_changes() {
    let kept_breaking = "- Kept break. (#1)\n  - Detail.\n";
    let generated_breaking = format!("- `parse` returns a `Result`. ([#4]({REPOSITORY}/pull/4))\n");
    let cases = [
        // Kept and generated breaking changes, kept first, in one list.
        (true, true),
        // Kept breaking changes only.
        (true, false),
        // Generated breaking changes only.
        (false, true),
        // Neither: the kept lead-ins are dropped with nothing under them.
        (false, false),
    ];
    for (kept, generated) in cases {
        let unreleased = if kept {
            format!("**Breaking changes**\n\n{kept_breaking}\n**Changes**\n")
        } else {
            "**Breaking changes**\n\n**Changes**\n".to_owned()
        };
        let releases =
            format!("# Releases\n\n## Unreleased\n\n{unreleased}\n## v0.1.0\n\n- First.\n");
        let fixture = Fixture::new(&releases);
        let base = fixture.git(&["rev-parse", "HEAD"]);
        // Starting after the breaking commit leaves it out.
        let since = if generated {
            "v0.1.0".to_owned()
        } else {
            fixture.sha("Change the parser's result.")
        };
        let typo = fixture.sha("Fix a typo.");
        let mut changes = format!(
            "- Share the task package. ([#6]({REPOSITORY}/pull/6))\n- Fix a typo. ([{}]({REPOSITORY}/commit/{typo}))\n",
            &typo[..7]
        );
        if generated {
            changes.push_str(&format!("- Change the parser's result. ([#4]({REPOSITORY}/pull/4))\n- Add the parser. ([#2]({REPOSITORY}/pull/2))\n"));
        }
        let breaking = [
            kept.then_some(kept_breaking),
            generated.then_some(&generated_breaking),
        ]
        .into_iter()
        .flatten()
        .collect::<String>();
        let expected = if breaking.is_empty() {
            changes
        } else {
            format!("**Breaking changes**\n\n{breaking}\n**Changes**\n\n{changes}")
        };
        let case = format!("kept {kept}, generated {generated}");
        let preview = fixture.call("releases:notes", &["Unreleased", "--since", &since]);
        assert_eq!(preview.unwrap(), expected, "{case}");

        fixture.git(&["switch", "--quiet", "--create", "release-v0.2.0"]);
        fixture
            .call("releases:update", &["v0.2.0", "--since", &since])
            .unwrap();
        fixture.commit(&[], "Bump minor version.\n\nRelease: v0.2.0");
        assert_eq!(
            fixture.releases(),
            format!("# Releases\n\n## v0.2.0\n\n{expected}\n## v0.1.0\n\n- First.\n"),
            "{case}"
        );
        let verified = fixture.call("releases:verify", &["v0.2.0", "--since", &since]);
        assert!(verified.is_ok(), "{case}: {verified:?}");
        // The check judges a release by the notes the hook generates, which
        // start at the previous tag.
        let checked = fixture.call("releases:check", &[&base]);
        assert_eq!(checked.is_ok(), generated, "{case}: {checked:?}");
    }
}

#[test]
fn the_same_history_always_gives_byte_identical_notes() {
    let first = Fixture::new(RELEASES);
    let second = Fixture::new(RELEASES);
    assert_eq!(
        first.git(&["rev-parse", "HEAD"]),
        second.git(&["rev-parse", "HEAD"])
    );
    let preview = first.call("releases:notes", &["Unreleased"]).unwrap();
    assert_eq!(
        first.call("releases:notes", &["Unreleased"]).unwrap(),
        preview
    );
    first.call("releases:update", &["v0.2.0"]).unwrap();
    second.call("releases:update", &["v0.2.0"]).unwrap();
    assert_eq!(
        fs::read(first.root().join("releases.md")).unwrap(),
        fs::read(second.root().join("releases.md")).unwrap()
    );
}

#[test]
fn lists_pending_commits_until_the_release_is_tagged() {
    let fixture = Fixture::new(RELEASES);
    let pending = fixture.call("releases:pending", &[]).unwrap();
    let subjects: Vec<_> = pending
        .as_array()
        .unwrap()
        .iter()
        .map(|commit| commit["subject"].as_str().unwrap())
        .collect();
    assert_eq!(
        subjects,
        [
            "Share the task package. (#6)",
            "Fix a typo.",
            "Change the parser's result. (#4)",
            "Add the parser. (#2)",
        ]
    );
    assert_eq!(pending[0]["sha"], fixture.sha("Share the task package."));

    fixture.release("v0.2.0");
    fixture.git(&["tag", "v0.2.0"]);
    assert_eq!(
        fixture.call("releases:pending", &[]).unwrap(),
        Value::Array(Vec::new())
    );
    fixture.commit(
        &[(".github/dependabot.yml", "version: 2\n")],
        "Configure Dependabot. (#7)",
    );
    assert_eq!(
        fixture.call("releases:pending", &[]).unwrap(),
        Value::Array(Vec::new())
    );
    let error = fixture.call("releases:update", &["v0.3.0"]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "releases:update: no commits in the release scope since v0.2.0; there is nothing to release"
    );
}

#[test]
fn options_override_the_range_scope_and_links() {
    let fixture = Fixture::new(RELEASES);
    let parser = fixture.sha("Add the parser.");
    let notes = fixture
        .call(
            "releases:notes",
            &[
                "Unreleased",
                "--since",
                &parser,
                "--scope",
                "src",
                "--exclude",
                "src/lib.rs",
                "--repository",
                "https://example.com/fork/",
            ],
        )
        .unwrap();
    assert_eq!(
        notes,
        "**Breaking changes**\n\n- `parse` returns a `Result`. ([#4](https://example.com/fork/pull/4))\n\n**Changes**\n\n- Change the parser's result. ([#4](https://example.com/fork/pull/4))\n"
    );
    let pending = fixture
        .call(
            "releases:pending",
            &["--scope", ":(top)benchmarks", "--exclude", ":(exclude)*.md"],
        )
        .unwrap();
    assert_eq!(pending.as_array().unwrap().len(), 0);
}

#[test]
fn chooses_the_newest_earlier_tag_with_the_configured_prefix() {
    let fixture = Fixture::empty();
    let manifest = "[workspace.metadata.bake.release]\ntag-prefix = \"fixture-v\"\n";
    fixture.commit(
        &[("Cargo.toml", manifest), ("releases.md", RELEASES)],
        "Start. (#1)",
    );
    fixture.git(&["tag", "fixture-v0.1.0"]);
    fixture.commit(&[("a.rs", "1\n")], "Candidate. (#2)");
    fixture.git(&["tag", "fixture-v0.2.0-rc.1"]);
    fixture.git(&["tag", "v9.0.0"]);
    fixture.git(&["tag", "fixture-vNext"]);
    fixture.commit(&[("b.rs", "1\n")], "Future. (#3)");
    fixture.git(&["tag", "fixture-v9.0.0"]);
    fixture.git(&["switch", "--quiet", "--create", "side"]);
    fixture.commit(&[("c.rs", "1\n")], "Side. (#4)");
    fixture.git(&["tag", "fixture-v0.3.0"]);
    fixture.git(&["switch", "--quiet", "main"]);
    fixture.commit(&[("d.rs", "1\n")], "Final. (#5)");

    let subjects = |arguments: &[&str]| -> Vec<String> {
        let pending = fixture.call("releases:pending", arguments).unwrap();
        pending
            .as_array()
            .unwrap()
            .iter()
            .map(|commit| commit["subject"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(subjects(&[]), ["Final. (#5)"]);
    fixture
        .call("releases:update", &["fixture-v0.2.0"])
        .unwrap();
    assert!(
        fixture
            .releases()
            .starts_with("# Releases\n\n## fixture-v0.2.0\n\n- Final. (#5)\n- Future. (#3)\n\n")
    );
}

#[test]
fn uses_the_whole_history_without_a_previous_tag() {
    let fixture = Fixture::empty();
    fixture.commit(&[("releases.md", "# Releases\n")], "Start.");
    fixture.commit(&[("a.rs", "1\n")], "Grüße aus 東京. (#2)");
    fixture.call("releases:update", &["v1"]).unwrap();
    assert_eq!(
        fixture.releases(),
        "# Releases\n\n## v1\n\n- Grüße aus 東京. (#2)\n- Start.\n"
    );
}

#[test]
fn notes_start_after_the_configured_commit_until_a_release_is_tagged() {
    let fixture = Fixture::empty();
    fixture.commit(&[("src/lib.rs", "// Imported.\n")], "Imported work. (#1)");
    // A release tag of the inherited history, above the fork's first version.
    fixture.git(&["tag", "v0.6.10"]);
    let fork = fixture.commit(&[("src/lib.rs", "// Moved.\n")], "Move the imported crate.");
    // A fork cut at an inherited release: a tag on the boundary is inherited too.
    fixture.git(&["tag", "--annotate", "--message", "Inherited.", "v0.6.11"]);
    let manifest = format!(
        "[package]\nname = \"fixture\"\nrepository = \"{REPOSITORY}\"\n\n[package.metadata.bake.release]\nnotes-since = \"{fork}\"\n"
    );
    fixture.commit(&[("Cargo.toml", &manifest)], "Fork the crate. (#2)");
    fixture.commit(&[("src/a.rs", "1\n")], "Add a feature. (#3)");
    let base = fixture.git(&["rev-parse", "HEAD"]);

    let subjects = |arguments: &[&str]| -> Vec<String> {
        let pending = fixture.call("releases:pending", arguments).unwrap();
        pending
            .as_array()
            .unwrap()
            .iter()
            .map(|commit| commit["subject"].as_str().unwrap().to_owned())
            .collect()
    };
    // The boundary and the commits it reaches are left out, unless `--since` says
    // otherwise, and so are the inherited tags.
    assert_eq!(
        subjects(&[]),
        ["Add a feature. (#3)", "Fork the crate. (#2)"]
    );
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        format!(
            "- Add a feature. ([#3]({REPOSITORY}/pull/3))\n- Fork the crate. ([#2]({REPOSITORY}/pull/2))\n"
        )
    );
    assert_eq!(
        subjects(&["--since", &format!("{fork}^")]),
        [
            "Add a feature. (#3)",
            "Fork the crate. (#2)",
            "Move the imported crate."
        ]
    );

    // The first release's notes, its verification and its check all start there.
    fixture.git(&["switch", "--quiet", "--create", "release-v0.1.0"]);
    let release = fixture.release("v0.1.0");
    assert_eq!(
        fixture.releases(),
        format!(
            "## v0.1.0\n\n- Add a feature. ([#3]({REPOSITORY}/pull/3))\n- Fork the crate. ([#2]({REPOSITORY}/pull/2))\n"
        )
    );
    assert_eq!(
        fixture
            .call("releases:verify", &["v0.1.0", "--sha", &release])
            .unwrap(),
        serde_json::json!({"version": "v0.1.0", "commits": 2})
    );
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );

    // Once a release is tagged, the tag bounds the notes instead.
    fixture.git(&["tag", "v0.1.0"]);
    fixture.commit(&[("src/b.rs", "1\n")], "Add another feature. (#4)");
    assert_eq!(subjects(&[]), ["Add another feature. (#4)"]);
}

#[test]
fn the_notes_boundary_must_be_an_ancestor() {
    let fixture = Fixture::empty();
    fixture.commit(&[("src/lib.rs", "// Start.\n")], "Start. (#1)");
    fixture.git(&["switch", "--quiet", "--create", "side"]);
    let side = fixture.commit(&[("src/side.rs", "1\n")], "Side. (#2)");
    fixture.git(&["switch", "--quiet", "main"]);
    fixture.commit(&[("src/a.rs", "1\n")], "Main. (#3)");
    let boundary = |since: &str| {
        fixture.write(
            "Cargo.toml",
            &format!("[workspace.metadata.bake.release]\nnotes-since = \"{since}\"\n"),
        );
        fixture
            .call("releases:pending", &[])
            .unwrap_err()
            .to_string()
    };
    let error = boundary(&side);
    assert!(
        error.contains(&format!(
            "Cargo metadata bake.release.notes-since \"{side}\" is not an ancestor of "
        )),
        "{error}"
    );
    for since in ["missing", ""] {
        let error = boundary(since);
        assert!(
            error.contains(&format!(
                "Cargo metadata bake.release.notes-since {since:?} must name a commit in this clone"
            )),
            "{error}"
        );
    }
}

#[test]
fn verifies_the_release_against_the_history_of_its_first_parent() {
    let fixture = Fixture::new(RELEASES);
    fixture.git(&["switch", "--quiet", "--create", "release-v0.2.0"]);
    let release = fixture.release("v0.2.0");
    assert_eq!(
        fixture
            .call("releases:verify", &["v0.2.0", "--sha", &release])
            .unwrap(),
        serde_json::json!({"version": "v0.2.0", "commits": 4})
    );

    // A feature merged while the release was open makes the merge candidate stale.
    fixture.git(&["switch", "--quiet", "main"]);
    fixture.commit(&[("src/late.rs", "// Late.\n")], "Add a late feature. (#8)");
    fixture.git(&["merge", "--quiet", "--no-ff", "--no-edit", "release-v0.2.0"]);
    let error = fixture.call("releases:verify", &["v0.2.0"]).unwrap_err();
    assert!(
        error.to_string().contains(&format!(
            "line 7 should be \"- Add a late feature. ([#8]({REPOSITORY}/pull/8))\" but is \"- Share the task package."
        )),
        "{error}"
    );

    // A hand edit to the generated section is reported too.
    fixture.git(&["switch", "--quiet", "release-v0.2.0"]);
    let edited = fixture
        .releases()
        .replace("- Fix a typo.", "- Fix a typo, by hand.");
    fixture.write("releases.md", &edited);
    fixture.git(&["commit", "--quiet", "--amend", "--no-edit", "--all"]);
    let error = fixture
        .call(
            "releases:verify",
            &["v0.2.0", "--sha", "HEAD", "--since", "v0.1.0"],
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("line 8 should be \"- Fix a typo."),
        "{error}"
    );
}

#[test]
fn verification_reports_missing_inputs() {
    let fixture = Fixture::new(RELEASES);
    let root = fixture.git(&["rev-list", "--max-parents=0", "HEAD"]);
    for (arguments, message) in [
        (vec!["v0.2.0", "--sha", "missing"], "missing^{commit}"),
        (vec!["v0.2.0", "--sha", root.as_str()], "^1^{commit}"),
        (vec!["v0.2.0", "--since", "missing"], "missing^{commit}"),
        (vec!["v0.2.0", "--since", "HEAD^"], "nothing to release"),
        (vec!["v0.1.0"], "\"v0.1.0\" already exists"),
        (vec!["v0.2.0"], "release heading \"v0.2.0\" not found"),
    ] {
        let error = fixture.call("releases:verify", &arguments).unwrap_err();
        assert!(
            error.to_string().contains(message),
            "{arguments:?}: {error}"
        );
    }

    // A candidate without the document has nothing to verify, but one missing
    // from the parent counts as empty, so only the section is missing.
    fs::remove_file(fixture.root().join("releases.md")).unwrap();
    fixture.commit(&[], "Remove the notes.");
    let error = fixture.call("releases:verify", &["v0.2.0"]).unwrap_err();
    assert!(error.to_string().contains(":./releases.md"), "{error}");
    fixture.commit(&[("releases.md", RELEASES)], "Restore the notes.");
    let error = fixture.call("releases:verify", &["v0.2.0"]).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("release heading \"v0.2.0\" not found"),
        "{error}"
    );
    // A document outside the repository cannot be read from its history.
    let error = fixture
        .call("releases:verify", &["v0.2.0", "--path", "../outside.md"])
        .unwrap_err();
    assert!(error.to_string().contains(":./../outside.md"), "{error}");
}

#[test]
fn checks_that_only_release_commits_edit_the_document() {
    let fixture = Fixture::new(RELEASES);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    for base in ["", "0000000000000000000000000000000000000000"] {
        assert_eq!(
            fixture.call("releases:check", &[base]).unwrap(),
            serde_json::json!({"changed": false, "curated": false, "release": false})
        );
    }
    fixture.commit(&[("src/new.rs", "// New.\n")], "Add a feature. (#9)");
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": false, "curated": false, "release": false})
    );
    let edited = format!("{RELEASES}- By hand.\n");
    fixture.commit(&[("releases.md", &edited)], "Edit the notes by hand. (#10)");
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(
        error.to_string().contains(": releases.md is generated"),
        "{error}"
    );
    let hand_edit = fixture.git(&["rev-parse", "HEAD"]);

    // A release branch passes, and so does GitHub's merge commit of it into a
    // base that has moved on, whose own message has no trailer.
    fixture.git(&["switch", "--quiet", "--create", "release-v0.2.0", &base]);
    let release = fixture.release("v0.2.0");
    assert_eq!(
        fixture
            .call("releases:check", &[&base, "--head", &release])
            .unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );
    fixture.git(&["switch", "--quiet", "--create", "moved", &base]);
    fixture.commit(&[("src/moved.rs", "// Moved.\n")], "Move on. (#11)");
    fixture.git(&["merge", "--quiet", "--no-ff", "--no-edit", "release-v0.2.0"]);
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );

    // A hand edit brought in by a merge fails, naming the commit.
    fixture.git(&["merge", "--quiet", "--no-ff", "--no-edit", &hand_edit]);
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(error.to_string().contains(&hand_edit[..12]), "{error}");

    // So does an edit made only in a merge commit.
    fixture.git(&["switch", "--quiet", "--create", "evil", &base]);
    fixture.git(&["merge", "--quiet", "--no-ff", "--no-commit", "moved~2"]);
    fixture.write("releases.md", &edited);
    fixture.git(&["commit", "--quiet", "--all", "--no-edit"]);
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(
        error.to_string().contains("but a merge changes more"),
        "{error}"
    );
    fixture.git(&["switch", "--quiet", "main"]);
    assert!(
        fixture
            .call("releases:check", &[&base, "--head", "missing"])
            .is_err()
    );
    assert!(fixture.call("releases:check", &["missing"]).is_err());
    let error = fixture
        .call("releases:check", &[&base, "--path", "../outside.md"])
        .unwrap_err();
    assert!(error.to_string().contains(": git log"), "{error}");

    // A base with no common history cannot be compared.
    fixture.git(&["switch", "--quiet", "--orphan", "unrelated"]);
    let unrelated = fixture.commit(&[("other.md", "Other.\n")], "Unrelated.");
    fixture.git(&["switch", "--quiet", "main"]);
    let error = fixture.call("releases:check", &[&unrelated]).unwrap_err();
    assert!(error.to_string().contains(": git merge-base"), "{error}");
}

const RELEASED: &str = "only a release commit may change it";
const HAND_EDIT: &str = "revert that change";

fn released() -> Value {
    serde_json::json!({"changed": true, "curated": false, "release": true})
}

/// The notes `releases:update VERSION` would commit from `base`.
fn generated_at(fixture: &Fixture, base: &str, version: &str) -> String {
    fixture.git(&["reset", "--quiet", "--hard", base]);
    fixture.call("releases:update", &[version]).unwrap();
    let generated = fixture.releases();
    fixture.git(&["reset", "--quiet", "--hard", base]);
    generated
}

#[test]
fn a_release_commit_adds_one_version_heading_with_the_generated_notes() {
    let fixture = Fixture::new(RELEASES);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    let generated = generated_at(&fixture, &base, "v0.2.0");

    // The release task's commit, with no trailer, passes.
    fixture.release("v0.2.0");
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        released()
    );

    // So does an earlier release commit, whose trailer names its heading.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.commit(
        &[("releases.md", &generated)],
        "Bump minor version.\n\nRelease: v0.2.0",
    );
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        released()
    );

    // The heading's tag prefix is the manifest's.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let prefixed = MANIFEST.replace(
        "[package.metadata.bake.release]\n",
        "[package.metadata.bake.release]\ntag-prefix = \"fixture-v\"\n",
    );
    let custom = fixture.commit(&[("Cargo.toml", &prefixed)], "Prefix the tags.");
    fixture.release("fixture-v0.2.0");
    assert_eq!(
        fixture.call("releases:check", &[&custom]).unwrap(),
        released()
    );
}

#[test]
fn a_commit_that_looks_like_a_release_but_is_not_one_is_refused() {
    let fixture = Fixture::new(RELEASES);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    let generated = generated_at(&fixture, &base, "v0.2.0");
    let refused = |fixture: &Fixture, base: &str, sha: &str, reason: &str| {
        let message = fixture
            .call("releases:check", &[base])
            .unwrap_err()
            .to_string();
        assert!(message.contains(RELEASED), "{message}");
        assert!(!message.contains(HAND_EDIT), "{message}");
        assert!(
            message.contains(&format!("{} {reason}", &sha[..12])),
            "{reason}: {message}"
        );
    };

    // A trailer on a commit that adds no heading, or deletes the document.
    let edited = format!("{RELEASES}- By hand.\n");
    let forged = fixture.commit(
        &[("releases.md", &edited)],
        "Edit the notes by hand. (#12)\n\nRelease: v0.2.0",
    );
    refused(
        &fixture,
        &base,
        &forged,
        "has a `Release:` trailer naming v0.2.0, but adds no release heading, `v` followed by a semantic version",
    );
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.git(&["rm", "--quiet", "releases.md"]);
    let deleted = fixture.commit(&[], "Bump minor version.\n\nRelease: v0.2.0");
    refused(
        &fixture,
        &base,
        &deleted,
        "has a `Release:` trailer naming v0.2.0, but adds no",
    );

    // Generated notes under a trailer naming another version.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let other = fixture.commit(
        &[("releases.md", &generated)],
        "Bump minor version.\n\nRelease: v0.3.0",
    );
    refused(
        &fixture,
        &base,
        &other,
        "has a `Release:` trailer naming v0.3.0, but adds the `## v0.2.0` heading",
    );

    // Two release headings, even when one holds the generated notes.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let two = generated.replace("## v0.1.0", "## v0.1.1\n\n- Also.\n\n## v0.1.0");
    let several = fixture.commit(&[("releases.md", &two)], "Bump minor version.");
    refused(
        &fixture,
        &base,
        &several,
        "adds 2 release headings, `## v0.2.0`, `## v0.1.1`, where a release adds one",
    );

    // A heading that is not the tag prefix and a semantic version, under a
    // trailer naming it, even with the notes releases:update writes for it,
    // which passed before release commits were recognized by their heading.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.call("releases:update", &["Next"]).unwrap();
    let next = fixture.commit(&[], "Bump minor version.\n\nRelease: Next");
    refused(
        &fixture,
        &base,
        &next,
        "has a `Release:` trailer naming Next, but adds no release heading, `v` followed by a semantic version",
    );

    // Several trailers are listed, and each must name the heading.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let trailers = fixture.commit(
        &[("releases.md", &generated)],
        "Bump minor version.\n\nRelease: v0.2.0\nRelease: v0.2.1",
    );
    refused(
        &fixture,
        &base,
        &trailers,
        "has a `Release:` trailer naming v0.2.1, but adds the `## v0.2.0` heading",
    );

    // A version that is not above a release tag reachable from the parent,
    // even by its build metadata alone.
    for heading in ["v0.0.9", "v0.1.0", "v0.1.0+again"] {
        fixture.git(&["reset", "--quiet", "--hard", &base]);
        let lower = format!("{RELEASES}\n## {heading}\n\n- Again.\n");
        let lower = fixture.commit(&[("releases.md", &lower)], "Bump minor version.");
        refused(
            &fixture,
            &base,
            &lower,
            &format!("adds `## {heading}`, which is not above the v0.1.0 tag"),
        );
    }

    // A section that is not tagged blocks only its own version: a later
    // release below it passes, and a second copy of it cannot be generated.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let stray = generated.replacen("## v0.2.0", "## v9.0.0", 1);
    let stray = fixture.commit(&[("releases.md", &stray)], "Add a stray section.");
    fixture.release("v0.2.0");
    assert_eq!(
        fixture.call("releases:check", &[&stray]).unwrap(),
        released()
    );
    fixture.git(&["reset", "--quiet", "--hard", &stray]);
    let copy = format!("{}\n## v9.0.0\n\n- Again.\n", fixture.releases());
    let copied = fixture.commit(&[("releases.md", &copy)], "Bump major version.");
    refused(
        &fixture,
        &stray,
        &copied,
        "adds `## v9.0.0`, but the notes for v9.0.0 cannot be generated from the history of its first parent: release heading \"v9.0.0\" already exists",
    );

    // A document that is not UTF-8 is not byte for byte the generated one.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let mut bytes = generated.clone().into_bytes();
    bytes.extend_from_slice(b"\xff\n");
    fs::write(fixture.root().join("releases.md"), bytes).unwrap();
    let invalid = fixture.commit(&[], "Bump minor version.");
    refused(
        &fixture,
        &base,
        &invalid,
        "adds `## v0.2.0`, but releases.md is not valid UTF-8",
    );

    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.git(&["tag", "v0.3.0"]);
    let behind = fixture.commit(&[("releases.md", &generated)], "Bump minor version.");
    refused(
        &fixture,
        &base,
        &behind,
        "adds `## v0.2.0`, which is not above the v0.3.0 tag",
    );
    fixture.git(&["tag", "--delete", "v0.3.0"]);

    // The same notes with other line endings, or another file mode.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let crlf = fixture.commit(
        &[("releases.md", &generated.replace('\n', "\r\n"))],
        "Bump minor version.",
    );
    refused(
        &fixture,
        &base,
        &crlf,
        "adds `## v0.2.0`, but releases.md differs from what `releases:update v0.2.0` writes from the history of its first parent: its line endings or final newline differ",
    );
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.write("releases.md", &generated);
    fixture.git(&["add", "releases.md"]);
    fixture.git(&["update-index", "--chmod=+x", "releases.md"]);
    fixture.git(&["commit", "--quiet", "--message", "Bump minor version."]);
    let executable = fixture.git(&["rev-parse", "HEAD"]);
    refused(
        &fixture,
        &base,
        &executable,
        "adds `## v0.2.0`, but it gives releases.md the mode 100755, where a release keeps the document's mode, or creates it as a regular file",
    );

    // A heading without the manifest's tag prefix is no release heading: a
    // hand edit, refused as a release under a trailer naming it.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let prefixed = MANIFEST.replace(
        "[package.metadata.bake.release]\n",
        "[package.metadata.bake.release]\ntag-prefix = \"fixture-v\"\n",
    );
    let custom = fixture.commit(&[("Cargo.toml", &prefixed)], "Prefix the tags.");
    fixture.call("releases:update", &["v0.2.0"]).unwrap();
    let unprefixed = fixture.commit(&[], "Bump minor version.\n\nRelease: v0.2.0");
    refused(
        &fixture,
        &custom,
        &unprefixed,
        "has a `Release:` trailer naming v0.2.0, but adds no release heading, `fixture-v` followed by a semantic version",
    );

    // With an empty tag prefix, a release heading is a semantic version alone.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let bare_versions = MANIFEST.replace(
        "[package.metadata.bake.release]\n",
        "[package.metadata.bake.release]\ntag-prefix = \"\"\n",
    );
    let unprefixed = fixture.commit(&[("Cargo.toml", &bare_versions)], "Drop the tag prefix.");
    let forged = fixture.commit(
        &[("releases.md", &edited)],
        "Edit the notes by hand. (#12)\n\nRelease: 0.2.0",
    );
    refused(
        &fixture,
        &unprefixed,
        &forged,
        "has a `Release:` trailer naming 0.2.0, but adds no release heading, a semantic version",
    );

    // Generated notes with a hand edit elsewhere in the document.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let tampered = generated.replace("- First.", "- First, and more.");
    let tampered = fixture.commit(&[("releases.md", &tampered)], "Bump minor version.");
    refused(
        &fixture,
        &base,
        &tampered,
        "adds `## v0.2.0`, but releases.md differs from what `releases:update v0.2.0` writes from the history of its first parent: line",
    );

    // A heading with nothing to release since the previous tag.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.git(&["tag", "v0.1.5"]);
    let empty = fixture.commit(&[("releases.md", &generated)], "Bump minor version.");
    refused(
        &fixture,
        &base,
        &empty,
        "adds `## v0.2.0`, but the notes for v0.2.0 cannot be generated from the history of its first parent: no commits in the release scope since v0.1.5",
    );
    fixture.git(&["tag", "--delete", "v0.1.5"]);

    // A parent whose document is not UTF-8, so the history of its curated
    // breaking changes cannot be read.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fs::write(
        fixture.root().join("releases.md"),
        b"# Releases \xff\n\n## Unreleased\n\n**Breaking changes**\n\n- Breaks.\n",
    )
    .unwrap();
    let unreadable = fixture.commit(&[], "Curate the notes.");
    let release = fixture.commit(
        &[("releases.md", "# Releases\n\n## v0.2.0\n\n- Breaks.\n")],
        "Bump minor version.",
    );
    refused(
        &fixture,
        &unreadable,
        &release,
        "adds `## v0.2.0`, but the notes for v0.2.0 cannot be generated from the history of its first parent: releases.md has a curated Breaking changes list, but its history cannot be read",
    );

    // A commit that creates the document with notes other than the generated
    // ones, which a missing document gives.
    let bare = Fixture::empty();
    let start = bare.commit(&[("Cargo.toml", MANIFEST)], "Initial commit.");
    let added = bare.commit(&[("releases.md", RELEASES)], "Bump minor version.");
    refused(
        &bare,
        &start,
        &added,
        "adds `## v0.1.0`, but releases.md differs from what `releases:update v0.1.0` writes from the history of its first parent: line",
    );
}

#[test]
fn hand_edits_and_unreadable_manifests_are_reported_as_such() {
    let fixture = Fixture::new(RELEASES);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    let message = |fixture: &Fixture| {
        fixture
            .call("releases:check", &[&base])
            .unwrap_err()
            .to_string()
    };

    // A hand edit that adds no heading and has no trailer gets only the
    // curation advice.
    let edited = format!("{RELEASES}- By hand.\n");
    let edit = fixture.commit(&[("releases.md", &edited)], "Edit the notes by hand. (#12)");
    let error = message(&fixture);
    assert!(
        error.contains(&format!("but {} changes more: {HAND_EDIT}", &edit[..12])),
        "{error}"
    );
    assert!(!error.contains(RELEASED), "{error}");

    // With a failed release after it, both are reported.
    let generated = "# Releases\n\n## v0.2.0\n\n- Made up.\n\n## v0.1.0\n\n- First.\n- By hand.\n";
    let release = fixture.commit(&[("releases.md", generated)], "Bump minor version.");
    let error = message(&fixture);
    assert!(error.contains(RELEASED), "{error}");
    assert!(
        error.contains(&format!("; {} adds `## v0.2.0`", &release[..12])),
        "{error}"
    );
    assert!(
        error.contains(&format!("but {} changes more: {HAND_EDIT}", &edit[..12])),
        "{error}"
    );

    // The tag prefix comes from the checked-out manifest, so a broken one
    // fails the check rather than counting as a hand edit.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let release = fixture.release("v0.2.0");
    fixture.write("Cargo.toml", "[package\n");
    let error = message(&fixture);
    assert!(
        error.contains(&format!(
            "releases:check reads the tag prefix from the checked-out manifest to judge {}, which adds a `##` heading or has a `Release:` trailer: could not parse",
            &release[..12]
        )),
        "{error}"
    );
    assert!(!error.contains(HAND_EDIT), "{error}");
}

#[test]
fn generation_reports_git_and_manifest_errors() {
    let empty = Fixture::empty();
    empty.write("releases.md", RELEASES);
    for arguments in [vec!["Unreleased"], vec!["Unreleased", "--since", "HEAD"]] {
        assert!(
            empty.call("releases:notes", &arguments).is_err(),
            "{arguments:?}"
        );
    }

    let fixture = Fixture::new(RELEASES);
    for (task, arguments) in [
        ("releases:notes", vec!["Unreleased", "--since", "missing"]),
        ("releases:update", vec!["v0.2.0", "--since", "missing"]),
        ("releases:update", vec!["v0.1.0"]),
        ("releases:pending", vec!["--since", "missing"]),
        ("releases:pending", vec!["--scope", ":(unknown-magic)src"]),
    ] {
        assert!(
            fixture.call(task, &arguments).is_err(),
            "{task} {arguments:?}"
        );
    }
    assert_eq!(fixture.releases(), RELEASES);

    fixture.write("Cargo.toml", "[package\n");
    assert!(fixture.call("releases:pending", &[]).is_err());
}

const UNRELEASED: &str =
    "# Releases\n\n## Unreleased\n\n- Hand-written.\n\n## v0.1.0\n\n- First.\n";

/// The document with the body of its `## Unreleased` section replaced.
fn curated(document: &str, body: &str) -> String {
    document.replace("- Hand-written.\n", body)
}

const CURATED: &str = "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n\n**Changes**\n\n- Hand-written.\n";

fn breaking_subjects(pending: &Value) -> Vec<(String, bool)> {
    pending
        .as_array()
        .unwrap()
        .iter()
        .map(|commit| {
            let superseded = &commit["breaking_superseded"];
            assert!(superseded.is_null() || superseded == true, "{commit}");
            (
                commit["subject"].as_str().unwrap().to_owned(),
                superseded == true,
            )
        })
        .collect()
}

#[test]
fn a_curated_breaking_list_replaces_the_paragraphs_of_commits_up_to_its_curation() {
    let fixture = Fixture::new(UNRELEASED);
    let link = |number: u32| format!("([#{number}]({REPOSITORY}/pull/{number}))");
    let typo = fixture.sha("Fix a typo.");
    let typo = format!(
        "- Fix a typo. ([{}]({REPOSITORY}/commit/{typo}))\n",
        &typo[..7]
    );
    let older = format!(
        "- Share the task package. {}\n{typo}- Change the parser's result. {}\n- Add the parser. {}\n",
        link(6),
        link(4),
        link(2)
    );

    // Without a curated list, editing the body supersedes nothing.
    fixture.commit(
        &[("releases.md", &curated(UNRELEASED, "- Rewritten.\n"))],
        "Rewrite the unreleased notes. (#7)",
    );
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        format!(
            "**Breaking changes**\n\n- `parse` returns a `Result`. {}\n\n**Changes**\n\n- Rewritten.\n- Rewrite the unreleased notes. {}\n{older}",
            link(4),
            link(7)
        )
    );
    let pending = fixture.call("releases:pending", &[]).unwrap();
    assert!(
        breaking_subjects(&pending)
            .iter()
            .all(|(_, superseded)| !superseded)
    );

    // The curation's own paragraphs and those before it give way to its list,
    // but a later pull request's still follow it.
    fixture.commit(
        &[("releases.md", &curated(UNRELEASED, CURATED))],
        "Curate the breaking changes. (#8)\n\nBreaking: Superseded by the list itself.",
    );
    fixture.commit(
        &[("src/parser.rs", "// Parser of strings.\n")],
        "Parse strings. (#9)\n\nBreaking: `parse` takes a `&str`.",
    );
    let expected = format!(
        "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n- `parse` takes a `&str`. {}\n\n**Changes**\n\n- Hand-written.\n- Parse strings. {}\n- Curate the breaking changes. {}\n- Rewrite the unreleased notes. {}\n{older}",
        link(9),
        link(9),
        link(8),
        link(7)
    );
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        expected
    );
    let pending = fixture.call("releases:pending", &[]).unwrap();
    assert_eq!(
        breaking_subjects(&pending),
        [
            ("Parse strings. (#9)".to_owned(), false),
            ("Curate the breaking changes. (#8)".to_owned(), true),
            ("Rewrite the unreleased notes. (#7)".to_owned(), true),
            ("Share the task package. (#6)".to_owned(), true),
            ("Fix a typo.".to_owned(), true),
            ("Change the parser's result. (#4)".to_owned(), true),
            ("Add the parser. (#2)".to_owned(), true),
        ]
    );

    // Following the document's renames does not change the history searched.
    fixture.git(&["config", "log.follow", "true"]);
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        expected
    );

    // A scope that leaves out the document still supersedes by position.
    let scoped = fixture.call(
        "releases:notes",
        &["Unreleased", "--scope", "src/parser.rs", "--repository", ""],
    );
    assert_eq!(
        scoped.unwrap(),
        "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n- `parse` takes a `&str`. (#9)\n\n**Changes**\n\n- Hand-written.\n- Parse strings. (#9)\n- Change the parser's result. (#4)\n- Add the parser. (#2)\n"
    );

    // Changing only the line endings of the document is no curation.
    fixture.commit(
        &[(
            "releases.md",
            &curated(UNRELEASED, CURATED).replace('\n', "\r\n"),
        )],
        "Use CRLF. (#10)\n\nBreaking: Line endings.",
    );
    let expected = expected
        .replace(
            "- `parse` takes",
            &format!("- Line endings. {}\n- `parse` takes", link(10)),
        )
        .replace(
            "- Hand-written.\n",
            &format!("- Hand-written.\n- Use CRLF. {}\n", link(10)),
        );
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        expected
    );

    // The release writes, verifies and passes the check with the same notes.
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["switch", "--quiet", "--create", "release-v0.2.0"]);
    fixture.release("v0.2.0");
    assert_eq!(
        fixture.call("releases:notes", &["v0.2.0"]).unwrap(),
        format!("\r\n{}\r\n", expected.replace('\n', "\r\n"))
    );
    assert!(fixture.call("releases:verify", &["v0.2.0"]).is_ok());
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );
}

#[test]
fn a_merge_on_the_first_parent_history_can_curate_the_list() {
    let fixture = Fixture::new(UNRELEASED);
    fixture.git(&["switch", "--quiet", "--create", "curation"]);
    fixture.commit(
        &[("releases.md", &curated(UNRELEASED, CURATED))],
        "Curate the breaking changes.\n\nBreaking: On the side branch.",
    );
    fixture.git(&["switch", "--quiet", "main"]);
    fixture.commit(
        &[("src/early.rs", "// Early.\n")],
        "Break early. (#7)\n\nBreaking: Early.",
    );
    fixture.git(&[
        "merge",
        "--quiet",
        "--no-ff",
        "--message",
        "Merge the curation. (#8)\n\nBreaking: In the merge.",
        "curation",
    ]);
    fixture.commit(
        &[("src/late.rs", "// Late.\n")],
        "Break late. (#9)\n\nBreaking: Late.",
    );
    let notes = fixture
        .call("releases:notes", &["Unreleased", "--repository", ""])
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        notes.starts_with(
            "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n- Late. (#9)\n\n**Changes**\n\n- Hand-written.\n- Break late. (#9)\n- Merge the curation. (#8)\n- Break early. (#7)\n"
        ),
        "{notes}"
    );

    // A merge that leaves the section as its first parent had it is no curation.
    fixture.git(&["switch", "--quiet", "--create", "stale", "curation~1"]);
    fixture.commit(&[("src/stale.rs", "// Stale.\n")], "Stale.");
    fixture.git(&["switch", "--quiet", "main"]);
    fixture.git(&[
        "merge",
        "--quiet",
        "--no-ff",
        "--message",
        "Merge a stale branch. (#10)",
        "stale",
    ]);
    fixture.commit(
        &[("src/later.rs", "// Later.\n")],
        "Break later. (#11)\n\nBreaking: Later.",
    );
    let notes = fixture
        .call("releases:notes", &["Unreleased", "--repository", ""])
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        notes.starts_with(
            "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n- Later. (#11)\n- Late. (#9)\n\n"
        ),
        "{notes}"
    );
}

#[test]
fn a_curated_list_from_before_the_release_range_supersedes_nothing() {
    let fixture = Fixture::new(&curated(UNRELEASED, CURATED));
    let notes = fixture
        .call("releases:notes", &["Unreleased", "--repository", ""])
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        notes.starts_with(
            "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n- `parse` returns a `Result`. (#4)\n\n"
        ),
        "{notes}"
    );
    let pending = fixture.call("releases:pending", &[]).unwrap();
    assert!(
        breaking_subjects(&pending)
            .iter()
            .all(|(_, superseded)| !superseded)
    );

    // Without history before it, the first commit is the curation, whatever
    // the configuration says about following and showing the root.
    let bare = Fixture::empty();
    bare.git(&["config", "log.showRoot", "false"]);
    bare.git(&["config", "log.follow", "true"]);
    bare.commit(
        &[("releases.md", &curated(UNRELEASED, CURATED))],
        "Start.\n\nBreaking: Superseded.",
    );
    assert_eq!(
        bare.call("releases:notes", &["Unreleased"]).unwrap(),
        "**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n\n**Changes**\n\n- Hand-written.\n- Start.\n"
    );
    // The history of a document outside the repository cannot be searched.
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        outside.path().join("releases.md"),
        curated(UNRELEASED, CURATED),
    )
    .unwrap();
    let name = outside.path().file_name().unwrap().to_str().unwrap();
    let path = format!("../{name}/releases.md");
    let error = bare
        .call("releases:notes", &["Unreleased", "--path", &path])
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("its history cannot be read at HEAD"),
        "{error}"
    );
    // An absolute path inside the project is read from history like a relative one.
    let absolute = bare.root().join("releases.md");
    assert_eq!(
        bare.call(
            "releases:notes",
            &["Unreleased", "--path", absolute.to_str().unwrap()]
        )
        .unwrap(),
        bare.call("releases:notes", &["Unreleased"]).unwrap()
    );
}

#[test]
fn checks_allow_pull_requests_to_change_only_the_unreleased_body() {
    for ending in ["\n", "\r\n"] {
        let document = UNRELEASED.replace('\n', ending);
        let fixture = Fixture::new(&document);
        let base = fixture.git(&["rev-parse", "HEAD"]);
        let curation = curated(UNRELEASED, CURATED).replace('\n', ending);
        let passes = |fixture: &Fixture| {
            assert_eq!(
                fixture.call("releases:check", &[&base]).unwrap(),
                serde_json::json!({"changed": true, "curated": true, "release": false}),
                "{ending:?}"
            );
        };
        let fails = |fixture: &Fixture, culprit: &str| {
            let error = fixture.call("releases:check", &[&base]).unwrap_err();
            let message = error.to_string();
            // A commit that adds a version heading is refused as a release, any other as a hand edit.
            assert!(
                message.contains(&format!("but {culprit} changes more"))
                    || message.contains(&format!("; {culprit} adds")),
                "{ending:?}: {message}"
            );
        };

        // A curation, and a later one on top of it.
        fixture.commit(&[("releases.md", &curation)], "Curate. (#20)");
        passes(&fixture);
        let again = curation.replace("Curated:", "Curated again:");
        fixture.commit(&[("releases.md", &again)], "Curate again. (#21)");
        passes(&fixture);

        // A commit that also edits a released section, or only the heading.
        for edit in [
            curation.replace("- First.", "- First, edited."),
            curation.replace("## Unreleased", "## Unreleased notes"),
            curation.replace("## Unreleased", "### Unreleased"),
            curation.replace(&format!("## Unreleased{ending}{ending}"), ""),
            curation.replace("# Releases", "# Release notes"),
            curation.replace(
                "- Hand-written.",
                "- Hand-written.\n\n## v0.0.9\n\n- Sneaked.",
            ),
            UNRELEASED
                .replace("- Hand-written.\n", CURATED)
                .replace('\n', if ending == "\n" { "\r\n" } else { "\n" }),
        ] {
            fixture.git(&["reset", "--quiet", "--hard", &base]);
            fixture.commit(&[("releases.md", &curation)], "Curate. (#20)");
            let sha = fixture.commit(&[("releases.md", &edit)], "Edit. (#22)");
            fails(&fixture, &sha[..12]);
        }

        // A curation that brings CRLF line endings into an LF document, which
        // the release would then write with.
        if ending == "\n" {
            fixture.git(&["reset", "--quiet", "--hard", &base]);
            let mixed = curation.replacen("Curated:", "Curated:\r\n", 1);
            let sha = fixture.commit(&[("releases.md", &mixed)], "Edit. (#22)");
            fails(&fixture, &sha[..12]);
        }

        // Removing the section fails, though adding it back passes.
        fixture.git(&["reset", "--quiet", "--hard", &base]);
        let released = fixture.commit(
            &[("releases.md", &RELEASES.replace('\n', ending))],
            "Remove the section. (#23)",
        );
        fails(&fixture, &released[..12]);
        fixture.commit(&[("releases.md", &curation)], "Add it back. (#24)");
        fails(&fixture, &released[..12]);

        // An edit to a released section made only in a merge of a curation.
        fixture.git(&["reset", "--quiet", "--hard", &base]);
        fixture.git(&[
            "switch",
            "--quiet",
            "--create",
            format!("side{}", ending.len()).as_str(),
        ]);
        fixture.commit(&[("releases.md", &curation)], "Curate. (#20)");
        let side = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["switch", "--quiet", "main"]);
        fixture.commit(&[("src/other.rs", "// Other.\n")], "Other. (#25)");
        let other = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["merge", "--quiet", "--no-ff", "--no-commit", &side]);
        fixture.write(
            "releases.md",
            &curation.replace("- First.", "- First, edited."),
        );
        fixture.git(&["commit", "--quiet", "--all", "--no-edit"]);
        fails(&fixture, "a merge");

        // A merge whose resolution changes only the body passes.
        fixture.git(&["reset", "--quiet", "--hard", &other]);
        fixture.git(&["merge", "--quiet", "--no-ff", "--no-commit", &side]);
        fixture.write("releases.md", &again);
        fixture.git(&["commit", "--quiet", "--all", "--no-edit"]);
        passes(&fixture);
        // So does one whose branch never touched the document.
        fixture.git(&[
            "switch",
            "--quiet",
            "--create",
            format!("plain{}", ending.len()).as_str(),
            &base,
        ]);
        fixture.commit(&[("src/plain.rs", "// Plain.\n")], "Plain. (#26)");
        let plain = fixture.git(&["rev-parse", "HEAD"]);
        fixture.git(&["switch", "--quiet", "main"]);
        fixture.git(&["reset", "--quiet", "--hard", &other]);
        fixture.git(&["merge", "--quiet", "--no-ff", "--no-commit", &plain]);
        fixture.write("releases.md", &again);
        fixture.git(&["commit", "--quiet", "--all", "--no-edit"]);
        passes(&fixture);
    }
}

#[test]
fn checks_compare_the_bytes_and_mode_of_the_document() {
    let fixture = Fixture::new(UNRELEASED);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    let fails = |fixture: &Fixture, base: &str, sha: &str| {
        let error = fixture.call("releases:check", &[base]).unwrap_err();
        assert!(error.to_string().contains(&sha[..12]), "{error}");
    };
    fixture.git(&["update-index", "--chmod=+x", "releases.md"]);
    fixture.git(&[
        "commit",
        "--quiet",
        "--message",
        "Make it executable. (#28)",
    ]);
    let sha = fixture.git(&["rev-parse", "HEAD"]);
    fails(&fixture, &base, &sha);

    // A document that is not UTF-8 cannot be curated, even where lossy text
    // would compare equal outside the body.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    let mut bytes = UNRELEASED.as_bytes().to_vec();
    bytes.extend_from_slice(b"- Bad \xff.\n");
    fs::write(fixture.root().join("releases.md"), &bytes).unwrap();
    let invalid = fixture.commit(&[], "Add a byte.");
    let mut edited = curated(UNRELEASED, CURATED).into_bytes();
    edited.extend_from_slice(b"- Bad \xfe.\n");
    fs::write(fixture.root().join("releases.md"), &edited).unwrap();
    let sha = fixture.commit(&[], "Curate. (#29)");
    fails(&fixture, &invalid, &sha);
}

#[test]
fn a_project_below_its_document_supersedes_whatever_diff_relative_says() {
    let fixture = Fixture::new(UNRELEASED);
    fixture.commit(&[("crate/Cargo.toml", MANIFEST)], "Add a crate. (#7)");
    fixture.commit(
        &[("releases.md", &curated(UNRELEASED, CURATED))],
        "Curate the breaking changes. (#8)",
    );
    let notes = || {
        let registry = Registry::discover().unwrap();
        let mut context = registry.context(fixture.root().join("crate"));
        let arguments = ["Unreleased", "--path", "../releases.md"];
        context.call("releases:notes", &arguments).unwrap()
    };
    let expected = notes();
    assert!(
        expected
            .as_str()
            .unwrap()
            .starts_with("**Breaking changes**\n\n- Curated: `parse` returns a `Result`.\n\n"),
        "{expected}"
    );
    fixture.git(&["config", "diff.relative", "true"]);
    assert_eq!(notes(), expected);
}

#[test]
fn a_pull_request_can_add_the_unreleased_section_after_a_release() {
    let fixture = Fixture::new(RELEASES);
    fixture.commit(
        &[("src/early.rs", "// Early.\n")],
        "Break early. (#7)\n\nBreaking: Early.",
    );
    fixture.release("v0.2.0");
    fixture.git(&["tag", "v0.2.0"]);
    fixture.commit(
        &[("src/next.rs", "// Next.\n")],
        "Break next. (#8)\n\nBreaking: Next, as first written.",
    );
    let base = fixture.git(&["rev-parse", "HEAD"]);
    let released = fixture.releases();
    assert!(!released.contains("## Unreleased"));

    // The section goes where the next release's will, with a curated body.
    let curation = released.replacen(
        "## v0.2.0",
        "## Unreleased\n\n**Breaking changes**\n\n- Next, as it shipped.\n\n## v0.2.0",
        1,
    );
    fixture.commit(
        &[("releases.md", &curation)],
        "Curate the next release. (#9)",
    );
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": true, "release": false})
    );
    fixture.commit(
        &[("src/later.rs", "// Later.\n")],
        "Break later. (#10)\n\nBreaking: Later.",
    );
    let notes = fixture
        .call("releases:notes", &["Unreleased", "--repository", ""])
        .unwrap();
    assert_eq!(
        notes,
        "**Breaking changes**\n\n- Next, as it shipped.\n- Later. (#10)\n\n**Changes**\n\n- Break later. (#10)\n- Curate the next release. (#9)\n- Break next. (#8)\n"
    );

    // Anywhere else, or with a body of another shape, it fails.
    for (wrong, message) in [
        (
            released.replacen("## v0.1.0", "## Unreleased\n\n- A.\n\n## v0.1.0", 1),
            "elsewhere",
        ),
        (
            released.replacen("## v0.2.0", "## Unreleased\n\nProse.\n\n## v0.2.0", 1),
            "prose",
        ),
    ] {
        fixture.git(&["reset", "--quiet", "--hard", &base]);
        let sha = fixture.commit(&[("releases.md", &wrong)], "Add it. (#11)");
        let error = fixture.call("releases:check", &[&base]).unwrap_err();
        assert!(error.to_string().contains(&sha[..12]), "{message}: {error}");
    }

    // The next release writes the curated list and verifies.
    fixture.git(&["reset", "--quiet", "--hard", &base]);
    fixture.commit(
        &[("releases.md", &curation)],
        "Curate the next release. (#9)",
    );
    fixture.release("v0.3.0");
    assert!(fixture.call("releases:verify", &["v0.3.0"]).is_ok());
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );
    assert!(
        fixture
            .call("releases:notes", &["v0.3.0", "--path", "releases.md"])
            .unwrap()
            .as_str()
            .unwrap()
            .starts_with("\n**Breaking changes**\n\n- Next, as it shipped.\n\n**Changes**")
    );
}

/// A project that has never been released, with no release document, and the
/// SHA of its last commit.
fn unreleased_project() -> (Fixture, String) {
    let fixture = Fixture::empty();
    fixture.commit(
        &[("Cargo.toml", MANIFEST), ("src/lib.rs", "// Library.\n")],
        "Initial commit.",
    );
    let base = fixture.commit(
        &[("src/parser.rs", "// Parser.\n")],
        "Add the parser. (#2)\n\nBreaking: `parse` changed before any release.",
    );
    (fixture, base)
}

/// The changes of the first release of [`unreleased_project`], after `newer`.
fn first_changes(fixture: &Fixture, newer: &str) -> String {
    let initial = fixture.sha("Initial commit.");
    format!(
        "{newer}- Add the parser. ([#2]({REPOSITORY}/pull/2))\n- Initial commit. ([{}]({REPOSITORY}/commit/{initial}))\n",
        &initial[..7]
    )
}

/// The Git mode of the release document at `revision`.
fn mode(fixture: &Fixture, revision: &str) -> String {
    let entry = fixture.git(&["ls-tree", revision, "--", "releases.md"]);
    entry.split(' ').next().unwrap().to_owned()
}

/// The notes of the first release of [`unreleased_project`].
fn first_notes(fixture: &Fixture) -> String {
    format!(
        "**Breaking changes**\n\n- `parse` changed before any release. ([#2]({REPOSITORY}/pull/2))\n\n**Changes**\n\n{}",
        first_changes(fixture, "")
    )
}

#[test]
fn the_first_release_is_previewed_without_a_document() {
    let (fixture, _) = unreleased_project();
    assert_eq!(
        fixture.call("releases:notes", &["Unreleased"]).unwrap(),
        first_notes(&fixture)
    );
    let error = fixture.call("releases:notes", &["v0.1.0"]).unwrap_err();
    assert!(error.to_string().contains("releases.md: "), "{error}");
}

#[test]
fn a_first_release_creates_the_missing_document() {
    let (fixture, _) = unreleased_project();
    fixture.call("releases:update", &["v0.1.0"]).unwrap();
    assert_eq!(
        fixture.releases(),
        format!("## v0.1.0\n\n{}", first_notes(&fixture))
    );
    // The document has the permissions of a file created in the usual way.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(fixture.root().join("probe"), "").unwrap();
        let permissions = |path: &str| {
            fs::metadata(fixture.root().join(path))
                .unwrap()
                .permissions()
                .mode()
        };
        assert_eq!(permissions("releases.md"), permissions("probe"));
    }
}

/// [`unreleased_project`] with a release commit that creates the document
/// holding its first release's notes, written without `releases:update`.
fn released_project() -> (Fixture, String, String) {
    let (fixture, base) = unreleased_project();
    let notes = format!("## v0.1.0\n\n{}", first_notes(&fixture));
    let release = fixture.commit(
        &[("releases.md", &notes)],
        "Bump minor version.\n\nRelease: v0.1.0",
    );
    assert_eq!(mode(&fixture, &release), "100644");
    (fixture, base, release)
}

#[test]
fn a_first_release_commit_verifies_against_no_document() {
    let (fixture, _, _) = released_project();
    assert_eq!(
        fixture.call("releases:verify", &["v0.1.0"]).unwrap(),
        serde_json::json!({"version": "v0.1.0", "commits": 2})
    );
}

#[test]
fn a_first_release_commit_may_create_the_document() {
    let (fixture, base, _) = released_project();
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );

    // A release commit that creates it in another mode, or with other notes, is
    // not a release.
    fixture.git(&["switch", "--quiet", "--create", "executable", &base]);
    fixture.call("releases:update", &["v0.1.0"]).unwrap();
    fixture.git(&["add", "--chmod=+x", "releases.md"]);
    fixture.git(&[
        "commit",
        "--quiet",
        "--message",
        "Bump minor version.\n\nRelease: v0.1.0",
    ]);
    let executable = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["switch", "--quiet", "--force", "--create", "by-hand", &base]);
    let by_hand = fixture.commit(
        &[("releases.md", "## v0.1.0\n\n- By hand.\n")],
        "Bump minor version.\n\nRelease: v0.1.0",
    );
    for (sha, reason) in [
        (executable, "but it gives releases.md the mode 100755"),
        (
            by_hand,
            "but releases.md differs from what `releases:update v0.1.0` writes",
        ),
    ] {
        let error = fixture
            .call("releases:check", &[&base, "--head", &sha])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(&format!("{} adds `## v0.1.0`, {reason}", &sha[..12])),
            "{error}"
        );
    }
}

#[test]
fn an_update_reports_a_document_it_cannot_create() {
    let (fixture, _) = unreleased_project();
    let error = fixture
        .call(
            "releases:update",
            &["v0.1.0", "--path", "missing/releases.md"],
        )
        .unwrap_err();
    assert!(!fixture.root().join("missing").exists(), "{error}");
    // A dangling symlink is an error, and stays as it is.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("elsewhere.md", fixture.root().join("releases.md")).unwrap();
        assert!(fixture.call("releases:update", &["v0.1.0"]).is_err());
        let link = fs::symlink_metadata(fixture.root().join("releases.md")).unwrap();
        assert!(link.file_type().is_symlink());
    }
}

#[test]
fn a_pull_request_can_create_the_document_with_only_a_curated_unreleased_section() {
    let (fixture, base) = unreleased_project();
    let body = "**Breaking changes**\n\n- None, as nothing was released.\n\n**Changes**\n\n- The first release.\n";
    let curation = format!("## Unreleased\n\n{body}");
    fixture.commit(
        &[("releases.md", &curation)],
        "Curate the first release. (#3)",
    );
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": true, "release": false})
    );

    // The release keeps the curated list in place of the paragraphs before it.
    fixture.release("v0.1.0");
    assert_eq!(
        fixture.releases(),
        format!(
            "## v0.1.0\n\n**Breaking changes**\n\n- None, as nothing was released.\n\n**Changes**\n\n- The first release.\n{}",
            first_changes(
                &fixture,
                &format!("- Curate the first release. ([#3]({REPOSITORY}/pull/3))\n")
            )
        )
    );
    assert!(fixture.call("releases:verify", &["v0.1.0"]).is_ok());
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );

    // Anything more, a body of another shape, other line endings or another
    // mode is not a curation.
    let mut wrong = vec![
        "# Releases\n\n## Unreleased\n",
        "## Unreleased\n\nProse.\n",
        "## Unreleased\r\n\r\n- A.\r\n",
        "## Unreleased\n\n- A.\n\n## v0.0.1\n",
        "\n## Unreleased\n\n- A.\n",
        "executable",
    ];
    if cfg!(unix) {
        wrong.push("symlink");
    }
    for case in wrong {
        fixture.git(&["switch", "--quiet", "--force", "--create", "wrong", &base]);
        fixture.git(&["clean", "--quiet", "--force"]);
        match case {
            "executable" => {
                fixture.write("releases.md", &curation);
                fixture.git(&["add", "--chmod=+x", "releases.md"]);
            }
            #[cfg(unix)]
            "symlink" => {
                fixture.write("elsewhere.md", &curation);
                std::os::unix::fs::symlink("elsewhere.md", fixture.root().join("releases.md"))
                    .unwrap();
                fixture.git(&["add", "--all"]);
            }
            contents => {
                fixture.write("releases.md", contents);
                fixture.git(&["add", "--all"]);
            }
        }
        fixture.git(&["commit", "--quiet", "--message", "Add the notes. (#4)"]);
        let sha = fixture.git(&["rev-parse", "HEAD"]);
        let error = fixture.call("releases:check", &[&base]).unwrap_err();
        assert!(error.to_string().contains(&sha[..12]), "{case:?}: {error}");
        fixture.git(&["switch", "--quiet", "--force", "main"]);
        fixture.git(&["branch", "--quiet", "--delete", "--force", "wrong"]);
    }
    assert_eq!(mode(&fixture, "main"), "100644");
}

#[test]
fn a_document_is_created_only_where_none_was() {
    // Deleting a document and creating it again is refused at the deletion.
    let fixture = Fixture::new(RELEASES);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["rm", "--quiet", "releases.md"]);
    fixture.git(&["commit", "--quiet", "--message", "Remove the notes. (#7)"]);
    let deletion = fixture.git(&["rev-parse", "HEAD"]);
    let creation = fixture.commit(
        &[("releases.md", "## Unreleased\n")],
        "Create the notes. (#8)",
    );
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(
        error.to_string().contains(&deletion[..12]) && !error.to_string().contains(&creation[..12]),
        "{error}"
    );

    // So is a deletion made in a merge, which the change as a whole shows.
    fixture.git(&["switch", "--quiet", "--create", "side", &base]);
    fixture.commit(&[("src/side.rs", "// Side.\n")], "Add a side. (#9)");
    fixture.git(&["switch", "--quiet", "--create", "merged", &base]);
    fixture.git(&["merge", "--quiet", "--no-ff", "--no-commit", "side"]);
    fixture.git(&["rm", "--quiet", "releases.md"]);
    fixture.git(&["commit", "--quiet", "--no-edit"]);
    fixture.commit(
        &[("releases.md", "## Unreleased\n")],
        "Create the notes. (#8)",
    );
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(
        error.to_string().contains("but a merge changes more"),
        "{error}"
    );

    // So is a creation by a root commit, which has no parent to compare with,
    // merged in from an unrelated history, even with a `Release:` trailer.
    fixture.git(&["switch", "--quiet", "--orphan", "unrelated"]);
    let root = fixture.commit(
        &[("releases.md", "## Unreleased\n")],
        "Bump minor version.\n\nRelease: v0.2.0",
    );
    fixture.git(&["switch", "--quiet", "--force", "--create", "joined", &base]);
    fixture.git(&["rm", "--quiet", "releases.md"]);
    fixture.git(&["commit", "--quiet", "--message", "Remove the notes. (#7)"]);
    fixture.git(&[
        "merge",
        "--quiet",
        "--no-edit",
        "--allow-unrelated-histories",
        "unrelated",
    ]);
    let error = fixture.call("releases:check", &[&base]).unwrap_err();
    assert!(error.to_string().contains(&root[..12]), "{error}");

    // A creation, a curation and a release in one pull request pass.
    let (fixture, base) = unreleased_project();
    fixture.commit(
        &[("releases.md", "## Unreleased\n")],
        "Create the notes. (#3)",
    );
    fixture.commit(
        &[(
            "releases.md",
            "## Unreleased\n\n**Breaking changes**\n\n- None.\n",
        )],
        "Curate the notes. (#4)",
    );
    fixture.release("v0.1.0");
    assert!(
        fixture
            .releases()
            .starts_with("## v0.1.0\n\n**Breaking changes**\n\n- None.\n\n")
    );
    assert_eq!(
        fixture.call("releases:check", &[&base]).unwrap(),
        serde_json::json!({"changed": true, "curated": false, "release": true})
    );
}

#[test]
fn a_curation_of_an_empty_document_begins_with_its_heading() {
    let (fixture, _) = unreleased_project();
    let base = fixture.commit(&[("releases.md", "")], "Start the notes. (#3)");
    for (contents, curated) in [("\n## Unreleased\n", false), ("## Unreleased\n", true)] {
        fixture.git(&["reset", "--quiet", "--hard", &base]);
        fixture.commit(&[("releases.md", contents)], "Curate the notes. (#4)");
        assert_eq!(
            fixture.call("releases:check", &[&base]).is_ok(),
            curated,
            "{contents:?}"
        );
    }
}
