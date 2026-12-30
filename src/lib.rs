// Released under the MIT License.
// Copyright, 2026, by Samuel Williams.

//! Reusable release-document tasks, inspired by Samuel Williams's Ruby
//! `bake-releases`: <https://github.com/ioquatix/bake-releases> (MIT).
//! This implementation preserves Markdown bytes rather than re-rendering them,
//! and generates each version's notes from the squash-merged commits since the
//! previous release tag, so nobody edits `releases.md` by hand.
mod document;
mod history;
mod project;

#[allow(deprecated)]
pub use document::update_document;
pub use document::{Commit, Notes, extract_notes, insert_notes, render_section};

use bake::{Context, Error, Result, Value};
use history::Version;
use project::Project;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::fs::{File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn persist_file(temporary: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    temporary
        .persist(path)
        .map(|_| ())
        .map_err(|error| Error::from(error.error))
}

trait UpdateIo {
    fn create_temporary(
        &mut self,
        directory: &Path,
        exists: bool,
    ) -> io::Result<tempfile::NamedTempFile>;
    fn write(&mut self, file: &mut File, contents: &[u8]) -> io::Result<()>;
    fn permissions(&mut self, path: &Path) -> io::Result<Permissions>;
    fn set_permissions(&mut self, file: &File, permissions: Permissions) -> io::Result<()>;
    fn sync_all(&mut self, file: &File) -> io::Result<()>;
    fn persist(&mut self, temporary: tempfile::NamedTempFile, path: &Path) -> Result<()>;
}

struct SystemUpdateIo;

impl UpdateIo for SystemUpdateIo {
    fn create_temporary(
        &mut self,
        directory: &Path,
        exists: bool,
    ) -> io::Result<tempfile::NamedTempFile> {
        let mut builder = tempfile::Builder::new();
        // A document the update creates has the permissions of any new file,
        // not those of a temporary one, which only its owner may read; one
        // that replaces a document takes that document's permissions.
        #[cfg(unix)]
        if !exists {
            builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        }
        #[cfg(not(unix))]
        let _ = exists;
        builder.tempfile_in(directory)
    }

    fn write(&mut self, file: &mut File, contents: &[u8]) -> io::Result<()> {
        file.write_all(contents)
    }

    fn permissions(&mut self, path: &Path) -> io::Result<Permissions> {
        fs::metadata(path).map(|metadata| metadata.permissions())
    }

    fn set_permissions(&mut self, file: &File, permissions: Permissions) -> io::Result<()> {
        file.set_permissions(permissions)
    }

    fn sync_all(&mut self, file: &File) -> io::Result<()> {
        file.sync_all()
    }

    fn persist(&mut self, temporary: tempfile::NamedTempFile, path: &Path) -> Result<()> {
        persist_file(temporary, path)
    }
}

/// Write `updated` to `path` through a synchronized temporary file in
/// `directory`, keeping the permissions of the file it replaces when it
/// `exists`.
fn update_file_with(
    directory: &Path,
    path: &Path,
    updated: &str,
    exists: bool,
    operations: &mut impl UpdateIo,
) -> Result<()> {
    let mut temporary = operations.create_temporary(directory, exists)?;
    operations.write(temporary.as_file_mut(), updated.as_bytes())?;
    if exists {
        let permissions = operations.permissions(path)?;
        operations.set_permissions(temporary.as_file(), permissions)?;
    }
    operations.sync_all(temporary.as_file())?;
    operations.persist(temporary, path)?;
    Ok(())
}

/// The options shared by the tasks that generate notes from Git history.
#[derive(Default)]
struct Options {
    since: Option<String>,
    scope: Vec<String>,
    exclude: Vec<String>,
    repository: Option<String>,
}

/// The commits in a release range and the notes generated from them.
struct Generated {
    since: Option<String>,
    commits: Vec<Commit>,
    /// The commits whose `Breaking:` paragraphs the curated list replaces.
    superseded: HashSet<String>,
    notes: Notes,
}

/// Generate the notes for the first-parent history of `until` since the previous
/// release tag, which must be below `version` when the version is semantic.
///
/// When the `## Unreleased` section of `document`, the release document at
/// `path` as of `until`, has a curated **Breaking changes** list, that list
/// replaces the `Breaking:` paragraphs of every commit in the range up to and
/// including the newest one that changed the section's body, which
/// [`history::superseded`] finds; paragraphs of later commits still follow it.
fn generate(
    context: &Context,
    version: Option<&str>,
    until: &str,
    options: Options,
    document: &str,
    path: &str,
) -> Result<Generated> {
    let project = Project::read(context.root())?;
    let since = match options.since {
        Some(since) => Some(since),
        None => {
            let below = version
                .and_then(|version| version.strip_prefix(&project.tag_prefix))
                .and_then(Version::parse);
            // The notes start after the later of the boundary and the newest
            // release tag after it.
            let boundary = project.notes_since.as_deref();
            if let Some(boundary) = boundary {
                history::require_ancestor(context, boundary, until)?;
            }
            history::previous_tag(
                context,
                &project.tag_prefix,
                until,
                below.as_ref(),
                boundary,
            )?
            .or_else(|| boundary.map(str::to_owned))
        }
    };
    let mut excluded = project.notes_exclude;
    excluded.extend(options.exclude);
    let pathspec = history::pathspec(&options.scope, &excluded);
    let range = history::range(context, since.as_deref(), until)?;
    let commits = history::commits(context, &range, &pathspec)?;
    let kept = extract_notes(document, "Unreleased").unwrap_or_default();
    let superseded: HashSet<String> = if document::has_breaking_changes(kept) {
        history::superseded(context, &range, until, path)?
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    let repository = options.repository.or(project.repository);
    let notes = Notes::superseding(&commits, repository.as_deref(), |commit| {
        superseded.contains(&commit.sha)
    });
    Ok(Generated {
        since,
        commits,
        superseded,
        notes,
    })
}

impl Generated {
    fn require_commits(self) -> Result<Self> {
        if self.commits.is_empty() {
            let since = self.since.as_deref().unwrap_or("the start of history");
            return Err(Error::new(format!(
                "no commits in the release scope since {since}; there is nothing to release"
            )));
        }
        Ok(self)
    }
}

/// The path of the release document for Git: relative to the project root,
/// where an absolute path inside it is made relative.
fn history_path(context: &Context, path: &Path) -> String {
    let path = path.strip_prefix(context.root()).unwrap_or(path);
    path.to_string_lossy().into_owned()
}

fn read_document(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| Error::new(format!("{}: {error}", path.display())))
}

/// Whether nothing is at `path`, not even a dangling symlink: a project
/// creates its release document at its first release, so until then it counts
/// as empty.
fn is_missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Extract the Markdown body beneath an exact release heading. `Unreleased`
/// previews the next version's notes, generated from Git history, without
/// writing anything; a missing document counts as empty for it.
#[bake::task]
#[allow(clippy::too_many_arguments)]
pub fn notes(
    context: &mut Context,
    version: String,
    #[bake(
        default = "releases.md",
        help = "Release document relative to the project root."
    )]
    path: PathBuf,
    #[bake(
        help = "Revision of the previous release; by default, the newest earlier release tag, or else the manifest's `notes-since`."
    )]
    since: Option<String>,
    #[bake(help = "Git pathspec of the commits that count; by default, the whole repository.")]
    scope: Vec<String>,
    #[bake(help = "Path, relative to the repository root, whose commits do not count.")]
    exclude: Vec<String>,
    #[bake(help = "Repository URL for links; by default, the manifest's `repository`.")]
    repository: Option<String>,
) -> Result<String> {
    if version == "Unreleased" {
        let document = context.root().join(&path);
        let document = if is_missing(&document) {
            String::new()
        } else {
            read_document(&document)?
        };
        let options = Options {
            since,
            scope,
            exclude,
            repository,
        };
        let path = history_path(context, &path);
        let generated = generate(context, None, "HEAD", options, &document, &path)?;
        let kept = extract_notes(&document, "Unreleased").unwrap_or_default();
        return Ok(generated.notes.render(kept));
    }
    let document = read_document(&context.root().join(&path))?;
    Ok(extract_notes(&document, &version)?.to_owned())
}

