use super::data::{self, Change, Group};
use crate::git::history::git;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(crate) enum Operation {
    Stage(Vec<Change>),
    Unstage(Vec<Change>),
    Delete(Change),
    Commit { message: String, push: bool },
}

#[derive(Clone)]
pub(crate) struct OperationRequested {
    pub root: PathBuf,
    pub operation: Operation,
}

pub(crate) struct OperationFinished {
    pub root: PathBuf,
    pub deleted: Option<PathBuf>,
}

pub(super) struct Outcome {
    pub message: String,
    pub committed: bool,
    pub push_error: Option<String>,
    pub deleted: Option<PathBuf>,
}

pub(super) fn run(root: &Path, operation: Operation) -> Result<Outcome, String> {
    let status = data::read_status(root)?;
    let expected_group = match &operation {
        Operation::Stage(_) => Group::Unstaged,
        _ => Group::Staged,
    };
    let mut outcome = Outcome {
        message: String::new(),
        committed: false,
        push_error: None,
        deleted: None,
    };
    match operation {
        Operation::Stage(changes) | Operation::Unstage(changes) => {
            if changes.is_empty() {
                return Err("Check at least one file first.".into());
            }
            let group = expected_group;
            let mut paths = Vec::new();
            for change in &changes {
                if change.group != group || !status.changes.contains(change) {
                    return Err("The file list changed. Refresh and try again.".into());
                }
                data::validate_path(&change.path)?;
                paths.push(change.path.as_str());
                if change.status == 'R' {
                    if let Some(previous) = &change.previous {
                        data::validate_path(previous)?;
                        paths.push(previous.as_str());
                    }
                }
            }
            let mut args = if group == Group::Unstaged {
                vec!["--literal-pathspecs", "add", "-A", "--"]
            } else if git(root, &["rev-parse", "--verify", "HEAD"]).is_ok() {
                vec!["--literal-pathspecs", "reset", "-q", "HEAD", "--"]
            } else {
                vec!["--literal-pathspecs", "rm", "--cached", "-f", "--"]
            };
            args.extend(paths);
            git(root, &args)?;
            outcome.message = if group == Group::Unstaged {
                "Files staged."
            } else {
                "Files unstaged."
            }
            .into();
        }
        Operation::Delete(change) => {
            if change.group != Group::Unstaged || !status.changes.contains(&change) {
                return Err("The file list changed. Refresh and try again.".into());
            }
            data::validate_path(&change.path)?;
            let path = root.join(&change.path);
            let mut parent = path.parent();
            while let Some(directory) = parent.filter(|directory| *directory != root) {
                if fs::symlink_metadata(directory)
                    .map_err(|e| e.to_string())?
                    .file_type()
                    .is_symlink()
                {
                    return Err("Cannot delete through a directory symlink.".into());
                }
                parent = directory.parent();
            }
            let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if !metadata.is_file() && !metadata.file_type().is_symlink() {
                return Err(
                    "Only files can be deleted here; directories and submodules are preserved."
                        .into(),
                );
            }
            fs::remove_file(&path).map_err(|e| e.to_string())?;
            outcome.deleted = Some(path);
            outcome.message = "File deleted.".into();
        }
        Operation::Commit { message, push } => {
            if message.trim().is_empty() {
                return Err("Enter a commit message.".into());
            }
            if status.changes.iter().any(|change| change.conflict) {
                return Err("Resolve and stage merge conflicts before committing.".into());
            }
            if !status
                .changes
                .iter()
                .any(|change| change.group == Group::Staged)
            {
                return Err("Stage changes before committing.".into());
            }
            git(root, &["commit", "-m", &message])?;
            outcome.committed = true;
            outcome.message = "Committed staged changes.".into();
            if push {
                match git(root, &["push"]) {
                    Ok(_) => outcome.message = "Committed and pushed.".into(),
                    Err(error) => {
                        outcome.push_error =
                            Some(format!("Commit succeeded, but push failed: {error}"))
                    }
                }
            }
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests;
