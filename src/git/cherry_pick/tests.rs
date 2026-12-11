use super::*;
use crate::git::{merge, tests::git};

#[test]
fn resolves_cherry_pick_conflicts_and_preserves_original_commit_metadata() {
    let (directory, merge_request) = merge::tests::repository();
    let request = CherryPickRequest {
        directory: directory.0.clone(),
        current: Some("main".into()),
        head: merge_request.head,
        commit: merge_request.tip,
        mainline: None,
    };
    let progress = start(&request).unwrap();
    let session = progress.session.unwrap();
    assert_eq!(session.operation, merge::Operation::CherryPick);
    assert_eq!(progress.files, ["greeting.txt", "settings 한글.txt"]);
    assert!(merge::finish(&session).is_err());
    assert!(start(&request).is_err());
    for path in progress.files {
        let conflict = merge::read_conflict(&session, &path).unwrap();
        assert!(merge::apply(&session, &conflict, conflict.working.as_deref()).is_err());
        merge::apply(&session, &conflict, conflict.theirs.as_deref()).unwrap();
    }
    let resumed = merge::inspect(&directory.0).unwrap().session.unwrap();
    merge::finish(&resumed).unwrap();
    assert!(merge::inspect(&directory.0).unwrap().session.is_none());
    assert!(merge::finish(&session).is_err());
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%B%an%ae", "HEAD"]),
        git(
            &directory,
            &["log", "-1", "--format=%B%an%ae", &request.commit]
        )
    );
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^"]).trim(),
        request.head
    );
    assert_eq!(
        git(&directory, &["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        2
    );
    assert!(git(&directory, &["status", "--porcelain"]).is_empty());
    assert!(directory.0.join("incoming-only.txt").exists());
}

fn request() -> (crate::test_support::TestDirectory, CherryPickRequest) {
    let (directory, merge_request) = merge::tests::repository();
    let request = CherryPickRequest {
        directory: directory.0.clone(),
        current: Some("main".into()),
        head: merge_request.head,
        commit: merge_request.tip,
        mainline: None,
    };
    (directory, request)
}

#[test]
fn clean_and_empty_picks_finish_automatically_including_detached_head() {
    let (directory, mut request) = request();
    git(&directory, &["checkout", "-b", "clean"]);
    std::fs::write(directory.0.join("clean.txt"), "clean addition\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Clean pick"]);
    request.commit = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "main"]);
    let progress = start(&request).unwrap();
    assert!(progress.session.is_none());
    assert!(progress.message.is_none());
    assert!(directory.0.join("clean.txt").exists());
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%s"]).trim(),
        "Clean pick"
    );
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^"]).trim(),
        request.head
    );
    git(&directory, &["checkout", "--detach"]);
    request.current = None;
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    let progress = start(&request).unwrap();
    assert!(progress.session.is_none());
    assert!(progress.message.is_none());
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^"]).trim(),
        request.head
    );
    assert!(git(&directory, &["diff", "HEAD^", "HEAD"]).is_empty());
}

#[test]
fn rejects_dirty_stale_invalid_and_overlapping_operations_without_losing_files() {
    let (directory, mut request) = request();
    let head = request.head.clone();
    std::fs::write(directory.0.join("untracked.txt"), "keep").unwrap();
    assert!(start(&request).err().unwrap().contains("local changes"));
    assert_eq!(
        std::fs::read_to_string(directory.0.join("untracked.txt")).unwrap(),
        "keep"
    );
    std::fs::remove_file(directory.0.join("untracked.txt")).unwrap();
    std::fs::create_dir_all(directory.0.join(".git/info")).unwrap();
    std::fs::write(directory.0.join(".git/info/exclude"), "incoming-only.txt\n").unwrap();
    std::fs::write(directory.0.join("incoming-only.txt"), "ignored data").unwrap();
    assert!(start(&request).err().unwrap().contains("ignored path"));
    assert_eq!(
        std::fs::read_to_string(directory.0.join("incoming-only.txt")).unwrap(),
        "ignored data"
    );
    std::fs::remove_file(directory.0.join("incoming-only.txt")).unwrap();
    request.head = "a".repeat(40);
    assert!(start(&request).err().unwrap().contains("changed"));
    request.head = head.clone();
    request.mainline = Some(1);
    assert!(start(&request).err().unwrap().contains("parent"));
    request.mainline = None;
    let commit = request.commit.clone();
    request.commit = "--abort".into();
    assert!(start(&request).err().unwrap().contains("Invalid commit"));
    request.commit = commit;
    std::fs::create_dir(directory.0.join(".git/sequencer")).unwrap();
    assert!(start(&request).err().unwrap().contains("sequence"));
    std::fs::remove_dir(directory.0.join(".git/sequencer")).unwrap();
    let progress = start(&request).unwrap();
    let session = progress.session.unwrap();
    let conflict = merge::read_conflict(&session, "greeting.txt").unwrap();
    std::fs::write(directory.0.join("greeting.txt"), "external edit").unwrap();
    assert!(
        merge::apply(&session, &conflict, conflict.theirs.as_deref())
            .err()
            .unwrap()
            .contains("outside")
    );
    assert!(start(&request).is_err());
    assert_eq!(git(&directory, &["rev-parse", "HEAD"]).trim(), head);
    git(&directory, &["cherry-pick", "--abort"]);
    assert!(merge::read_conflict(&session, "settings 한글.txt").is_err());
}