/// Write the `## VERSION` section, generated from the commits since the previous
/// release tag, keeping the body of any `## Unreleased` section. A missing
/// document counts as empty, so a project's first release creates it.
#[bake::task]
#[allow(clippy::too_many_arguments)]
pub fn update(
    context: &mut Context,
    version: String,
    #[bake(default = "releases.md")] path: PathBuf,
    #[bake(
        help = "Revision of the previous release; by default, the newest earlier release tag, or else the manifest's `notes-since`."
    )]
    since: Option<String>,
    #[bake(help = "Git pathspec of the commits that count; by default, the whole repository.")]
    scope: Vec<String>,
    #[bake(help = "Path, relative to the repository root, whose commits do not count.")]
    exclude: Vec<String>,
    #[bake(help = "Repository URL for links; by default, the manifest's `repository`.")]
    repository: Option<String>,
) -> Result<()> {
    let relative = history_path(context, &path);
    let path = context.root().join(path);
    let exists = !is_missing(&path);
    let (path, document) = if exists {
        let path = path.canonicalize()?;
        let document = fs::read_to_string(&path)?;
        (path, document)
    } else {
        (path, String::new())
    };
    let options = Options {
        since,
        scope,
        exclude,
        repository,
    };
    let generated = generate(
        context,
        Some(&version),
        "HEAD",
        options,
        &document,
        &relative,
    )?
    .require_commits()?;
    let updated = insert_notes(&document, &version, &generated.notes)?;
    let directory = path.parent().unwrap_or(path.as_path());
    update_file_with(directory, &path, &updated, exists, &mut SystemUpdateIo)
}

