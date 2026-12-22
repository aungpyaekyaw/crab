use super::{parse_log, read_files, read_history};
use crate::{
    git::tests::{git, repository},
    test_support::TestDirectory,
};

#[test]
fn reads_real_branch_merge_history_and_changed_files_without_modifying_the_repo() {
    let directory = repository();
    let before = git(&directory, &["status", "--porcelain=v1"]);
    let history = read_history(&directory.0).unwrap();
    assert_eq!(history.commits.len(), 4);
    assert!(!history.truncated);
    let merge = &history.commits[0];
    assert_eq!(merge.parents.len(), 2);
    assert!(merge.refs.contains("HEAD -> main"));
    assert!(merge.refs.contains("tag: v0.1"));
    assert_eq!(merge.subject(), "Merge feature");
    let files = read_files(&directory.0, merge).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].status, "A");
    assert_eq!(files[1].path, "feature 한글.txt");
    let root = history
        .commits
        .iter()
        .find(|commit| commit.parents.is_empty())
        .unwrap();
    assert_eq!(
        read_files(&directory.0, root).unwrap()[0].path,
        "readme.txt"
    );
    assert_eq!(before, git(&directory, &["status", "--porcelain=v1"]));

    git(&directory, &["checkout", "--detach", "HEAD"]);
    git(
        &directory,
        &["commit", "--allow-empty", "-m", "Detached commit"],
    );
    assert_eq!(
        read_history(&directory.0).unwrap().commits[0].subject(),
        "Detached commit"
    );
}

#[test]
fn distinguishes_empty_repositories_from_non_repositories_and_rejects_bad_records() {
    let directory = TestDirectory::new();
    assert!(read_history(&directory.0).is_err());
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    assert!(read_history(&directory.0).unwrap().commits.is_empty());
    assert!(parse_log(b"truncated").is_err());
    assert!(parse_log(b"bad\0record\0").is_err());
    assert!(parse_log(b"--option\0\0author\0date\0refs\0message\0").is_err());
}

#[test]
fn preserves_multiline_messages_and_handles_non_utf8_text() {
    let id = "a".repeat(40);
    let mut record = format!("{id}\0\0Author\0date\0\0subject\n\nbody\t").into_bytes();
    record.extend_from_slice(&[0xff, 0]);
    let commits = parse_log(&record).unwrap();
    assert_eq!(commits[0].subject(), "subject");
    assert!(commits[0].message.contains("body\t�"));
}

#[test]
fn branch_membership_includes_ancestors_and_remotes_but_not_symbolic_aliases() {
    let directory = repository();
    git(
        &directory,
        &["update-ref", "refs/remotes/origin/main", "main"],
    );
    git(
        &directory,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let history = read_history(&directory.0).unwrap();
    let tip = &history.commits[0];
    assert_eq!(
        super::containing_branches(&directory.0, &tip.id).unwrap(),
        ["main", "origin/main"]
    );
    let root = history
        .commits
        .iter()
        .find(|c| c.parents.is_empty())
        .unwrap();
    let branches = super::containing_branches(&directory.0, &root.id).unwrap();
    assert!(branches.contains(&"feature".to_owned()));
    assert!(branches.contains(&"main".to_owned()));
    assert!(!branches.contains(&"origin/HEAD".to_owned()));
    assert!(super::containing_branches(&directory.0, "--all").is_err());
}

#[test]
fn keeps_recent_head_visible_and_hides_old_tips_without_deleting_refs() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let directory = repository();
    git(&directory, &["branch", "stale"]);
    git(
        &directory,
        &["update-ref", "refs/remotes/origin/stale", "HEAD"],
    );
    let mut input = String::new();
    for index in 1..=super::LIMIT + 1 {
        let parent = if index == 1 {
            "main".to_owned()
        } else {
            format!(":{}", index - 1)
        };
        input.push_str(&format!(
            "commit refs/heads/main\nmark :{index}\ncommitter Test <test@example.test> {} +0000\ndata 6\nrecent\nfrom {parent}\n\n",
            1700000000 + index,
        ));
    }
    input.push_str(&format!(
        "commit refs/heads/active\ncommitter Test <test@example.test> {} +0000\ndata 6\nactive\nfrom stale\n\n",
        1700000000 + super::LIMIT,
    ));
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&directory.0)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    git(
        &directory,
        &["update-ref", "refs/remotes/origin/main", "main"],
    );
    git(&directory, &["symbolic-ref", "HEAD", "refs/heads/active"]);
    let history = read_history(&directory.0).unwrap();
    assert_eq!(history.commits.len(), 1000);
    assert!(history.truncated);
    assert_eq!(history.current_branch.as_deref(), Some("active"));
    let head_row = history
        .commits
        .iter()
        .position(|commit| commit.id == history.head)
        .expect("Recent HEAD must not be crowded out by another branch's history");
    assert!(head_row <= 2);
    assert!(history.commits[head_row].refs.contains("HEAD -> active"));
    assert_eq!(
        history
            .branches
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["active", "main", "origin/main"]
    );
    assert!(!git(&directory, &["show-ref", "--verify", "refs/heads/stale"]).is_empty());
    assert!(
        !git(
            &directory,
            &["show-ref", "--verify", "refs/remotes/origin/stale"]
        )
        .is_empty()
    );
}
