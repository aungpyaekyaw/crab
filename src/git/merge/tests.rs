use super::*;
use crate::{
    git::{history::read_history, tests::git},
    test_support::TestDirectory,
};

pub(in crate::git) fn repository() -> (TestDirectory, MergeRequest) {
    let directory = TestDirectory::new();
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    for (key, value) in [
        ("user.name", "Merge Test"),
        ("user.email", "merge@example.test"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ""),
    ] {
        git(&directory, &["config", key, value]);
    }
    fs::write(
        directory.0.join("greeting.txt"),
        "Welcome\ncolor = blue\nGoodbye\n",
    )
    .unwrap();
    fs::write(directory.0.join("settings 한글.txt"), "mode = basic\n").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Common base"]);
    git(&directory, &["checkout", "-b", "feat/feat-1"]);
    fs::write(
        directory.0.join("greeting.txt"),
        "Welcome\ncolor = purple\nGoodbye\n",
    )
    .unwrap();
    fs::write(directory.0.join("settings 한글.txt"), "mode = incoming\n").unwrap();
    fs::write(
        directory.0.join("incoming-only.txt"),
        "Automatically merged\n",
    )
    .unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Incoming changes"]);
    git(&directory, &["branch", "feat/feat-2"]);
    git(&directory, &["tag", "not-a-branch"]);
    let tip = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "main"]);
    fs::write(
        directory.0.join("greeting.txt"),
        "Welcome\ncolor = green\nGoodbye\n",
    )
    .unwrap();
    fs::write(directory.0.join("settings 한글.txt"), "mode = current\n").unwrap();
    git(&directory, &["commit", "-am", "Current changes"]);
    let request = MergeRequest {
        directory: directory.0.clone(),
        current: "main".into(),
        head: git(&directory, &["rev-parse", "HEAD"]).trim().into(),
        branch: "feat/feat-1".into(),
        reference: "refs/heads/feat/feat-1".into(),
        tip,
    };
    (directory, request)
}

#[test]
fn merges_two_conflicts_and_preserves_non_conflicting_changes() {
    let (directory, request) = repository();
    let history = read_history(&directory.0).unwrap();
    let branch_names: Vec<_> = history
        .branches
        .iter()
        .filter(|b| b.tip == request.tip)
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(branch_names, ["feat/feat-1", "feat/feat-2"]);
    let progress = start(&request).unwrap();
    assert_eq!(progress.files, ["greeting.txt", "settings 한글.txt"]);
    let session = progress.session.unwrap();
    assert!(finish(&session).is_err());
    assert!(start(&request).is_err());
    for path in &progress.files {
        let conflict = read_conflict(&session, path).unwrap();
        assert!(has_markers(
            conflict.working.as_ref().unwrap(),
            conflict.marker_size
        ));
        assert!(apply(&session, &conflict, conflict.working.as_deref()).is_err());
        apply(&session, &conflict, conflict.theirs.as_deref()).unwrap();
    }
    assert!(inspect(&directory.0).unwrap().files.is_empty());
    finish(&session).unwrap();
    assert!(inspect(&directory.0).unwrap().session.is_none());
    assert_eq!(
        git(&directory, &["show", "HEAD:greeting.txt"]),
        "Welcome\ncolor = purple\nGoodbye\n"
    );
    assert!(directory.0.join("incoming-only.txt").exists());
    assert!(git(&directory, &["status", "--porcelain"]).is_empty());
    assert_eq!(
        git(&directory, &["rev-list", "--parents", "-n1", "HEAD"])
            .split_whitespace()
            .count(),
        3
    );
}

