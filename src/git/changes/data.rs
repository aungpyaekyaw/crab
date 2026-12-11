use super::super::history::git;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    Staged,
    Unstaged,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Self::Staged => "Staged",
            Self::Unstaged => "Unstaged",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub path: String,
    pub previous: Option<String>,
    pub status: char,
    pub group: Group,
    pub conflict: bool,
}

#[derive(Clone)]
pub(crate) struct DiffRequested {
    pub root: PathBuf,
    pub change: Change,
}

pub(crate) struct Status {
    pub root: PathBuf,
    pub changes: Vec<Change>,
}

pub(super) fn read_status(directory: &Path) -> Result<Status, String> {
    read_status_with_ignored(directory, false)
}

pub(crate) fn read_tree_status(directory: &Path) -> Result<Status, String> {
    read_status_with_ignored(directory, true)
}

fn read_status_with_ignored(directory: &Path, include_ignored: bool) -> Result<Status, String> {
    let root = String::from_utf8(git(directory, &["rev-parse", "--show-toplevel"])?)
        .map_err(|_| "Repository path is not UTF-8.")?;
    let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
    let mut args = vec!["status", "--porcelain=v1", "-z", "--untracked-files=all"];
    if include_ignored {
        args.push("--ignored=matching");
    }
    let output = git(&root, &args)?;
    Ok(Status {
        root,
        changes: parse_status(&output)?,
    })
}

fn parse_status(output: &[u8]) -> Result<Vec<Change>, String> {
    if !output.is_empty() && !output.ends_with(&[0]) {
        return Err("Incomplete Git status output.".into());
    }
    let mut records = output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let mut changes = Vec::new();
    while let Some(record) = records.next() {
        if record.len() < 4 || record[2] != b' ' {
            return Err("Invalid Git status record.".into());
        }
        let x = record[0] as char;
        let y = record[1] as char;
        let path = String::from_utf8(record[3..].to_vec())
            .map_err(|_| "A changed filename is not UTF-8.")?;
        validate_path(&path)?;
        let previous = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            let previous =
                String::from_utf8(records.next().ok_or("Missing rename source.")?.to_vec())
                    .map_err(|_| "A renamed filename is not UTF-8.")?;
            validate_path(&previous)?;
            Some(previous)
        } else {
            None
        };
        let conflict = matches!(
            (x, y),
            ('D', 'D')
                | ('A', 'U')
                | ('U', 'D')
                | ('U', 'A')
                | ('D', 'U')
                | ('A', 'A')
                | ('U', 'U')
        );
        if conflict || x == '?' || x == '!' {
            changes.push(Change {
                path,
                previous,
                status: if conflict { 'U' } else { x },
                group: Group::Unstaged,
                conflict,
            });
            continue;
        }
        for (status, group) in [(x, Group::Staged), (y, Group::Unstaged)] {
            if status != ' ' && status != '!' {
                if !matches!(status, 'M' | 'A' | 'D' | 'R' | 'C' | 'T') {
                    return Err("Unknown Git status.".into());
                }
                changes.push(Change {
                    path: path.clone(),
                    previous: previous.clone(),
                    status,
                    group,
                    conflict: false,
                });
            }
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(changes)
}

pub(super) fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("Invalid repository-relative path.".into());
    }
    Ok(())
}

pub(crate) fn read_head_text(path: &Path) -> Result<Option<String>, String> {
    let directory = path.parent().ok_or("File has no parent directory.")?;
    let Ok(root) = git(directory, &["rev-parse", "--show-toplevel"]) else {
        return Ok(None);
    };
    let root = String::from_utf8(root).map_err(|_| "Repository path is not UTF-8.")?;
    let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
    let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = path
        .strip_prefix(&canonical_root)
        .map_err(|_| "File is outside the repository.")?
        .to_str()
        .ok_or("Filename is not UTF-8.")?;
    validate_path(path)?;
    let listed = git(
        &root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            path,
        ],
    )?;
    if listed.is_empty() {
        return Ok(None);
    }
    let bytes = head_blob(&root, path)?;
    if bytes.contains(&0) {
        return Err("The committed file contains binary data.".into());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "The committed file is not UTF-8 text.".into())
}

