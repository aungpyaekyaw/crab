use std::{
    fs,
    path::{Path, PathBuf},
};

use super::history::git;

/// The opened repository (including when a subfolder was opened), followed by
/// repository roots immediately below the project. Never recurse or follow links.
pub(super) fn discover(project: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(output) = git(project, &["rev-parse", "--show-toplevel"])
        && let Ok(root) = String::from_utf8(output)
    {
        roots.push(PathBuf::from(root.trim_end_matches(['\r', '\n'])));
    }
    let mut children = Vec::new();
    if let Ok(entries) = fs::read_dir(project) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            // A .git file is used by worktrees and submodules.
            if !path.join(".git").exists() {
                continue;
            }
            if let Ok(output) = git(&path, &["rev-parse", "--show-toplevel"])
                && let Ok(root) = String::from_utf8(output)
            {
                let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
                if path
                    .canonicalize()
                    .is_ok_and(|path| root.canonicalize().is_ok_and(|root| path == root))
                {
                    children.push(root);
                }
            }
        }
    }
    children.sort_by_key(|path| (folder_name(path).to_lowercase(), path.clone()));
    for root in children {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

pub(super) fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{git::tests::git, test_support::TestDirectory};

    pub(crate) fn multiple_repositories() -> (TestDirectory, PathBuf, PathBuf) {
        let project = TestDirectory::new();
        for name in ["beta", "alpha"] {
            git(
                &project,
                &["init", "--initial-branch=main", "--template=", name],
            );
            fs::write(project.0.join(name).join("file.txt"), name).unwrap();
            git(&project, &["-C", name, "add", "."]);
            git(&project, &["-C", name, "commit", "-m", name]);
        }
        let alpha = project.0.join("alpha").canonicalize().unwrap();
        let beta = project.0.join("beta").canonicalize().unwrap();
        (project, alpha, beta)
    }

    #[test]
    fn discovers_only_roots_at_project_or_immediate_child_level() {
        let (project, alpha, beta) = multiple_repositories();
        fs::create_dir(project.0.join("ordinary")).unwrap();
        git(&project, &["init", "--template=", "ordinary/deeper"]);
        fs::create_dir_all(project.0.join("invalid/.git")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&alpha, project.0.join("alias")).unwrap();
        assert_eq!(discover(&project.0), vec![alpha.clone(), beta.clone()]);

        git(&project, &["init", "--template="]);
        assert_eq!(
            discover(&project.0),
            vec![project.0.canonicalize().unwrap(), alpha, beta]
        );
        // An ordinary child must not be mistaken for another repository root.
        assert_eq!(
            discover(&project.0.join("ordinary")),
            vec![
                project.0.canonicalize().unwrap(),
                project.0.join("ordinary/deeper").canonicalize().unwrap()
            ]
        );
    }

    #[test]
    fn recognizes_worktree_git_files_and_empty_or_single_projects() {
        let empty = TestDirectory::new();
        assert!(discover(&empty.0).is_empty());
        let repo = crate::git::tests::repository();
        assert_eq!(discover(&repo.0), vec![repo.0.canonicalize().unwrap()]);
        let worktree = empty.0.join("worktree");
        git(
            &repo,
            &["worktree", "add", "--detach", worktree.to_str().unwrap()],
        );
        assert!(worktree.join(".git").is_file());
        assert_eq!(discover(&empty.0), vec![worktree.canonicalize().unwrap()]);
    }
}
