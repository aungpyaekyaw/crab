pub(super) mod dialog;
mod highlight;

use super::history::git;
use crate::editor::file::TextFile;
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug)]
pub(crate) struct MergeRequest {
    pub directory: PathBuf,
    pub current: String,
    pub head: String,
    pub branch: String,
    pub reference: String,
    pub tip: String,
}

#[derive(Clone, Debug)]
pub(crate) struct CherryPickRequest {
    pub directory: PathBuf,
    pub current: Option<String>,
    pub head: String,
    pub commit: String,
    pub mainline: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct DeleteBranchRequest {
    pub directory: PathBuf,
    pub branch: String,
}

#[derive(Clone, Debug)]
pub(crate) enum GitAction {
    Merge(MergeRequest),
    MergeFastForward(MergeRequest),
    CherryPick(CherryPickRequest),
    DeleteBranch(DeleteBranchRequest),
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Merge,
    CherryPick,
}

impl Operation {
    pub fn head(self) -> &'static str {
        match self {
            Self::Merge => "MERGE_HEAD",
            Self::CherryPick => "CHERRY_PICK_HEAD",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::CherryPick => "cherry-pick",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Merge => "Merge branches",
            Self::CherryPick => "Cherry-pick commit",
        }
    }
    pub fn complete_label(self) -> &'static str {
        match self {
            Self::Merge => "Complete Merge",
            Self::CherryPick => "Complete Cherry-pick",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Session {
    pub operation: Operation,
    pub root: PathBuf,
    pub current: String,
    pub head: String,
    pub incoming: String,
}

pub(super) struct Progress {
    pub root: PathBuf,
    pub session: Option<Session>,
    pub files: Vec<String>,
    pub message: Option<String>,
}

pub(super) fn text(directory: &Path, args: &[&str]) -> Result<String, String> {
    String::from_utf8(git(directory, args)?)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_owned())
        .map_err(|_| "Git returned a name that is not UTF-8.".into())
}

pub(super) fn inspect(directory: &Path) -> Result<Progress, String> {
    let root = PathBuf::from(text(directory, &["rev-parse", "--show-toplevel"])?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let mut session = None;
    for operation in [Operation::Merge, Operation::CherryPick] {
        if let Ok(incoming) = text(&root, &["rev-parse", "--verify", operation.head()]) {
            if session.is_some() || incoming.lines().count() != 1 {
                return Err("Resolve this multi-head Git operation with Git first.".into());
            }
            if operation == Operation::CherryPick {
                check_sequence(&root)?;
            }
            let current = text(&root, &["symbolic-ref", "--quiet", "HEAD"])
                .ok()
                .and_then(|name| name.strip_prefix("refs/heads/").map(str::to_owned));
            if operation == Operation::Merge && current.is_none() {
                return Err("Merging requires a checked-out local branch.".into());
            }
            session = Some(Session {
                operation,
                current: current.unwrap_or_else(|| "detached HEAD".into()),
                head: text(&root, &["rev-parse", "HEAD"])?,
                incoming,
                root: root.clone(),
            });
        }
    }
    let files = conflicted_files(&root)?;
    Ok(Progress {
        root,
        session,
        files,
        message: None,
    })
}

fn conflicted_files(root: &Path) -> Result<Vec<String>, String> {
    git(
        root,
        &["diff", "--name-only", "--diff-filter=U", "-z", "--"],
    )?
    .split(|b| *b == 0)
    .filter(|p| !p.is_empty())
    .map(|p| {
        String::from_utf8(p.to_vec())
            .map_err(|_| "A conflicted path is not UTF-8; resolve it with Git.".into())
    })
    .collect()
}

pub(super) fn start(request: &MergeRequest) -> Result<Progress, String> {
    if !request.reference.starts_with("refs/heads/")
        && !request.reference.starts_with("refs/remotes/")
    {
        return Err("Merge source must be a local or remote-tracking branch.".into());
    }
    let mut progress = inspect(&request.directory)?;
    check_idle(&progress)?;
    let root = PathBuf::from(text(&request.directory, &["rev-parse", "--show-toplevel"])?);
    if text(&root, &["symbolic-ref", "--quiet", "HEAD"])?
        != format!("refs/heads/{}", request.current)
        || text(&root, &["rev-parse", "HEAD"])? != request.head
        || text(&root, &["rev-parse", "--verify", &request.reference])? != request.tip
    {
        return Err(
            "Branches changed since the log loaded. Refresh the Git Log and try again.".into(),
        );
    }
    if request.reference == format!("refs/heads/{}", request.current) {
        return Err("Cannot merge a branch into itself.".into());
    }
    check_worktree(&root, Some(&request.head), &request.tip)?;
    // Keep a merge session until all conflicts are staged; never invoke an interactive editor.
    let outcome = git(
        &root,
        &[
            "-c",
            "merge.conflictStyle=merge",
            "merge",
            "--no-edit",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-ff",
            "--no-commit",
            &request.reference,
        ],
    );
    progress = inspect(&root)?;
    if progress.files.is_empty() {
        if let Some(session) = &progress.session {
            progress.message = finish(session).err();
            if progress.message.is_none() {
                progress = inspect(&root)?;
            }
        } else {
            outcome?;
        }
    }
    Ok(progress)
}

pub(super) fn start_fast_forward(request: &MergeRequest) -> Result<PathBuf, String> {
    if !request.reference.starts_with("refs/heads/")
        && !request.reference.starts_with("refs/remotes/")
    {
        return Err("Merge source must be a local or remote-tracking branch.".into());
    }
    let progress = inspect(&request.directory)?;
    check_idle(&progress)?;
    let root = PathBuf::from(text(&request.directory, &["rev-parse", "--show-toplevel"])?);
    if text(&root, &["symbolic-ref", "--quiet", "HEAD"])?
        != format!("refs/heads/{}", request.current)
        || text(&root, &["rev-parse", "HEAD"])? != request.head
        || text(&root, &["rev-parse", "--verify", &request.reference])? != request.tip
    {
        return Err(
            "Branches changed since the log loaded. Refresh the Git Log and try again.".into(),
        );
    }
    if request.reference == format!("refs/heads/{}", request.current) {
        return Err("Cannot merge a branch into itself.".into());
    }
    check_worktree(&root, Some(&request.head), &request.tip)?;
    git(&root, &["merge", "--ff-only", &request.reference])?;
    Ok(root)
}

pub(super) fn check_sequence(root: &Path) -> Result<(), String> {
    for state in ["sequencer", "rebase-merge", "rebase-apply", "REVERT_HEAD"] {
        let path = text(root, &["rev-parse", "--git-path", state])?;
        if root.join(path).exists() {
            return Err("Finish or abort the active rebase, revert, or multi-commit sequence with Git first.".into());
        }
    }
    Ok(())
}

pub(super) fn check_idle(progress: &Progress) -> Result<(), String> {
    if progress.session.is_some() || !progress.files.is_empty() {
        return Err(
            "A Git operation is already in progress. Resolve it before starting another.".into(),
        );
    }
    check_sequence(&progress.root)
}

pub(super) fn check_worktree(
    root: &Path,
    before: Option<&str>,
    incoming: &str,
) -> Result<(), String> {
    if !git(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
    )?
    .is_empty()
    {
        return Err(
            "Commit or stash your local changes (including untracked files) before merging or cherry-picking.".into(),
        );
    }
    // Git's merge strategies do not consistently honor --no-overwrite-ignore.
    let ignored = git(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    )?;
    if !ignored.is_empty() {
        let changed = if let Some(before) = before {
            git(
                root,
                &[
                    "diff",
                    "--no-renames",
                    "--name-only",
                    "-z",
                    before,
                    incoming,
                    "--",
                ],
            )?
        } else {
            git(
                root,
                &[
                    "diff-tree",
                    "--root",
                    "--no-commit-id",
                    "--no-renames",
                    "--name-only",
                    "-r",
                    "-z",
                    incoming,
                    "--",
                ],
            )?
        };
        for ignored in ignored
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            let ignored = ignored.strip_suffix(b"/").unwrap_or(ignored);
            for incoming_path in changed
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty())
            {
                let contains = |parent: &[u8], child: &[u8]| {
                    child == parent
                        || child
                            .strip_prefix(parent)
                            .is_some_and(|suffix| suffix.starts_with(b"/"))
                };
                if contains(ignored, incoming_path) || contains(incoming_path, ignored) {
                    return Err(format!(
                        "Move or back up the ignored path '{}' before changing Git; the incoming commit could overwrite it.",
                        String::from_utf8_lossy(ignored)
                    ));
                }
            }
        }
    }
    Ok(())
}

