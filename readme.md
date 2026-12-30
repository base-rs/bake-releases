# `bake-releases`

Reusable releases.md tasks for Bake, which generate each version's release notes from Git history, inspired by Samuel Williams's [Ruby bake-releases](https://github.com/ioquatix/bake-releases) (MIT).

## Usage

The task functions are exported from the crate root and register beneath `releases`. Add the dependency to the private task binary and regenerate its links:

```sh
cargo bake --regenerate
cargo add --manifest-path bake/Cargo.toml bake-releases
cargo bake --regenerate
```

No per-task registration calls are needed. `#[bake::task]` functions in the library are collected by `Registry::discover()`.

```sh
cargo bake releases:notes Unreleased
cargo bake releases:update v0.1.0
cargo bake releases:notes v0.1.0 --path releases.md
```

This crate only manages the Markdown release document. Cargo publication and GitHub release creation are provided by [Bake Cargo](https://github.com/base-rs/bake-cargo).

## Generated release notes

Nobody edits the released sections of `releases.md` by hand. When a release is prepared, `releases:update vX.Y.Z` writes the version's section from Git history, so pull requests never conflict on the file:

- One line for each commit on the first-parent history since the previous release tag, newest first, holding its subject verbatim. With squash merges the subject is the pull request title, so write titles for users. A trailing `(#N)` becomes a link to the pull request, and a commit without one links to itself. Links are built from `--repository URL`, or else the manifest's `repository`; without either, subjects are kept as they are.
- A **Breaking changes** list at the top, from every paragraph of a commit body (the pull request description) that begins `Breaking:`, in any case, followed by a **Changes** lead-in. Say what breaks and how to migrate.
- Commits with a `Release:` trailer, which release commits made by `bake-cargo` before 0.15 carry, are skipped; a later release commit is outside the range once its tag names it. So are commits that touch only `.github/`, `.agents/` or the private `bake/` task package. List more paths, relative to the repository root, in `[workspace.metadata.bake.release] notes-exclude`, or pass `--exclude PATH` or `--scope PATHSPEC`.
- The previous release is the highest tag reachable from `HEAD` that is the manifest's `tag-prefix` (`v` by default) followed by a semantic version below the new one. Override it with `--since REV`. Without either, the whole history counts.
  - **`notes-since`:** in the same `[workspace.metadata.bake.release]` or `[package.metadata.bake.release]` table, with the workspace's value winning when both set it, as for `tag-prefix`. It names a commit, which must be in the history the notes end at, and the notes start after the later of that commit and the newest release tag after it. Tags on it or before it don't count as releases.
  - **A fork** whose repository keeps the history it was forked from sets `notes-since` to the full ID of the last commit before its own work. Its first release then doesn't list the commits it inherited, and tags it inherited don't count. After its first release, its own tags bound the notes, but it keeps `notes-since`, because removing it lets inherited tags bound the notes again.

The same history always gives byte-identical notes, already in the form `markdown:normalize` writes. An existing `## Unreleased` section is replaced, and its body is kept so notes written before the switch are not lost: whatever follows a **Breaking changes** lead-in there, up to a **Changes** one, comes first in the one **Breaking changes** list, before the generated breaking changes, and the rest of it comes first in the changes, before the generated lines. A kept entry and a generated one that describe the same change both appear. `update` fails when there are no commits to describe. A project with no `releases.md` yet counts it as empty: `releases:notes Unreleased` previews the first release, `releases:update` creates the file with that release's section, and `releases:verify` and `releases:check` compare a release commit that creates it with the notes generated from an empty document.

A pull request may curate the next version's breaking changes in `## Unreleased`, for example when several unreleased pull requests changed the same interface, or when a squash merge lost a description's `Breaking:` paragraphs. It may change that section's body, or add the section, `## Unreleased` on a line of its own, just before the first `##` heading, where the next release's section goes (or at the end without one), as after a release, and nothing else. Before the first release, with no `releases.md` yet, it may create the file, as a regular file with `\n` line endings, holding only that section and beginning with its heading, as a committed but empty file's curation must too, since a missing document counts as empty. The body has a fixed shape, so nothing in it can reach the generated items or other sections: an optional `**Breaking changes**` lead-in and one `-` bullet list, then an optional `**Changes**` lead-in, required after a breaking list, and one `-` bullet list, each item a single paragraph without raw HTML. When the kept body has a **Breaking changes** list, it replaces the `Breaking:` paragraphs of every commit in the release up to and including the curation: the newest commit on the first-parent history since the previous release tag whose `## Unreleased` body, line endings aside, differs from its first parent's, adding the section included. Paragraphs of later commits still follow the curated items, so a breaking change merged after the curation is not lost. Any change to the body moves that point, even one only to its changes. Without a curated list, or when no commit in the release changed the section, nothing is replaced. The **Changes** list is always generated from the subjects. `releases:pending` marks the commits whose paragraphs the list replaces with `"breaking_superseded": true`. Searching the history needs Git 2.31 or later.

```sh
cargo bake releases:notes Unreleased     # Preview the next section without writing it.
cargo bake releases:pending              # List the commits it describes; empty means nothing to release.
cargo bake releases:verify v0.2.0 --sha "$CANDIDATE"
cargo bake releases:check "$BASE"
```

`releases:verify` regenerates the section from the history of the candidate's first parent, which for a squash or merge candidate is the target branch, and fails unless it matches the committed `## vX.Y.Z` section. This catches hand edits and features merged after the release was prepared. `releases:check BASE` fails when `HEAD` (or `--head REV`) changes `releases.md` since its merge base with `BASE` other than by release commits or curations of `## Unreleased`: each commit making the change, merges aside, must be a release commit or, relative to its first parent, change only that section's body or add the section as above, keeping every other byte, the line endings and the mode, or create the document holding only the section as above, with a body of the curated shape, and, unless a release commit is among them, so must the change as a whole, which catches an edit made in a merge. A release commit adds exactly one version heading, the checked-out manifest's `tag-prefix` followed by a semantic version, such as `## v1.2.3`, above every such tag reachable from the commit's first parent that comes after any `notes-since` commit, and leaves `releases.md` byte for byte as `releases:update` writes it for that version from the history of that parent, with the manifest's options, keeping its mode or creating it as a regular file. A `Release:` trailer is optional, but one that names another version is refused, as is a commit that adds several version headings, and a trailer on a commit that adds none does not make it a release, so a trailer copied into a hand edit's message or a pull request description does not help. A commit refused as a release is told to prepare the release again rather than to revert a hand edit. The check does not read package versions, so a commit that adds the generated section for a version its manifests do not raise passes it; `bake-cargo`'s release detection publishes only a version the manifests raise, and requires its heading. Run it in pull request and merge queue CI, where `HEAD` may be GitHub's merge commit, and on pushes with the branch's tip before the push as `BASE`, which checks what the squash merge landed.

## Document format

Use unindented ATX headings such as `## v0.1.0`. The version argument matches the complete heading title exactly (including any v prefix). Optional closing heading markers are supported. Fenced code blocks can contain example headings. Setext headings, HTML blocks, and headings inside lists or block quotes are outside this release-document format.

notes returns the body beneath the selected heading until the next heading of the same or a higher level. Nested sections, whitespace, line endings, and other Markdown bytes are preserved. Missing and duplicate headings are errors.

update inserts the new section before the first `##` heading, or at the end. It rejects an existing release heading, duplicate Unreleased sections, and invalid multiline titles. The rest of the file is preserved, and the new section uses the file's line endings. A temporary file in the same directory is written and synchronized before replacing the original, preserving file permissions; a missing document is created with the permissions of any new file, but a dangling symlink is an error. Existing symlinks are followed. As with other file editors, concurrent external edits are not merged and replacing a file changes its identity for hard links.

These tasks do not modify Cargo versions, commit, tag, or publish releases. The pure `extract_notes`, `render_section` and `insert_notes` functions, with `Notes` and `Commit`, are also available for direct library use. `update_document`, which only renames `## Unreleased`, is deprecated.

## Releasing

Prepare a release with `cargo bake cargo:release:patch` (or `minor`, `major`, or `bump --version X.Y.Z`) from a clean checkout of `main`; it bumps the version, commits, validates the candidate, and opens the pull request. Merging the pull request releases it: GitHub Actions publishes the packages, tags the commit, and creates the matching GitHub Release from `releases.md`. Follow the shared [Releasing skill](https://github.com/base-rs/base-project/blob/main/context/releasing.md) for the standard process.

## Releases

<!-- bake-readme:releases:start -->

See [releases.md](releases.md) for the full release history.

### v0.3.15

- Recognize a release commit by the one version heading it adds to `releases.md`, so that `releases:check` accepts a release with no `Release:` trailer. ([#52](https://github.com/base-rs/bake-releases/pull/52))

### v0.3.14

- Count a missing releases.md as empty, so that a project's first release, or a curation of its notes before it, can create the file. ([#50](https://github.com/base-rs/bake-releases/pull/50))
- Update serde to 1.0.230 in the lockfile, since 1.0.229 was yanked. ([#49](https://github.com/base-rs/bake-releases/pull/49))

### v0.3.13

- Let a pull request curate the next release's breaking changes in `## Unreleased`, whose list replaces the `Breaking:` paragraphs of the commits up to the curation. ([#47](https://github.com/base-rs/bake-releases/pull/47))
- Update bake to 0.30 and bake-cargo to 0.14. ([#46](https://github.com/base-rs/bake-releases/pull/46))
- Update the task tooling to bake 0.25, bake-cargo 0.13.1, and base-project 0.1.16. ([#45](https://github.com/base-rs/bake-releases/pull/45))
- Run tasks with bake::main(), which reports errors through base-console. ([#44](https://github.com/base-rs/bake-releases/pull/44))
- Let the private task package accept newer Bake tooling. ([#43](https://github.com/base-rs/bake-releases/pull/43))
- Say what counts as a breaking change in the release notes guide, with an example. ([#41](https://github.com/base-rs/bake-releases/pull/41))

<!-- bake-readme:releases:end -->

## See Also

- [`bake`](https://github.com/base-rs/bake).

- [`bake-cargo`](https://github.com/base-rs/bake-cargo).

## Contributing

Please open an issue or pull request on [GitHub](https://github.com/base-rs/bake-releases).

### Agent Context

Run `cargo bake agent:context:install` to install shared context and skills. Read `.agents/context/index.md` to find relevant guides, follow `agents.md` if present, and apply skills under `.agents/skills/`. The installer preserves repository-owned `agents.md`; it does not create or regenerate that file.

[Agent Context guide]: https://github.com/base-rs/bake-agent-context/blob/main/context/agent-context.md
