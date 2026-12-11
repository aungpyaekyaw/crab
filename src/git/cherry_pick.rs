use super::{
    history::{git, valid_id},
    merge::{self, CherryPickRequest, Progress, text},
};

pub(super) fn start(request: &CherryPickRequest) -> Result<Progress, String> {
    if !valid_id(&request.commit) {
        return Err("Invalid commit ID. Refresh the Git Log.".into());
    }
    let progress = merge::inspect(&request.directory)?;
    merge::check_idle(&progress)?;
    let root = &progress.root;
    let current = text(root, &["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .and_then(|name| name.strip_prefix("refs/heads/").map(str::to_owned));
    if current != request.current
        || text(root, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default() != request.head
    {
        return Err(
            "The current branch changed since the log loaded. Refresh the Git Log and try again."
                .into(),
        );
    }
    let commit = text(
        root,
        &[
            "rev-parse",
            "--verify",
            &format!("{}^{{commit}}", request.commit),
        ],
    )?;
    let ancestry = text(root, &["rev-list", "--parents", "-n", "1", &commit])?;
    let parents: Vec<_> = ancestry.split_whitespace().skip(1).collect();
    let parent = match (parents.len(), request.mainline) {
        (0, None) => None,
        (1, None) => Some(parents[0]),
        (count, Some(parent)) if count > 1 && parent > 0 && parent <= count => {
            Some(parents[parent - 1])
        }
        _ => return Err("Choose a valid parent when cherry-picking a merge commit.".into()),
    };
    merge::check_worktree(root, parent, &commit)?;
    let mainline = request.mainline.map(|parent| parent.to_string());
    let mut args = vec![
        "-c",
        "merge.conflictStyle=merge",
        "-c",
        "core.editor=true",
        "cherry-pick",
        "--no-edit",
        "--allow-empty",
        "--allow-empty-message",
        "--keep-redundant-commits",
        "--no-rerere-autoupdate",
    ];
    if let Some(mainline) = &mainline {
        args.extend(["--mainline", mainline]);
    }
    args.extend(["--", &commit]);
    let outcome = git(root, &args);
    let mut progress = merge::inspect(root)?;
    if progress.session.is_none() {
        outcome?;
    } else if progress.files.is_empty() {
        progress.message = outcome.err();
    }
    Ok(progress)
}

#[cfg(test)]
mod tests;
