use std::{collections::HashSet, path::Path, process::Command};

// shortcut: load at most 1000 commits, add pagination when browsing older history is needed.
pub(super) const LIMIT: usize = 1000;

#[derive(Clone, Debug)]
pub(super) struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub refs: String,
    pub message: String,
}

impl Commit {
    pub fn subject(&self) -> &str {
        self.message.lines().next().unwrap_or("(no commit message)")
    }
}

pub(super) struct History {
    pub commits: Vec<Commit>,
    pub truncated: bool,
    pub branches: Vec<Branch>,
    pub current_branch: Option<String>,
    pub head: String,
    pub pending: Option<super::merge::Operation>,
}

#[derive(Clone, Debug)]
pub(super) struct Branch {
    pub name: String,
    pub reference: String,
    pub tip: String,
}

#[derive(Debug, PartialEq)]
pub(super) struct ChangedFile {
    pub status: String,
    pub path: String,
}

pub(super) fn git(directory: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("--no-pager")
        .args(["-c", "color.ui=false", "-C"])
        .arg(directory)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .output()
        .map_err(|error| format!("Could not run Git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(output.stdout)
}

pub(super) fn read_history(directory: &Path) -> Result<History, String> {
    git(directory, &["rev-parse", "--git-dir"])?;
    let output = git(
        directory,
        &[
            "log",
            "--all",
            "--date-order",
            "--no-color",
            "--decorate=short",
            "-n",
            &(LIMIT + 1).to_string(),
            "-z",
            "--format=%H%x00%P%x00%an <%ae>%x00%aI%x00%D%x00%B",
            "--",
        ],
    )?;
    let mut commits = parse_log(&output)?;
    let truncated = commits.len() > LIMIT;
    commits.truncate(LIMIT);
    let visible: HashSet<_> = commits.iter().map(|commit| commit.id.as_str()).collect();
    let branches = git(
        directory,
        &[
            "for-each-ref",
            "--format=%(objectname)%00%(refname)%00%(symref)",
            "refs/heads/",
            "refs/remotes/",
        ],
    )?;
    let branches = String::from_utf8(branches)
        .map_err(|_| "Branch names must be UTF-8")?
        .lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split('\0').collect();
            let [tip, reference, symbolic] = fields.as_slice() else {
                return Some(Err("Invalid branch record"));
            };
            if !symbolic.is_empty() {
                return None;
            }
            if !valid_id(tip) {
                return Some(Err("Invalid branch tip"));
            }
            let Some(name) = reference
                .strip_prefix("refs/heads/")
                .or_else(|| reference.strip_prefix("refs/remotes/"))
            else {
                return Some(Err("Invalid branch reference"));
            };
            if !visible.contains(tip) {
                return None;
            }
            Some(Ok(Branch {
                name: name.into(),
                reference: (*reference).into(),
                tip: (*tip).into(),
            }))
        })
        .collect::<Result<Vec<_>, &str>>()?;
    let current_branch = git(directory, &["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .and_then(|value| String::from_utf8(value).ok())
        .and_then(|value| value.trim().strip_prefix("refs/heads/").map(str::to_owned));
    let head = git(directory, &["rev-parse", "--verify", "HEAD"])
        .ok()
        .map(|value| String::from_utf8_lossy(&value).trim().to_owned())
        .unwrap_or_default();
    let pending = [
        super::merge::Operation::Merge,
        super::merge::Operation::CherryPick,
    ]
    .into_iter()
    .find(|operation| git(directory, &["rev-parse", "--verify", operation.head()]).is_ok());
    Ok(History {
        commits,
        truncated,
        branches,
        current_branch,
        head,
        pending,
    })
}

pub(super) fn valid_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_log(output: &[u8]) -> Result<Vec<Commit>, String> {
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let output = output
        .strip_suffix(&[0])
        .ok_or("Incomplete Git log output")?;
    let fields: Vec<_> = output.split(|byte| *byte == 0).collect();
    let (records, remainder) = fields.as_chunks::<6>();
    if !remainder.is_empty() {
        return Err("Invalid Git log record".into());
    }
    records
        .iter()
        .map(|fields| {
            let text = |index| String::from_utf8_lossy(fields[index]).into_owned();
            let id = text(0);
            let parents: Vec<String> = text(1).split_whitespace().map(str::to_owned).collect();
            if !valid_id(&id) || parents.iter().any(|parent| !valid_id(parent)) {
                return Err("Invalid commit ID in Git log".into());
            }
            Ok(Commit {
                id,
                parents,
                author: text(2),
                date: text(3),
                refs: text(4),
                message: text(5).trim_end().to_owned(),
            })
        })
        .collect()
}

pub(super) fn containing_branches(directory: &Path, id: &str) -> Result<Vec<String>, String> {
    if !valid_id(id) {
        return Err("Invalid commit ID".into());
    }
    let output = git(
        directory,
        &[
            "for-each-ref",
            "--contains",
            id,
            "--format=%(refname)%00%(symref)",
            "refs/heads/",
            "refs/remotes/",
        ],
    )?;
    String::from_utf8(output)
        .map_err(|_| "Branch names must be UTF-8".to_owned())?
        .lines()
        .filter_map(|line| {
            let Some((reference, symbolic)) = line.split_once('\0') else {
                return Some(Err("Invalid branch record".into()));
            };
            if !symbolic.is_empty() {
                return None;
            }
            Some(
                reference
                    .strip_prefix("refs/heads/")
                    .or_else(|| reference.strip_prefix("refs/remotes/"))
                    .map(str::to_owned)
                    .ok_or_else(|| "Invalid branch reference".into()),
            )
        })
        .collect()
}

pub(super) fn read_files(directory: &Path, commit: &Commit) -> Result<Vec<ChangedFile>, String> {
    if !valid_id(&commit.id) || commit.parents.iter().any(|id| !valid_id(id)) {
        return Err("Invalid commit ID".into());
    }
    let output = if let Some(parent) = commit.parents.first() {
        git(
            directory,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--name-status",
                "-z",
                parent,
                &commit.id,
                "--",
            ],
        )?
    } else {
        git(
            directory,
            &[
                "diff-tree",
                "--root",
                "--no-commit-id",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--name-status",
                "-r",
                "-z",
                &commit.id,
                "--",
            ],
        )?
    };
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let output = output
        .strip_suffix(&[0])
        .ok_or("Incomplete changed-file list")?;
    let fields: Vec<_> = output.split(|byte| *byte == 0).collect();
    let (records, remainder) = fields.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("Invalid changed-file list".into());
    }
    Ok(records
        .iter()
        .map(|pair| ChangedFile {
            status: String::from_utf8_lossy(pair[0]).into_owned(),
            path: String::from_utf8_lossy(pair[1]).into_owned(),
        })
        .collect())
}