#[test]
fn refuses_dirty_stale_or_detached_merges_and_external_resolution_changes() {
    let (directory, request) = repository();
    fs::write(directory.0.join("untracked.txt"), "Keep me").unwrap();
    assert!(start(&request).err().unwrap().contains("local changes"));
    assert_eq!(
        fs::read_to_string(directory.0.join("untracked.txt")).unwrap(),
        "Keep me"
    );
    fs::remove_file(directory.0.join("untracked.txt")).unwrap();
    fs::create_dir_all(directory.0.join(".git/info")).unwrap();
    fs::write(directory.0.join(".git/info/exclude"), "incoming-only.txt\n").unwrap();
    fs::write(directory.0.join("incoming-only.txt"), "Ignored local data").unwrap();
    assert!(start(&request).is_err());
    assert_eq!(
        fs::read_to_string(directory.0.join("incoming-only.txt")).unwrap(),
        "Ignored local data"
    );
    fs::remove_file(directory.0.join("incoming-only.txt")).unwrap();
    let mut stale = request.clone();
    stale.tip = "a".repeat(40);
    assert!(start(&stale).is_err());
    git(&directory, &["checkout", "--detach"]);
    assert!(start(&request).is_err());
    git(&directory, &["checkout", "main"]);
    let session = start(&request).unwrap().session.unwrap();
    let conflict = read_conflict(&session, "greeting.txt").unwrap();
    fs::write(directory.0.join("greeting.txt"), "External edits\n").unwrap();
    assert!(
        apply(&session, &conflict, conflict.ours.as_deref())
            .err()
            .unwrap()
            .contains("outside")
    );
    assert_eq!(
        fs::read_to_string(directory.0.join("greeting.txt")).unwrap(),
        "External edits\n"
    );
    let conflict = read_conflict(&session, "greeting.txt").unwrap();
    git(&directory, &["add", "greeting.txt"]);
    assert!(apply(&session, &conflict, conflict.ours.as_deref()).is_err());
    assert!(read_conflict(&session, "../outside").is_err());
    git(&directory, &["merge", "--abort"]);
    assert!(apply(&session, &conflict, conflict.ours.as_deref()).is_err());
}

#[test]
fn completes_clean_merges_and_handles_already_merged_branches() {
    let (directory, _) = repository();
    git(&directory, &["checkout", "-b", "clean"]);
    fs::write(directory.0.join("clean.txt"), "new file").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Clean change"]);
    let tip = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "main"]);
    let mut request = MergeRequest {
        directory: directory.0.clone(),
        current: "main".into(),
        branch: "clean".into(),
        reference: "refs/heads/clean".into(),
        head: git(&directory, &["rev-parse", "HEAD"]).trim().into(),
        tip,
    };
    let progress = start(&request).unwrap();
    assert!(progress.session.is_none());
    assert!(progress.message.is_none());
    assert!(directory.0.join("clean.txt").exists());
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    assert!(start(&request).unwrap().session.is_none());
}

#[test]
fn handles_delete_modify_add_add_and_rejects_binary_conflicts() {
    let (directory, request) = repository();
    git(&directory, &["checkout", "feat/feat-1"]);
    git(&directory, &["rm", "greeting.txt"]);
    fs::write(directory.0.join("added.txt"), "incoming\n").unwrap();
    fs::write(directory.0.join("binary.bin"), b"a\0b").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Delete and add"]);
    let tip = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    git(&directory, &["checkout", "main"]);
    fs::write(directory.0.join("added.txt"), "current\n").unwrap();
    fs::write(directory.0.join("binary.bin"), b"c\0d").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Conflicting additions"]);
    let request = MergeRequest {
        head: git(&directory, &["rev-parse", "HEAD"]).trim().into(),
        tip,
        ..request
    };
    let session = start(&request).unwrap().session.unwrap();
    let conflict = read_conflict(&session, "greeting.txt").unwrap();
    assert!(conflict.theirs.is_none());
    apply(&session, &conflict, None).unwrap();
    assert!(!directory.0.join("greeting.txt").exists());
    let conflict = read_conflict(&session, "added.txt").unwrap();
    apply(&session, &conflict, Some("both sides reviewed\n")).unwrap();
    assert!(
        read_conflict(&session, "binary.bin")
            .err()
            .unwrap()
            .contains("Binary")
    );
}