/// List the commits that the next release's notes would describe, newest first.
/// An empty list means there is nothing to release. A commit whose `Breaking:`
/// paragraphs the curated **Breaking changes** list in the `## Unreleased`
/// section of `releases.md` replaces is marked `breaking_superseded`.
#[bake::task]
pub fn pending(
    context: &mut Context,
    #[bake(
        help = "Revision of the previous release; by default, the newest release tag, or else the manifest's `notes-since`."
    )]
    since: Option<String>,
    #[bake(help = "Git pathspec of the commits that count; by default, the whole repository.")]
    scope: Vec<String>,
    #[bake(help = "Path, relative to the repository root, whose commits do not count.")]
    exclude: Vec<String>,
) -> Result<Value> {
    let options = Options {
        since,
        scope,
        exclude,
        repository: None,
    };
    let path = "releases.md";
    let document = fs::read_to_string(context.root().join(path)).unwrap_or_default();
    let generated = generate(context, None, "HEAD", options, &document, path)?;
    let commits: Vec<BTreeMap<&str, Value>> = generated
        .commits
        .iter()
        .map(|commit| {
            let mut entry = BTreeMap::from([
                ("sha", Value::from(commit.sha.as_str())),
                ("subject", Value::from(commit.subject.as_str())),
            ]);
            if generated.superseded.contains(&commit.sha) {
                entry.insert("breaking_superseded", Value::from(true));
            }
            entry
        })
        .collect();
    bake::value(commits)
}

fn first_difference(expected: &str, committed: &str) -> String {
    let (mut expected, mut committed) = (expected.lines(), committed.lines());
    let mut line = 1;
    loop {
        match (expected.next(), committed.next()) {
            (left, right) if left == right => line += 1,
            (left, right) => {
                return format!(
                    "line {line} should be {:?} but is {:?}",
                    left.unwrap_or_default(),
                    right.unwrap_or_default()
                );
            }
        }
    }
}

/// Check that the `## VERSION` section committed in `sha` is the one generated
/// from the history of its first parent, which for a merge candidate is the
/// target branch. A document missing from the parent counts as empty, as at a
/// project's first release.
#[bake::task]
#[allow(clippy::too_many_arguments)]
pub fn verify(
    context: &mut Context,
    version: String,
    #[bake(default = "HEAD", help = "The release commit or merge candidate.")] sha: String,
    #[bake(default = "releases.md")] path: PathBuf,
    #[bake(
        help = "Revision of the previous release; by default, the newest earlier release tag, or else the manifest's `notes-since`."
    )]
    since: Option<String>,
    #[bake(help = "Git pathspec of the commits that count; by default, the whole repository.")]
    scope: Vec<String>,
    #[bake(help = "Path, relative to the repository root, whose commits do not count.")]
    exclude: Vec<String>,
    #[bake(help = "Repository URL for links; by default, the manifest's `repository`.")]
    repository: Option<String>,
) -> Result<Value> {
    let path = history_path(context, &path);
    let sha = history::resolve(context, &sha)?;
    let parent = history::resolve(context, &format!("{sha}^1"))?;
    let options = Options {
        since,
        scope,
        exclude,
        repository,
    };
    let document = history::file_or_empty_at(context, &parent, &path)?;
    let generated =
        generate(context, Some(&version), &parent, options, &document, &path)?.require_commits()?;
    let regenerated = insert_notes(&document, &version, &generated.notes)?;
    let committed = history::file_at(context, &sha, &path)?;
    let expected = extract_notes(&regenerated, &version)
        .unwrap_or_default()
        .trim();
    let committed = extract_notes(&committed, &version)?.trim();
    if !expected.lines().eq(committed.lines()) {
        return Err(Error::new(format!(
            "the {version} section of {path} differs from the notes generated from the history of {parent}: {}; prepare the release again from the current branch",
            first_difference(expected, committed)
        )));
    }
    bake::value(BTreeMap::from([
        ("version", Value::from(version)),
        ("commits", Value::from(generated.commits.len())),
    ]))
}

