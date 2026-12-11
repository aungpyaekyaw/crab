use super::*;
use crate::{git::tests::git, test_support::TestDirectory};
use gpui_kit::component::diff::DiffFile;

pub(in crate::git::changes) fn repository() -> TestDirectory {
    let directory = TestDirectory::new();
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    fs::write(directory.0.join("file.txt"), "same\noriginal\nend\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Base"]);
    fs::write(directory.0.join("file.txt"), "same\nstaged\nend\n").unwrap();
    git(&directory, &["add", "."]);
    fs::write(directory.0.join("file.txt"), "same\nworking\nend\n").unwrap();
    directory
}

#[test]
fn staged_and_unstaged_use_distinct_snapshots_without_changing_git() {
    let directory = repository();
    fs::write(directory.0.join("new 한글.txt"), "new line\n").unwrap();
    let before = git(&directory, &["status", "--porcelain=v1"]);
    let status = read_status(&directory.0).unwrap();
    assert_eq!(status.changes.len(), 3);
    for group in [Group::Staged, Group::Unstaged] {
        let change = status
            .changes
            .iter()
            .find(|c| c.path == "file.txt" && c.group == group)
            .unwrap()
            .clone();
        let patch = read_diff(&DiffRequested {
            root: status.root.clone(),
            change,
        })
        .unwrap();
        if group == Group::Staged {
            assert!(patch.contains("-original\n+staged\n"));
            assert!(!patch.contains("working"));
        } else {
            assert!(patch.contains("-staged\n+working\n"));
            assert!(!patch.contains("original"));
        }
        let files = DiffFile::parse(&patch).unwrap();
        assert_eq!(files[0].additions(), 1);
        assert_eq!(files[0].deletions(), 1);
    }
    let untracked = status
        .changes
        .iter()
        .find(|c| c.status == '?')
        .unwrap()
        .clone();
    let patch = read_diff(&DiffRequested {
        root: status.root,
        change: untracked,
    })
    .unwrap();
    assert!(patch.contains("+new line"));
    assert_eq!(git(&directory, &["status", "--porcelain=v1"]), before);
}

#[test]
fn refreshing_a_diff_after_staging_or_committing_clears_old_changes() {
    let directory = repository();
    let status = read_status(&directory.0).unwrap();
    let requests: Vec<_> = status
        .changes
        .into_iter()
        .map(|change| DiffRequested {
            root: status.root.clone(),
            change,
        })
        .collect();
    git(&directory, &["add", "."]);
    for request in &requests {
        let patch = read_diff(request).unwrap();
        if request.change.group == Group::Unstaged {
            assert!(patch.is_empty());
        } else {
            assert!(patch.contains("-original\n+working\n"));
        }
    }
    git(&directory, &["commit", "-m", "Save changes"]);
    for request in &requests {
        assert!(read_diff(request).unwrap().is_empty());
    }
}

#[test]
fn reads_renames_deletions_and_initial_index_and_reports_binary_files() {
    let directory = TestDirectory::new();
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    fs::write(directory.0.join("old name.txt"), "first\nsecond\nthird\n").unwrap();
    git(&directory, &["add", "."]);
    let status = read_status(&directory.0).unwrap();
    let patch = read_diff(&DiffRequested {
        root: status.root,
        change: status.changes[0].clone(),
    })
    .unwrap();
    assert_eq!(DiffFile::parse(&patch).unwrap()[0].additions(), 3);
    git(&directory, &["commit", "-m", "First"]);
    git(&directory, &["mv", "old name.txt", "new 한글.txt"]);
    let status = read_status(&directory.0).unwrap();
    assert_eq!(status.changes[0].previous.as_deref(), Some("old name.txt"));
    assert!(
        read_diff(&DiffRequested {
            root: status.root,
            change: status.changes[0].clone()
        })
        .unwrap()
        .is_empty()
    );
    fs::remove_file(directory.0.join("new 한글.txt")).unwrap();
    let status = read_status(&directory.0).unwrap();
    let deleted = status
        .changes
        .iter()
        .find(|c| c.group == Group::Unstaged)
        .unwrap();
    let patch = read_diff(&DiffRequested {
        root: status.root,
        change: deleted.clone(),
    })
    .unwrap();
    assert_eq!(DiffFile::parse(&patch).unwrap()[0].deletions(), 3);
    fs::write(directory.0.join("binary.bin"), b"hello\0world").unwrap();
    let status = read_status(&directory.0).unwrap();
    let binary = status
        .changes
        .iter()
        .find(|c| c.path == "binary.bin")
        .unwrap();
    assert!(
        read_diff(&DiffRequested {
            root: status.root,
            change: binary.clone()
        })
        .unwrap_err()
        .contains("Binary")
    );
}

#[test]
fn parses_nul_paths_and_places_conflicts_only_in_unstaged() {
    let status = parse_status(b"MM a\tb\n.txt\0R  new\0old\0UU conflict\0?? untracked\0").unwrap();
    assert_eq!(status.len(), 5);
    assert_eq!(status.iter().filter(|c| c.path == "a\tb\n.txt").count(), 2);
    let conflict = status.iter().find(|c| c.path == "conflict").unwrap();
    assert!(conflict.conflict);
    assert_eq!(conflict.group, Group::Unstaged);
    assert!(parse_status(b"M file").is_err());
    assert!(parse_status(b"R  new\0").is_err());
    assert!(parse_status(b"?? ../outside\0").is_err());
    let ignored = parse_status(b"!! cache/\0").unwrap();
    assert_eq!(ignored[0].status, '!');
    assert_eq!(ignored[0].path, "cache/");
}

#[test]
fn editor_baseline_uses_head_including_staged_edits_and_new_files() {
    let directory = repository();
    let root = directory.0.canonicalize().unwrap();
    assert_eq!(
        read_head_text(&root.join("file.txt")).unwrap().as_deref(),
        Some("same\noriginal\nend\n")
    );
    let name = "new [한글].txt";
    fs::write(root.join(name), "new").unwrap();
    assert_eq!(
        read_head_text(&root.join(name)).unwrap(),
        Some(String::new())
    );
    git(&directory, &["--literal-pathspecs", "add", "--", name]);
    assert_eq!(
        read_head_text(&root.join(name)).unwrap(),
        Some(String::new())
    );
    fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    fs::write(root.join("ignored.txt"), "ignored").unwrap();
    assert_eq!(read_head_text(&root.join("ignored.txt")).unwrap(), None);
    git(&directory, &["commit", "-m", "Commit staged files"]);
    assert_eq!(
        read_head_text(&root.join(name)).unwrap().as_deref(),
        Some("new")
    );
}

#[test]
fn editor_baseline_handles_unborn_and_non_git_folders() {
    let directory = TestDirectory::new();
    let path = directory.0.join("file.txt");
    fs::write(&path, "new").unwrap();
    let path = path.canonicalize().unwrap();
    assert_eq!(read_head_text(&path).unwrap(), None);
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    assert_eq!(read_head_text(&path).unwrap(), Some(String::new()));
}