impl Session {
    fn check(&self) -> Result<(), String> {
        let active = inspect(&self.root)?
            .session
            .ok_or("This Git operation is no longer in progress. Refresh the Git Log.")?;
        if active.operation != self.operation
            || active.head != self.head
            || active.current != self.current
            || active.incoming != self.incoming
        {
            return Err(
                "The active Git operation changed. Close this dialog and reopen the resolver."
                    .into(),
            );
        }
        Ok(())
    }
}

pub(super) fn finish(session: &Session) -> Result<(), String> {
    session.check()?;
    if !conflicted_files(&session.root)?.is_empty() {
        return Err("Resolve every conflicted file before completing this operation.".into());
    }
    let mut args = vec!["commit", "--no-edit"];
    if session.operation == Operation::CherryPick {
        // Reuse the source message so Git's conflict-list comments are not committed.
        args.extend([
            "--allow-empty",
            "--allow-empty-message",
            "--reuse-message",
            &session.incoming,
            "--cleanup=verbatim",
        ]);
    }
    git(&session.root, &args)?;
    Ok(())
}

#[derive(Clone)]
pub(super) struct Conflict {
    pub path: String,
    pub ours: Option<String>,
    pub theirs: Option<String>,
    pub working: Option<String>,
    stages: Vec<u8>,
    pub marker_size: usize,
}