/// Why the release document `path` in `after`, which adds the `## VERSION` heading for `version`, is not exactly what `releases:update VERSION`, with the options the release hook uses, writes from the history of `before`, the commit's first parent, byte for byte, keeping the document's mode or creating it as a regular file when the parent has none, or `None` when it is. A hand edit that adds the heading, or copies a trailer, is not.
fn generation_mismatch(
    context: &Context,
    version: &str,
    path: &str,
    before: &Entry,
    after: &Entry,
) -> Option<String> {
    let parent = &before.revision;
    let Some(committed) = after.text(context, path) else {
        return Some(format!("{path} is not valid UTF-8"));
    };
    let expected = history::file_or_empty_at(context, parent, path).and_then(|document| {
        let options = Options::default();
        let generated = generate(context, Some(version), parent, options, &document, path)?;
        insert_notes(&document, version, &generated.require_commits()?.notes)
    });
    match expected {
        Err(error) => Some(format!(
            "the notes for {version} cannot be generated from the history of its first parent: {error}"
        )),
        Ok(expected) if expected != committed => {
            let difference = if expected.lines().eq(committed.lines()) {
                "its line endings or final newline differ".to_owned()
            } else {
                first_difference(&expected, &committed)
            };
            Some(format!(
                "{path} differs from what `releases:update {version}` writes from the history of its first parent: {difference}"
            ))
        }
        Ok(_) if !keeps_mode(before.mode(), after.mode()) => Some(format!(
            "it gives {path} the mode {}, where a release keeps the document's mode, or creates it as a regular file",
            after.mode()
        )),
        Ok(_) => None,
    }
}

/// How `releases:check` judges a commit that changes the release document by more than a curation.
enum Judgement {
    /// A release commit.
    Release,
    /// A hand edit that does not look like a release: it adds no `##` version heading and has no `Release:` trailer.
    Edit,
    /// A commit that looks like a release, by a version heading it adds or its trailer, but is not one, for the reason given.
    Refused(String),
}

