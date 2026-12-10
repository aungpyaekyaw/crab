use super::GitLog;
use crate::test_support::TestDirectory;
use gpui_kit::{
    AppContext, TestAppContext, VisualTestContext,
    base::Root,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};
use std::{fs, process::Command};

pub(super) fn git(directory: &TestDirectory, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(&directory.0)
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath="])
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.test")
        .env("GIT_COMMITTER_NAME", "Test Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.test")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

pub(super) fn repository() -> TestDirectory {
    let directory = TestDirectory::new();
    git(
        &directory,
        &["init", "--initial-branch=main", "--template="],
    );
    fs::write(directory.0.join("readme.txt"), "root").unwrap();
    git(&directory, &["add", "."]);
    git(&directory, &["commit", "-m", "Initial commit"]);
    git(&directory, &["checkout", "-b", "feature"]);
    fs::write(directory.0.join("feature 한글.txt"), "feature").unwrap();
    fs::write(directory.0.join("additional.txt"), "another changed file").unwrap();
    git(&directory, &["add", "."]);
    git(
        &directory,
        &["commit", "-m", "Add feature\n\nA multiline description."],
    );
    git(&directory, &["checkout", "main"]);
    fs::write(directory.0.join("readme.txt"), "updated").unwrap();
    git(&directory, &["commit", "-am", "Update readme"]);
    git(
        &directory,
        &["merge", "--no-ff", "feature", "-m", "Merge feature"],
    );
    git(&directory, &["tag", "v0.1"]);
    directory
}

#[gpui_kit::test]
fn log_selects_commits_with_mouse_and_keyboard_and_clears_old_projects(cx: &mut TestAppContext) {
    let directory = repository();
    let non_repository = TestDirectory::new();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(1000.), px(400.)), |window, cx| {
        let log = cx.new(GitLog::new);
        log.update(cx, |log, cx| log.set_directory(directory.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("git-log").visible());
        assert!(window.find("commit-details").visible());
        assert_eq!(view.read(cx).selected, Some(0));
        assert_eq!(window.find("commit-message").value(), Some("Merge feature"));
        assert!(
            window
                .debug_a11y_tree_json()
                .unwrap()
                .contains("additional.txt")
        );
        window.click(("commit", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).selected, Some(1));
        assert!(window.find(("changed-file", 0usize)).visible());
        window.press("end", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).selected, Some(3));
        assert_eq!(
            window.find("commit-message").value(),
            Some("Initial commit")
        );
        window.click("copy-commit-hash", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            view.read(cx).history.as_ref().unwrap().commits[3].id
        );
        window.click("refresh-git-log", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |log, _| log.selected), Some(3));
    cx.simulate_window_resize(handle.into(), size(px(480.), px(200.)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("git-log").bounds().size,
            size(px(480.), px(200.))
        );
        assert!(window.find("refresh-git-log").bounds().right() <= px(480.));
    })
    .unwrap();
    view.update(cx, |log, cx| {
        log.set_directory(non_repository.0.clone(), cx)
    });
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("git-error").visible());
        assert!(window.try_find("commit-details").is_none());
        assert!(window.try_find(("commit", 0usize)).is_none());
        assert!(window.find_by_label("Refresh").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn branch_submenus_merge_and_resolve_each_file(cx: &mut TestAppContext) {
    let (directory, request) = super::merge::tests::repository();
    git(
        &directory,
        &["update-ref", "refs/remotes/origin/main", &request.tip],
    );
    git(
        &directory,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    cx.update(gpui_kit::init);
    let mut subscription = None;
    let mut view = None;
    let handle = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
        let log = cx.new(GitLog::new);
        subscription = Some(log.update(cx, |_, cx| {
            cx.subscribe_in(
                &cx.entity(),
                window,
                |this, _, request: &super::MergeRequest, window, cx| {
                    this.begin_merge(Some(request.clone()), window, cx)
                },
            )
        }));
        log.update(cx, |log, cx| log.set_directory(directory.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let history = view.read(cx).history.as_ref().unwrap();
        let current = history
            .commits
            .iter()
            .position(|c| c.id == request.head)
            .unwrap();
        let incoming = history
            .commits
            .iter()
            .position(|c| c.id == request.tip)
            .unwrap();
        window.right_click(("commit", current), cx);
        assert!(window.try_find("popup-menu").is_none());
        window.right_click(("commit", incoming), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("Branch 'feat/feat-1'")
        );
        assert_eq!(
            window.within("popup-menu").find(1usize).label(),
            Some("Branch 'feat/feat-2'")
        );
        assert_eq!(
            window.within("popup-menu").find(2usize).label(),
            Some("Branch 'origin/main'")
        );
        assert!(window.within("popup-menu").try_find(3usize).is_none());
        window.within("popup-menu").click(2usize, cx);
        assert_eq!(
            window.within("submenu").find(0usize).label(),
            Some("Merge 'origin/main' into main")
        );
        window.within("submenu").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("merge-dialog").visible());
        assert!(window.find(("resolve-file", 1usize)).visible());
        assert_eq!(window.find("complete-merge").disabled(), Some(true));
        window.click(("resolve-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("conflict-resolver").visible());
        assert_eq!(window.find("apply-resolution").disabled(), Some(true));
        assert!(
            window
                .debug_a11y_tree_json()
                .unwrap()
                .contains("Merge result")
        );
        window.click("use-theirs-block", cx);
        assert_ne!(window.find("apply-resolution").disabled(), Some(true));
        window.click("apply-resolution", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("conflict-resolver").is_none());
        assert!(window.try_find(("resolve-file", 1usize)).is_none());
        window.click("close-merge", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("resume-merge", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("resolve-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("accept-ours", cx);
        window.click("apply-resolution", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("complete-merge").disabled(), Some(true));
        window.click("complete-merge", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("merge-summary").value(),
            Some("No merge in progress. No unresolved conflicts.")
        );
        window.click("close-merge", cx);
    })
    .unwrap();
    assert!(git(&directory, &["status", "--porcelain"]).is_empty());
    assert_eq!(
        fs::read_to_string(directory.0.join("settings 한글.txt")).unwrap(),
        "mode = current\n"
    );
    assert!(
        fs::read_to_string(directory.0.join("greeting.txt"))
            .unwrap()
            .contains("purple")
    );
    drop(subscription);
}