fn safe_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut full = root.to_owned();
    for part in Path::new(relative).components() {
        let Component::Normal(part) = part else {
            return Err("Invalid conflict path.".into());
        };
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err("Symbolic-link conflicts must be resolved with Git.".into());
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    if full == root {
        return Err("Invalid conflict path.".into());
    }
    Ok(full)
}

fn read_working(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(bytes) => decode(bytes).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn decode(bytes: Vec<u8>) -> Result<String, String> {
    if bytes.contains(&0) {
        return Err("Binary conflicts must be resolved with Git.".into());
    }
    String::from_utf8(bytes).map_err(|_| "Only UTF-8 text conflicts can be edited here.".into())
}

fn stages(session: &Session, path: &str) -> Result<Vec<u8>, String> {
    git(
        &session.root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--unmerged",
            "-z",
            "--",
            path,
        ],
    )
}

pub(super) fn read_conflict(session: &Session, path: &str) -> Result<Conflict, String> {
    session.check()?;
    let full = safe_path(&session.root, path)?;
    let stages = stages(session, path)?;
    if stages.is_empty() {
        return Err("This file is already resolved. Refresh the conflict list.".into());
    }
    let attributes = git(
        &session.root,
        &["check-attr", "-z", "conflict-marker-size", "--", path],
    )?;
    let marker_size = attributes
        .split(|byte| *byte == 0)
        .nth(2)
        .and_then(|value| std::str::from_utf8(value).ok())
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|size| *size > 0)
        .unwrap_or(7);
    if marker_size > 1024 {
        return Err("This file's conflict markers are too large; resolve it with Git.".into());
    }
    let mut conflict = Conflict {
        marker_size,
        path: path.into(),
        ours: None,
        theirs: None,
        working: read_working(&full)?,
        stages: stages.clone(),
    };
    for record in stages.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let header = record
            .split(|b| *b == b'\t')
            .next()
            .ok_or("Invalid index record")?;
        let header = std::str::from_utf8(header).map_err(|_| "Invalid index record")?;
        let fields: Vec<_> = header.split_whitespace().collect();
        if fields.len() != 3 || !matches!(fields[0], "100644" | "100755") {
            return Err("Only regular text-file conflicts can be resolved here; use Git for links or submodules.".into());
        }
        match fields[2] {
            "2" => {
                conflict.ours = Some(decode(git(
                    &session.root,
                    &["cat-file", "blob", fields[1]],
                )?)?)
            }
            "3" => {
                conflict.theirs = Some(decode(git(
                    &session.root,
                    &["cat-file", "blob", fields[1]],
                )?)?)
            }
            "1" => {}
            _ => return Err("Invalid index stage.".into()),
        }
    }
    Ok(conflict)
}