#[test]
fn resolving_every_change_to_current_keeps_an_empty_commit() {
    let (directory, request) = request();
    let progress = start(&request).unwrap();
    let session = progress.session.unwrap();
    for path in progress.files {
        let conflict = merge::read_conflict(&session, &path).unwrap();
        merge::apply(&session, &conflict, conflict.ours.as_deref()).unwrap();
    }
    git(&directory, &["rm", "-f", "incoming-only.txt"]);
    merge::finish(&session).unwrap();
    assert!(merge::inspect(&directory.0).unwrap().session.is_none());
    assert!(git(&directory, &["diff", "HEAD^", "HEAD"]).is_empty());
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%s"]).trim(),
        "Incoming changes"
    );
}

#[test]
fn picks_root_commits_and_validates_the_parent_of_a_merge_commit() {
    let (directory, mut request) = request();
    let base = git(&directory, &["rev-list", "--max-parents=0", "HEAD"])
        .trim()
        .to_owned();
    git(&directory, &["checkout", "--orphan", "empty"]);
    git(&directory, &["rm", "-rf", "."]);
    request.current = Some("empty".into());
    request.head.clear();
    request.commit = base;
    assert!(start(&request).unwrap().session.is_none());
    assert!(directory.0.join("greeting.txt").exists());
    assert_eq!(
        git(&directory, &["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        1
    );

    git(&directory, &["checkout", "-b", "side"]);
    std::fs::write(directory.0.join("side.txt"), "side\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Side"]);
    git(&directory, &["checkout", "empty"]);
    git(
        &directory,
        &["merge", "--no-ff", "side", "-m", "Merge side"],
    );
    request.commit = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "-b", "pick-target", "HEAD^1"]);
    request.current = Some("pick-target".into());
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    assert!(start(&request).err().unwrap().contains("parent"));
    request.mainline = Some(3);
    assert!(start(&request).err().unwrap().contains("parent"));
    request.mainline = Some(1);
    assert!(start(&request).unwrap().session.is_none());
    assert!(directory.0.join("side.txt").exists());
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^"]).trim(),
        request.head
    );
}

#[test]
fn refuses_to_overwrite_ignored_files_when_the_pick_modifies_a_deleted_path() {
    let (directory, mut request) = request();
    git(&directory, &["rm", "greeting.txt"]);
    git(&directory, &["commit", "-m", "Delete greeting on target"]);
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    std::fs::create_dir_all(directory.0.join(".git/info")).unwrap();
    std::fs::write(directory.0.join(".git/info/exclude"), "greeting.txt\n").unwrap();
    std::fs::write(directory.0.join("greeting.txt"), "ignored local content").unwrap();
    assert!(start(&request).err().unwrap().contains("ignored path"));
    assert_eq!(
        std::fs::read_to_string(directory.0.join("greeting.txt")).unwrap(),
        "ignored local content"
    );
    assert_eq!(git(&directory, &["rev-parse", "HEAD"]).trim(), request.head);
}

#[cfg(unix)]
#[test]
fn failed_commit_hooks_keep_the_pick_resumable_and_empty_messages_are_preserved() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let (directory, mut request) = request();
    git(&directory, &["checkout", "feat/feat-1"]);
    git(
        &directory,
        &["commit", "--amend", "--allow-empty-message", "-m", ""],
    );
    request.commit = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "main"]);
    let progress = start(&request).unwrap();
    let session = progress.session.unwrap();
    for path in progress.files {
        let conflict = merge::read_conflict(&session, &path).unwrap();
        merge::apply(&session, &conflict, conflict.theirs.as_deref()).unwrap();
    }
    let hooks = directory.0.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    git(
        &directory,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    let hook = hooks.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(merge::finish(&session).is_err());
    assert_eq!(git(&directory, &["rev-parse", "HEAD"]).trim(), request.head);
    let resumed = merge::inspect(&directory.0).unwrap().session.unwrap();
    assert_eq!(resumed.incoming, request.commit);
    fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    merge::finish(&resumed).unwrap();
    assert!(merge::inspect(&directory.0).unwrap().session.is_none());
    assert!(
        git(&directory, &["log", "-1", "--format=%B"])
            .trim()
            .is_empty()
    );
}