fn head_blob(root: &Path, path: &str) -> Result<Vec<u8>, String> {
    if git(root, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    let entry = git(
        root,
        &["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--", path],
    )?;
    blob_from_entry(root, &entry)
}

fn index_blob(root: &Path, path: &str, conflict: bool) -> Result<Vec<u8>, String> {
    let entries = git(
        root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-z",
            "--",
            path,
        ],
    )?;
    for entry in entries
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let header = entry.split(|byte| *byte == b'\t').next().unwrap();
        let stage = header.split(|byte| *byte == b' ').next_back().unwrap();
        if stage == if conflict { b"2" } else { b"0" } {
            return blob_from_entry(root, entry);
        }
    }
    Ok(Vec::new())
}

fn blob_from_entry(root: &Path, entry: &[u8]) -> Result<Vec<u8>, String> {
    if entry.is_empty() {
        return Ok(Vec::new());
    }
    let header = entry.split(|byte| *byte == b'\t').next().unwrap();
    let fields: Vec<_> = std::str::from_utf8(header)
        .map_err(|_| "Invalid Git object entry.")?
        .split(' ')
        .collect();
    if fields.len() != 3 {
        return Err("Invalid Git object entry.".into());
    }
    if fields[0] == "160000" {
        return Err("Submodule change: inspect this submodule in Git.".into());
    }
    let oid = if fields[1] == "blob" {
        fields[2]
    } else {
        fields[1]
    };
    if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid blob ID.".into());
    }
    git(root, &["cat-file", "blob", oid])
}

fn working_blob(root: &Path, path: &str) -> Result<Vec<u8>, String> {
    validate_path(path)?;
    let full = root.join(path);
    let mut ancestor = full.parent();
    while let Some(path) = ancestor.filter(|path| *path != root) {
        if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err("Cannot follow a directory symlink when reading a diff.".into());
        }
        ancestor = path.parent();
    }
    match fs::symlink_metadata(&full) {
        Ok(meta) if meta.file_type().is_symlink() => fs::read_link(&full)
            .map_err(|e| e.to_string())?
            .into_os_string()
            .into_string()
            .map(String::into_bytes)
            .map_err(|_| "Symlink target is not UTF-8.".into()),
        Ok(meta) if meta.is_file() => fs::read(full).map_err(|e| e.to_string()),
        Ok(_) => Err("Directory or submodule changes have no text diff.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn read_diff(request: &DiffRequested) -> Result<String, String> {
    let status = read_status(&request.root)?;
    let Some(change) = status
        .changes
        .iter()
        .find(|change| change.path == request.change.path && change.group == request.change.group)
    else {
        return Ok(String::new());
    };
    validate_path(&change.path)?;
    let original = change.previous.as_deref().unwrap_or(&change.path);
    validate_path(original)?;
    let (before, after) = match change.group {
        Group::Staged => (
            head_blob(&request.root, original)?,
            index_blob(&request.root, &change.path, false)?,
        ),
        Group::Unstaged => (
            index_blob(
                &request.root,
                if matches!(change.status, 'R' | 'C') {
                    original
                } else {
                    &change.path
                },
                change.conflict,
            )?,
            working_blob(&request.root, &change.path)?,
        ),
    };
    if before.contains(&0) || after.contains(&0) {
        return Err("Binary file changed. A text diff is not available.".into());
    }
    let before =
        String::from_utf8(before).map_err(|_| "The original version is not UTF-8 text.")?;
    let after = String::from_utf8(after).map_err(|_| "The new version is not UTF-8 text.")?;
    Ok(similar::TextDiff::from_lines(&before, &after)
        .unified_diff()
        .context_radius(3)
        .header("before", "after")
        .to_string())
}

#[cfg(test)]
pub(super) mod tests;
