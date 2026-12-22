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
    use gpui_kit::{MouseButton, point, test::TestEventExt};

    let directory = repository();
    let non_repository = TestDirectory::new();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(1000.), px(400.)), |window, cx| {
        let log = cx.new(|cx| GitLog::new(window, cx));
        log.update(cx, |log, cx| log.set_directory(directory.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let view = view.unwrap();
    let mut details_width = px(0.);
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("git-log").visible());
        assert!(window.find("commit-details").visible());
        let details = window.find("commit-details").bounds();
        let start = point(details.left(), details.top() + px(60.));
        let end = start - point(px(120.), px(0.));
        window.pointer_down(start, MouseButton::Left, cx);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);
        details_width = window.find("commit-details").bounds().size.width;
        assert!(details_width > details.size.width + px(100.));
        assert_eq!(view.read(cx).selected, Some(0));
        assert_eq!(window.find("commit-message").value(), Some("Merge feature"));
        assert_eq!(
            window.find("commit-branches").value(),
            Some("In 1 branch: main")
        );
        assert!(window.find("git-log-settings").visible());
        assert!(!view.read(cx).long_edges);
        window.click("git-log-settings", cx);
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("Long Edges")
        );
        window.within("popup-menu").click(0usize, cx);
        assert!(view.read(cx).long_edges);
        window.render_frame(cx);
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
        assert_eq!(
            window.find("commit-details").bounds().size.width,
            details_width
        );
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
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("commit-details").bounds().size.width,
            details_width
        );
    })
    .unwrap();
    cx.simulate_window_resize(handle.into(), size(px(480.), px(200.)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("git-log").bounds().size,
            size(px(480.), px(200.))
        );
        assert!(window.find("refresh-git-log").bounds().right() <= px(480.));
        let details = window.find("commit-details").bounds();
        let history = window.find("git-history-pane").bounds();
        assert!(details.size.width >= px(180.));
        assert!(history.size.width >= px(160.));
        assert!(details.right() <= px(480.));
        assert!(history.right() <= details.left());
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
        let log = cx.new(|cx| GitLog::new(window, cx));
        subscription = Some(log.update(cx, |_, cx| {
            cx.subscribe_in(
                &cx.entity(),
                window,
                |this, _, request: &super::GitAction, window, cx| {
                    this.begin_operation(request.clone(), window, cx)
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
        let incoming = history
            .commits
            .iter()
            .position(|c| c.id == request.tip)
            .unwrap();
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
        assert_eq!(
            window.within("popup-menu").find(3usize).label(),
            Some("Cherry-pick")
        );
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

#[gpui_kit::test]
fn cherry_pick_menu_resolves_conflicts_and_resumes_after_closing(cx: &mut TestAppContext) {
    let (directory, request) = super::merge::tests::repository();
    cx.update(gpui_kit::init);
    let mut subscription = None;
    let mut view = None;
    let handle = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
        let log = cx.new(|cx| GitLog::new(window, cx));
        subscription = Some(log.update(cx, |_, cx| {
            cx.subscribe_in(
                &cx.entity(),
                window,
                |this, _, action: &super::GitAction, window, cx| {
                    this.begin_operation(action.clone(), window, cx);
                },
            )
        }));
        log.update(cx, |log, cx| log.set_directory(directory.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let index = view
            .read(cx)
            .history
            .as_ref()
            .unwrap()
            .commits
            .iter()
            .position(|commit| commit.id == request.tip)
            .unwrap();
        window.right_click(("commit", index), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(2usize).label(),
            Some("Cherry-pick")
        );
        window.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("merge-dialog").visible());
        assert_eq!(
            window.find("complete-merge").label(),
            Some("Complete Cherry-pick")
        );
        assert_eq!(window.find("complete-merge").disabled(), Some(true));
        window.click("close-merge", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("resume-merge").label(),
            Some("Resolve cherry-pick…")
        );
        // Reloading the log must detect the pending operation from Git, not dialog memory.
        view.update(cx, |log, cx| {
            log.merge_dialog = None;
            log.refresh(cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("resume-merge", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click(("resolve-file", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("conflict-resolver").visible());
            window.click("use-theirs-block", cx);
            window.click("apply-resolution", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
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
            Some("No cherry-pick in progress. No unresolved conflicts.")
        );
    })
    .unwrap();
    assert_eq!(
        git(&directory, &["rev-parse", "HEAD^"]).trim(),
        request.head
    );
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%s"]).trim(),
        "Incoming changes"
    );
    assert!(git(&directory, &["status", "--porcelain"]).is_empty());
    drop(subscription);
}

#[gpui_kit::test]
fn merge_commit_cherry_pick_menu_selects_the_requested_parent(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    let directory = repository();
    let selected = Rc::new(RefCell::new(None));
    let mut subscription = None;
    let mut view = None;
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
        let log = cx.new(|cx| GitLog::new(window, cx));
        let selected = selected.clone();
        subscription = Some(log.update(cx, |_, cx| {
            cx.subscribe(&cx.entity(), move |_, _, action: &super::GitAction, _| {
                if let super::GitAction::CherryPick(request) = action {
                    *selected.borrow_mut() = Some(request.clone());
                }
            })
        }));
        log.update(cx, |log, cx| log.set_directory(directory.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.right_click(("commit", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("Cherry-pick")
        );
        window.within("popup-menu").click(0usize, cx);
        let parent = &view.read(cx).history.as_ref().unwrap().commits[0].parents[1];
        assert_eq!(
            window.within("submenu").find(1usize).label(),
            Some(format!("Relative to parent 2 ({})", &parent[..8]).as_str())
        );
        window.within("submenu").click(1usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(selected.borrow().as_ref().unwrap().mainline, Some(2));
    drop(subscription);
}

#[gpui_kit::test]
fn repository_dropdown_switches_history_and_keeps_selection_on_refresh(cx: &mut TestAppContext) {
    let (project, alpha, beta) = super::repositories::tests::multiple_repositories();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(480.), px(300.)), |window, cx| {
        let log = cx.new(|cx| GitLog::new(window, cx));
        log.update(cx, |log, cx| log.set_directory(project.0.clone(), cx));
        view = Some(log.clone());
        Root::new(log, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).directory.as_ref(), Some(&alpha));
        assert_eq!(window.find("commit-message").value(), Some("alpha"));
        assert!(window.find("refresh-git-log").bounds().right() <= px(480.));
        window.click("git-log-repository", cx);
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("alpha")
        );
        assert_eq!(
            window.within("popup-menu").find(1usize).label(),
            Some("beta")
        );
        window.within("popup-menu").click(1usize, cx);
        assert!(view.read(cx).history.is_none());
        assert!(view.read(cx).files.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).directory.as_ref(), Some(&beta));
        assert_eq!(window.find("commit-message").value(), Some("beta"));
        window.click("refresh-git-log", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |log, _| log.directory.clone()),
        Some(beta)
    );
    // Switching again before the first load completes must not publish stale history.
    view.update(cx, |log, cx| {
        log.select_repository(alpha.clone(), cx);
        log.set_directory(project.0.join("beta"), cx);
    });
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("git-log-repository").is_none());
        assert_eq!(window.find("commit-message").value(), Some("beta"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn filtering_rebuilds_graph_without_hidden_branch_lanes(cx: &mut TestAppContext) {
    let directory = repository();
    let mut history = super::history::read_history(&directory.0).unwrap();
    let root = history
        .commits
        .iter()
        .find(|c| c.parents.is_empty())
        .unwrap()
        .clone();
    let mut other = root;
    other.id = "a".repeat(40);
    other.parents = vec![history.commits.last().unwrap().id.clone()];
    other.author = "Other Author <other@example.test>".into();
    history.commits.insert(0, other);
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let log = cx.new(|cx| GitLog::new(window, cx));
        log.update(cx, |log, cx| {
            log.history = Some(history);
            log.apply_filters();
            let all_width = log.lanes;
            log.set_branch_filter(Some("refs/heads/main".into()), cx);
            assert!(log.lanes < all_width);
            assert_eq!(log.rows.len(), log.filtered_rows.len());
            log.set_author_filter(Some("Other Author".into()), cx);
            assert!(log.rows.is_empty());
            assert_eq!(log.lanes, 1);
            log.set_author_filter(None, cx);
            log.set_branch_filter(Some("refs/heads/missing".into()), cx);
            assert!(log.branch_filter.is_none());
            assert_eq!(log.lanes, all_width);
        });
        Root::new(log, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
}