/// Judge the commit `after`, abbreviated `short`, whose first parent is `before` and whose `Release:` trailers are `trailer`, one a line, empty when it has none.
///
/// It is a release commit when it adds exactly one `##` version heading, the checked-out manifest's tag prefix followed by a semantic version above every such tag reachable from its first parent that comes after any `notes-since` commit, any trailer names the same version, and it writes exactly the notes `releases:update` generates for that version from its first parent's history, keeping the document's mode or creating it as a regular file. Other headings it adds are judged by that comparison. A commit that adds no version heading is a hand edit, and is refused as a release when it has a trailer. Package versions are not read here, so a commit that adds the generated section for a version its manifests do not raise is a release commit to this check; `bake-cargo` publishes only a version the manifests raise, and requires its heading.
fn judge(
    context: &Context,
    short: &str,
    trailer: &str,
    path: &str,
    before: &Entry,
    after: &Entry,
) -> Result<Judgement> {
    let parent = &before.revision;
    let text = |entry: &Entry| history::file_at(context, &entry.revision, path).unwrap_or_default();
    let added = document::added_headings(&text(before), &text(after));
    let trailers: Vec<&str> = trailer.lines().map(str::trim).collect();
    if added.is_empty() && trailers.is_empty() {
        return Ok(Judgement::Edit);
    }
    let project = Project::read(context.root()).map_err(|error| {
        Error::new(format!(
            "releases:check reads the tag prefix from the checked-out manifest to judge {short}, which adds a `##` heading or has a `Release:` trailer: {error}"
        ))
    })?;
    let prefix = project.tag_prefix;
    let form = if prefix.is_empty() {
        "a semantic version".to_owned()
    } else {
        format!("`{prefix}` followed by a semantic version")
    };
    let parse = |title: &str| title.strip_prefix(&prefix).and_then(Version::parse);
    let versions: Vec<(&str, Version)> = added
        .iter()
        .filter_map(|title| Some((title.as_str(), parse(title)?)))
        .collect();
    let refuse = |reason: String| Ok(Judgement::Refused(reason));
    let (heading, version) = match versions.as_slice() {
        [] if trailers.is_empty() => return Ok(Judgement::Edit),
        [] => {
            return refuse(format!(
                "{short} has a `Release:` trailer naming {}, but adds no release heading, {form}",
                trailers.join(", ")
            ));
        }
        [(heading, version)] => (*heading, version),
        several => {
            let headings: Vec<String> = several
                .iter()
                .map(|(heading, _)| format!("`## {heading}`"))
                .collect();
            return refuse(format!(
                "{short} adds {} release headings, {}, where a release adds one",
                several.len(),
                headings.join(", ")
            ));
        }
    };
    let wrong: Vec<&str> = trailers
        .iter()
        .copied()
        .filter(|trailer| *trailer != heading)
        .collect();
    if !wrong.is_empty() {
        return refuse(format!(
            "{short} has a `Release:` trailer naming {}, but adds the `## {heading}` heading",
            wrong.join(", ")
        ));
    }
    let tag = history::previous_tag(
        context,
        &prefix,
        parent,
        None,
        project.notes_since.as_deref(),
    )
    .ok()
    .flatten()
    .filter(|tag| parse(tag).is_some_and(|tagged| tagged >= *version));
    if let Some(tag) = tag {
        return refuse(format!(
            "{short} adds `## {heading}`, which is not above the {tag} tag"
        ));
    }
    Ok(
        match generation_mismatch(context, heading, path, before, after) {
            None => Judgement::Release,
            Some(reason) => {
                Judgement::Refused(format!("{short} adds `## {heading}`, but {reason}"))
            }
        },
    )
}

/// The release document's tree entry in a revision, read once for each
/// revision `check` compares.
struct Entry {
    revision: String,
    /// As [`history::entry_at`] gives it: empty when the document does not
    /// exist in the revision.
    entry: String,
}

impl Entry {
    /// `None` when the revision cannot be read.
    fn read(context: &Context, revision: String, path: &str) -> Option<Self> {
        let entry = history::entry_at(context, &revision, path)?;
        Some(Self { revision, entry })
    }

    fn mode(&self) -> &str {
        history::mode(&self.entry)
    }

    /// The document's text, empty when it does not exist, and `None` when it
    /// cannot be read as UTF-8 text.
    fn text(&self, context: &Context, path: &str) -> Option<String> {
        match self.entry.as_str() {
            "" => Some(String::new()),
            _ => history::document_at(context, &self.revision, path),
        }
    }
}

/// Whether the change from `before` to `after` is a curation: it keeps the
/// document's mode, or creates it as a regular file, and changes only its
/// `## Unreleased` section as [`curates_unreleased`] allows. A revision that
/// cannot be read is never one.
fn curates(context: &Context, path: &str, before: &Option<Entry>, after: &Option<Entry>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => {
            keeps_mode(before.mode(), after.mode())
                && curates_unreleased(&before.text(context, path), &after.text(context, path))
        }
        _ => false,
    }
}

/// Whether a change from a document of mode `before` to one of mode `after`,
/// each empty when there is no document, keeps its mode or creates it as a
/// regular file, as a release or a curation may.
fn keeps_mode(before: &str, after: &str) -> bool {
    before == after || before.is_empty() && after == history::REGULAR_FILE
}

/// Whether the document `after` differs from `before` only in the body of its
/// one `## Unreleased` section, as a pull request may change it to curate it,
/// where a missing document is empty. An unreadable one, or one that is not
/// UTF-8, is never a curation.
fn curates_unreleased(before: &Option<String>, after: &Option<String>) -> bool {
    matches!((before, after), (Some(before), Some(after)) if document::changes_only_unreleased(before, after))
}