pub(super) fn apply(
    session: &Session,
    conflict: &Conflict,
    result: Option<&str>,
) -> Result<(), String> {
    session.check()?;
    let path = safe_path(&session.root, &conflict.path)?;
    if stages(session, &conflict.path)? != conflict.stages
        || read_working(&path)? != conflict.working
    {
        return Err("The file or its index entries changed outside this resolver. Reopen it to avoid overwriting changes.".into());
    }
    if let Some(result) = result {
        if has_markers(result, conflict.marker_size) {
            return Err("Resolve all conflict markers before applying.".into());
        }
        if result.contains('\0') {
            return Err("The result must be UTF-8 text without NUL bytes.".into());
        }
        if let Some(original) = &conflict.working {
            TextFile {
                path: path.clone(),
                text: original.clone(),
            }
            .save(result)
            .map_err(|e| e.to_string())?;
        } else {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| e.to_string())?;
            file.write_all(result.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
        }
    } else {
        if conflict.ours.is_some() && conflict.theirs.is_some() {
            return Err("Neither side deletes this file.".into());
        }
        if conflict.working.is_some() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    git(
        &session.root,
        &["--literal-pathspecs", "add", "-A", "--", &conflict.path],
    )?;
    Ok(())
}

#[derive(Debug)]
pub(super) struct Block {
    pub range: std::ops::Range<usize>,
    pub ours: String,
    pub theirs: String,
}

pub(super) fn has_markers(text: &str, size: usize) -> bool {
    ['<', '=', '>', '|'].iter().any(|marker| {
        let prefix = marker.to_string().repeat(size);
        text.lines().any(|line| line.starts_with(&prefix))
    })
}

pub(super) fn blocks(text: &str, marker_size: usize) -> Vec<Block> {
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        lines.push((offset, line));
        offset += line.len();
    }
    let mut result = Vec::new();
    let start_marker = "<".repeat(marker_size);
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].1.starts_with(&start_marker) {
            i += 1;
            continue;
        }
        let start = i;
        let separator = "=".repeat(marker_size);
        let end_marker = ">".repeat(marker_size);
        let base_marker = "|".repeat(marker_size);
        let Some(split) =
            (i + 1..lines.len()).find(|&n| lines[n].1.trim_end_matches(['\r', '\n']) == separator)
        else {
            break;
        };
        let Some(end) = (split + 1..lines.len()).find(|&n| lines[n].1.starts_with(&end_marker))
        else {
            break;
        };
        let ours_end = (i + 1..split)
            .find(|&n| lines[n].1.starts_with(&base_marker))
            .unwrap_or(split);
        result.push(Block {
            range: lines[start].0..lines[end].0 + lines[end].1.len(),
            ours: text[lines[start].0 + lines[start].1.len()..lines[ours_end].0].into(),
            theirs: text[lines[split].0 + lines[split].1.len()..lines[end].0].into(),
        });
        i = end + 1;
    }
    result
}

#[cfg(test)]
pub(super) mod tests;
