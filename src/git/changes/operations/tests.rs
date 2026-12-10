use super::{Operation, run};
use crate::{
    git::{
        changes::{
            data::tests::repository,
            data::{Group, read_status},
        },
        tests::git,
    },
    test_support::TestDirectory,
};
use std::fs;

fn configure(directory: &TestDirectory) {
    for args in [
        vec!["config", "user.name", "Test Author"],
        vec!["config", "user.email", "author@example.test"],
        vec!["config", "commit.gpgsign", "false"],
        vec!["config", "core.hooksPath", ""],
    ] {
        git(directory, &args);
    }
}

#[test]
fn stages_only_selected_literal_paths_and_unstages_without_changing_working_files() {
    let directory = repository();
    for name in ["a[1] 한글.txt", "ab1.txt", "-dash.txt"] {
        fs::write(directory.0.join(name), name).unwrap();
    }
    let changes = read_status(&directory.0)
        .unwrap()
        .changes
        .into_iter()
        .filter(|c| c.path == "a[1] 한글.txt" || c.path == "-dash.txt")
        .collect();
    run(&directory.0, Operation::Stage(changes)).unwrap();
    let status = read_status(&directory.0).unwrap();
    assert!(
        status
            .changes
            .iter()
            .any(|c| c.path == "ab1.txt" && c.group == Group::Unstaged)
    );
    assert!(
        status
            .changes
            .iter()
            .any(|c| c.path == "a[1] 한글.txt" && c.group == Group::Staged)
    );
    let changes = status
        .changes
        .into_iter()
        .filter(|c| c.group == Group::Staged)
        .collect();
    run(&directory.0, Operation::Unstage(changes)).unwrap();
    assert!(
        read_status(&directory.0)
            .unwrap()
            .changes
            .iter()
            .all(|c| c.group == Group::Unstaged)
    );
    assert_eq!(
        fs::read_to_string(directory.0.join("file.txt")).unwrap(),
        "same\nworking\nend\n"
    );
}

#[test]
fn handles_initial_staging_and_renames() {
    let directory = TestDirectory::new();
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    fs::write(directory.0.join("old.txt"), "original").unwrap();
    run(
        &directory.0,
        Operation::Stage(read_status(&directory.0).unwrap().changes),
    )
    .unwrap();
    run(
        &directory.0,
        Operation::Unstage(read_status(&directory.0).unwrap().changes),
    )
    .unwrap();
    assert!(directory.0.join("old.txt").exists());
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "First"]);
    git(&directory, &["mv", "old.txt", "new.txt"]);
    run(
        &directory.0,
        Operation::Unstage(read_status(&directory.0).unwrap().changes),
    )
    .unwrap();
    assert!(directory.0.join("new.txt").exists());
    assert!(git(&directory, &["diff", "--cached", "--name-only"]).is_empty());
}

#[test]
fn commits_index_snapshot_preserves_working_changes_and_reports_push_failure() {
    let directory = repository();
    configure(&directory);
    let outcome = run(
        &directory.0,
        Operation::Commit {
            message: "Subject\n\nDetails".into(),
            push: true,
        },
    )
    .unwrap();
    assert!(outcome.committed);
    assert!(outcome.push_error.unwrap().contains("Commit succeeded"));
    assert_eq!(
        git(&directory, &["show", "HEAD:file.txt"]),
        "same\nstaged\nend\n"
    );
    assert_eq!(
        fs::read_to_string(directory.0.join("file.txt")).unwrap(),
        "same\nworking\nend\n"
    );
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%B"]).trim(),
        "Subject\n\nDetails"
    );
    assert!(
        run(
            &directory.0,
            Operation::Commit {
                message: "another".into(),
                push: false
            }
        )
        .is_err()
    );
}

#[test]
fn pushes_successfully_to_a_local_upstream_and_keeps_state_when_commit_hook_fails() {
    let directory = repository();
    configure(&directory);
    let remote = TestDirectory::new();
    git(&remote, &["init", "--bare", "--template="]);
    git(
        &directory,
        &["remote", "add", "origin", remote.0.to_str().unwrap()],
    );
    git(&directory, &["push", "-u", "origin", "main"]);
    let outcome = run(
        &directory.0,
        Operation::Commit {
            message: "Publish staged".into(),
            push: true,
        },
    )
    .unwrap();
    assert!(outcome.committed && outcome.push_error.is_none());
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD"]),
        git(&remote, &["rev-parse", "refs/heads/main"])
    );
    git(&directory, &["add", "."]);
    let head = git(&directory, &["rev-parse", "HEAD"]);
    let hooks = directory.0.join("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::write(
        hooks.join("pre-commit"),
        "#!/bin/sh\necho rejected >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(hooks.join("pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(
        &directory,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    assert!(
        run(
            &directory.0,
            Operation::Commit {
                message: "Rejected".into(),
                push: false
            }
        )
        .is_err()
    );
    assert_eq!(git(&directory, &["rev-parse", "HEAD"]), head);
    assert!(
        read_status(&directory.0)
            .unwrap()
            .changes
            .iter()
            .any(|c| c.group == Group::Staged)
    );
}

#[test]
fn deletes_only_requested_files_and_rejects_stale_paths_and_empty_messages() {
    let directory = repository();
    fs::write(directory.0.join("new.txt"), "new").unwrap();
    let change = read_status(&directory.0)
        .unwrap()
        .changes
        .into_iter()
        .find(|c| c.path == "new.txt")
        .unwrap();
    let outcome = run(&directory.0, Operation::Delete(change.clone())).unwrap();
    assert_eq!(outcome.deleted, Some(directory.0.join("new.txt")));
    assert!(!directory.0.join("new.txt").exists());
    assert!(directory.0.join("file.txt").exists());
    assert!(run(&directory.0, Operation::Delete(change)).is_err());
    assert!(
        run(
            &directory.0,
            Operation::Commit {
                message: " \n".into(),
                push: false
            }
        )
        .is_err()
    );
}