/// Fail when `head` changes the release document since its merge base with
/// `base` in any way but a release commit or a curation of its
/// `## Unreleased` section, since release notes are generated from Git history.
/// Every commit that changes the document, merges aside, must be a release
/// commit or, relative to its first parent, change only that section's body or
/// add the section where a release would go, keeping the document's other
/// bytes, line endings and mode, with a body of the curated shape: optional
/// `**Breaking changes**` and `**Changes**` lead-ins, each followed by one
/// `-` bullet list of single-paragraph items without raw HTML. A missing
/// document counts as empty, so a release commit may create it, and so may a
/// curation, as a regular file holding only the `## Unreleased` section,
/// beginning with its heading, with `\n` line endings. Unless a release
/// commit is among them, the change as a whole must be such a curation too,
/// which catches an edit made in a merge. A release commit adds exactly one version heading, above the reachable release tags, and leaves the document exactly as the notes generated for that version from its first parent's history write it. A `Release:` trailer is optional, but one that names another version is refused, as is a commit that adds several version headings, and a trailer on a commit that adds none does not make it a release. `head` may be GitHub's pull request or merge queue merge commit, or the new tip of a branch after a push, with `base` the tip before it.
#[bake::task]
pub fn check(
    context: &mut Context,
    #[bake(
        help = "The base revision: the pull request's or merge queue's base, or the branch's tip before a push; empty or all zeros checks nothing."
    )]
    base: String,
    #[bake(default = "HEAD")] head: String,
    #[bake(default = "releases.md")] path: PathBuf,
) -> Result<Value> {
    if base.is_empty() || base.bytes().all(|byte| byte == b'0') {
        return bake::value(BTreeMap::from([
            ("changed", false),
            ("curated", false),
            ("release", false),
        ]));
    }
    let path = history_path(context, &path);
    let base = history::resolve(context, &base)?;
    let head = history::resolve(context, &head)?;
    let merge_base = history::merge_base(context, &base, &head)?;
    let editors = history::editors(context, &base, &head, &path)?;
    let entry = |revision: &str| Entry::read(context, revision.to_owned(), &path);
    let (start, end) = (entry(&merge_base), entry(&head));
    let changed = start.as_ref().map(|start| &start.entry) != end.as_ref().map(|end| &end.entry);
    let (mut releases, mut edits, mut refusals) = (0, Vec::new(), Vec::new());
    for (sha, trailer) in &editors {
        let (before, after) = (entry(&format!("{sha}^1")), entry(sha));
        if curates(context, &path, &before, &after) {
            continue;
        }
        let short = sha.get(..12).unwrap_or(sha);
        // A revision that cannot be read is judged a hand edit.
        let judgement = before
            .as_ref()
            .zip(after.as_ref())
            .map(|(before, after)| judge(context, short, trailer, &path, before, after))
            .transpose()?
            .unwrap_or(Judgement::Edit);
        match judgement {
            Judgement::Release => releases += 1,
            Judgement::Edit => edits.push(short),
            Judgement::Refused(reason) => refusals.push(reason),
        }
    }
    let confined = || releases > 0 || curates(context, &path, &start, &end);
    if changed && (!edits.is_empty() || !refusals.is_empty() || !confined()) {
        let mut problems = Vec::new();
        if !refusals.is_empty() {
            problems.push(format!(
                "{path} is generated from Git history, and beyond its `## Unreleased` section only a release commit may change it: one that adds a single version heading, the manifest's tag prefix followed by a semantic version above every such tag reachable from its first parent that comes after any `notes-since` commit, leaves the document byte for byte as `releases:update VERSION` writes it from the history of that parent, keeping its mode or creating it as a regular file, and has no `Release:` trailer naming another version; {}. Prepare the release with the release task from the current branch rather than writing or editing its notes",
                refusals.join("; ")
            ));
        }
        if !edits.is_empty() || refusals.is_empty() {
            let commits = if edits.is_empty() {
                "a merge".to_owned()
            } else {
                edits.join(", ")
            };
            problems.push(format!(
                "{path} is generated from Git history when a release is prepared, so a pull request may change it only by adding a `## Unreleased` section just before the first `##` heading, or creating the file holding only that section, as a regular file with `\\n` line endings that begins with its heading, or changing that section's body, keeping every other byte and the line endings, with a body of an optional `**Breaking changes**` lead-in and one `-` bullet list, then an optional `**Changes**` lead-in and one `-` bullet list, each item one paragraph without raw HTML, but {commits} changes more: revert that change, write the release note as the pull request title, and describe any breaking change in a `Breaking:` paragraph of the description"
            ));
        }
        return Err(Error::new(problems.join(". ")));
    }
    bake::value(BTreeMap::from([
        ("changed", changed),
        ("curated", changed && releases == 0),
        ("release", changed && releases > 0),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_file_reports_a_missing_destination_directory() {
        let directory = tempfile::tempdir().unwrap();
        let temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        let destination = directory.path().join("missing/releases.md");

        assert!(persist_file(temporary, &destination).is_err());
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum UpdateOperation {
        CreateTemporary,
        Write,
        Permissions,
        SetPermissions,
        Sync,
        Persist,
    }

    struct FailingUpdateIo {
        fail_at: Option<UpdateOperation>,
        system: SystemUpdateIo,
    }

    impl FailingUpdateIo {
        fn new(fail_at: Option<UpdateOperation>) -> Self {
            Self {
                fail_at,
                system: SystemUpdateIo,
            }
        }

        fn fail_if(&self, operation: UpdateOperation) -> io::Result<()> {
            if self.fail_at == Some(operation) {
                Err(io::Error::other("simulated update failure"))
            } else {
                Ok(())
            }
        }
    }

    impl UpdateIo for FailingUpdateIo {
        fn create_temporary(
            &mut self,
            directory: &Path,
            exists: bool,
        ) -> io::Result<tempfile::NamedTempFile> {
            self.fail_if(UpdateOperation::CreateTemporary)?;
            self.system.create_temporary(directory, exists)
        }

        fn write(&mut self, file: &mut File, contents: &[u8]) -> io::Result<()> {
            self.fail_if(UpdateOperation::Write)?;
            self.system.write(file, contents)
        }

        fn permissions(&mut self, path: &Path) -> io::Result<Permissions> {
            self.fail_if(UpdateOperation::Permissions)?;
            self.system.permissions(path)
        }

        fn set_permissions(&mut self, file: &File, permissions: Permissions) -> io::Result<()> {
            self.fail_if(UpdateOperation::SetPermissions)?;
            self.system.set_permissions(file, permissions)
        }

        fn sync_all(&mut self, file: &File) -> io::Result<()> {
            self.fail_if(UpdateOperation::Sync)?;
            self.system.sync_all(file)
        }

        fn persist(&mut self, temporary: tempfile::NamedTempFile, path: &Path) -> Result<()> {
            self.fail_if(UpdateOperation::Persist)?;
            self.system.persist(temporary, path)
        }
    }

    #[test]
    fn update_file_failures_preserve_the_original_document() {
        for operation in [
            UpdateOperation::CreateTemporary,
            UpdateOperation::Write,
            UpdateOperation::Permissions,
            UpdateOperation::SetPermissions,
            UpdateOperation::Sync,
            UpdateOperation::Persist,
        ] {
            let directory = tempfile::tempdir().unwrap();
            let destination = directory.path().join("releases.md");
            fs::write(&destination, "## Unreleased\n").unwrap();
            let mut operations = FailingUpdateIo::new(Some(operation));

            assert!(
                update_file_with(
                    directory.path(),
                    &destination,
                    "## v1\n",
                    true,
                    &mut operations
                )
                .is_err()
            );
            assert_eq!(fs::read_to_string(destination).unwrap(), "## Unreleased\n");
        }
    }

    #[test]
    fn update_file_succeeds_when_all_operations_succeed() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("releases.md");
        fs::write(&destination, "## Unreleased\n").unwrap();
        let mut operations = FailingUpdateIo::new(None);

        update_file_with(
            directory.path(),
            &destination,
            "## v1\n",
            true,
            &mut operations,
        )
        .unwrap();

        assert_eq!(fs::read_to_string(destination).unwrap(), "## v1\n");
    }

    #[test]
    fn a_new_document_is_created_without_reading_permissions() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("releases.md");
        let mut operations = FailingUpdateIo::new(Some(UpdateOperation::Permissions));

        update_file_with(
            directory.path(),
            &destination,
            "## v1\n",
            false,
            &mut operations,
        )
        .unwrap();

        assert_eq!(fs::read_to_string(&destination).unwrap(), "## v1\n");
        // The same permissions as a file created in the usual way.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let probe = directory.path().join("probe");
            fs::File::create(&probe).unwrap();
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&destination), mode(&probe));
        }
    }
}