#[test]
fn conflict_blocks_preserve_context_unicode_and_crlf() {
    let text = "before\r\n<<<<<<< HEAD\r\n우리\r\n||||||| base\r\nbase\r\n=======\r\n그들\r\n>>>>>>> incoming\r\nafter\r\n";
    let parsed = blocks(text, 7);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].ours, "우리\r\n");
    assert_eq!(parsed[0].theirs, "그들\r\n");
    let mut result = text.to_owned();
    result.replace_range(parsed[0].range.clone(), &parsed[0].theirs);
    assert_eq!(result, "before\r\n그들\r\nafter\r\n");
    assert!(!has_markers(&result, 7));
    assert!(blocks("<<<<<<< incomplete\n", 7).is_empty());
    assert!(has_markers("<<<<<<< incomplete\n", 7));
}

#[test]
fn honors_repository_conflict_marker_size() {
    let (directory, mut request) = repository();
    fs::write(
        directory.0.join(".gitattributes"),
        "greeting.txt conflict-marker-size=3\n",
    )
    .unwrap();
    git(&directory, &["add", ".gitattributes"]);
    git(&directory, &["commit", "-m", "Use custom markers"]);
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().into();
    let session = start(&request).unwrap().session.unwrap();
    let conflict = read_conflict(&session, "greeting.txt").unwrap();
    assert_eq!(conflict.marker_size, 3);
    assert_eq!(
        blocks(conflict.working.as_ref().unwrap(), conflict.marker_size).len(),
        1
    );
    assert!(apply(&session, &conflict, conflict.working.as_deref()).is_err());
    apply(&session, &conflict, conflict.ours.as_deref()).unwrap();
}

#[test]
fn merges_remote_tracking_branch_unambiguously_and_rejects_stale_tips() {
    let (directory, _) = repository();
    git(&directory, &["checkout", "-b", "remote-work"]);
    fs::write(directory.0.join("remote.txt"), "incoming remote change").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Remote change"]);
    let tip = git(&directory, &["rev-parse", "HEAD"]).trim().to_owned();
    git(
        &directory,
        &["update-ref", "refs/remotes/origin/main", &tip],
    );
    git(
        &directory,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git(&directory, &["checkout", "main"]);
    git(&directory, &["branch", "-D", "remote-work"]);
    // A local branch may have the same display name as a remote-tracking branch.
    git(&directory, &["checkout", "-b", "origin/main"]);
    let history = read_history(&directory.0).unwrap();
    assert_eq!(history.current_branch.as_deref(), Some("origin/main"));
    assert_eq!(
        history
            .branches
            .iter()
            .filter(|branch| branch.name == "origin/main")
            .count(),
        2
    );
    assert!(
        history
            .branches
            .iter()
            .all(|branch| branch.name != "origin/HEAD" && branch.name != "not-a-branch")
    );
    let remote = history
        .branches
        .iter()
        .find(|branch| branch.reference == "refs/remotes/origin/main")
        .unwrap();
    let mut request = MergeRequest {
        directory: directory.0.clone(),
        current: history.current_branch.unwrap(),
        head: history.head,
        branch: remote.name.clone(),
        reference: remote.reference.clone(),
        tip: remote.tip.clone(),
    };
    git(
        &directory,
        &["update-ref", &request.reference, &request.head],
    );
    assert!(start(&request).err().unwrap().contains("Branches changed"));
    assert_eq!(git(&directory, &["rev-parse", "HEAD"]).trim(), request.head);
    git(
        &directory,
        &["update-ref", &request.reference, &request.tip],
    );
    fs::write(directory.0.join("untracked.txt"), "keep me").unwrap();
    assert!(start(&request).err().unwrap().contains("local changes"));
    fs::remove_file(directory.0.join("untracked.txt")).unwrap();
    let progress = start(&request).unwrap();
    assert!(progress.session.is_none());
    assert!(progress.message.is_none());
    assert_eq!(
        fs::read_to_string(directory.0.join("remote.txt")).unwrap(),
        "incoming remote change"
    );
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^2"]).trim(),
        request.tip
    );
    assert_eq!(
        git(&directory, &["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/origin/main"
    );
    assert_eq!(
        git(&directory, &["rev-parse", &request.reference]).trim(),
        request.tip
    );
    request.head = git(&directory, &["rev-parse", "HEAD"]).trim().to_owned();
    assert!(start(&request).unwrap().session.is_none());
}