pub(super) fn commit_file_patch(
    root: &Path,
    path: &str,
    commit_id: &str,
    parent_id: Option<&str>,
) -> Result<String, String> {
    if !valid_id(commit_id) || parent_id.is_some_and(|p| !valid_id(p)) {
        return Err("Invalid commit ID.".into());
    }
    let output = if let Some(parent) = parent_id {
        git(
            root,
            &[
                "--literal-pathspecs",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                parent,
                commit_id,
                "--",
                path,
            ],
        )?
    } else {
        git(
            root,
            &[
                "--literal-pathspecs",
                "diff-tree",
                "--root",
                "--no-commit-id",
                "--no-ext-diff",
                "--no-textconv",
                "-p",
                commit_id,
                "--",
                path,
            ],
        )?
    };
    String::from_utf8(output).map_err(|_| "Diff output is not UTF-8.".into())
}

pub(super) fn local_diff_patch(root: &Path, path: &str, commit_id: &str) -> Result<String, String> {
    if !valid_id(commit_id) {
        return Err("Invalid commit ID.".into());
    }
    let output = git(
        root,
        &[
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            commit_id,
            "--",
            path,
        ],
    )?;
    String::from_utf8(output).map_err(|_| "Diff output is not UTF-8.".into())
}

#[cfg(test)]
mod tests;
