use super::{ChangeView, CommitPanel, DiffRequested, Group, data};
use gpui_kit::component::h_flex;
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription,
    TestAppContext, VisualTestContext, Window, div, px, size,
};
use gpui_kit::{
    base::Root,
    test::{TestQueryExt, TestWindowExt},
};

struct Review {
    panel: Entity<CommitPanel>,
    diff: Entity<ChangeView>,
    _subscription: Subscription,
}

#[gpui_kit::test]
fn commit_panel_scrollbars_stay_at_viewport_edges_while_scrolling(cx: &mut TestAppContext) {
    let name =
        "src/a-very-long-directory-name/a-very-long-component-file-name-with-unicode-한글.tsx";
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(240.), px(500.)), |window, cx| {
        let panel = cx.new(|cx| {
            let mut panel = CommitPanel::new(window, cx);
            panel.status = Some(data::Status {
                root: std::env::temp_dir(),
                changes: (0..40)
                    .map(|index| data::Change {
                        path: format!("{index}/{name}"),
                        previous: None,
                        status: 'M',
                        group: Group::Unstaged,
                        conflict: false,
                    })
                    .collect(),
            });
            panel
        });
        Root::new(panel, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let viewport = window.find("changed-files").bounds();
        let scrollbars = window.find("commit-scrollbars").bounds();
        let commit_button = window.find("commit-changes").bounds();
        assert_eq!(scrollbars, viewport);
        let before = window
            .find_by_label(&format!("Unstaged: 0/{name}"))
            .bounds();
        assert!(before.right() > px(240.));
        window.scroll(
            "changed-files",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(-250.), px(0.))),
            cx,
        );
        window.render_frame(cx);
        assert_eq!(window.find("changed-files").bounds(), viewport);
        assert_eq!(window.find("commit-scrollbars").bounds(), viewport);
        assert_eq!(window.find("commit-changes").bounds(), commit_button);
        window.scroll(
            "changed-files",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-150.))),
            cx,
        );
        window.render_frame(cx);
        assert_eq!(window.find("commit-scrollbars").bounds(), viewport);
        assert!(
            window
                .find_by_label(&format!("Unstaged: 0/{name}"))
                .bounds()
                .top()
                < before.top()
        );
        assert!(
            window
                .find_by_label(&format!("Unstaged: 0/{name}"))
                .bounds()
                .left()
                < before.left()
        );
    })
    .unwrap();
}
impl Render for Review {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .child(div().w(px(240.)).h_full().child(self.panel.clone()))
            .child(div().flex_1().min_w_0().h_full().child(self.diff.clone()))
    }
}
#[gpui_kit::test]
fn panel_opens_correct_split_diff_and_refreshes_files(cx: &mut TestAppContext) {
    let directory = data::tests::repository();
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(1000.), px(500.)), |window, cx| {
        let review = cx.new(|cx| {
            let panel = cx.new(|cx| CommitPanel::new(window, cx));
            panel.update(cx, |panel, cx| {
                panel.set_directory(directory.0.clone(), window, cx)
            });
            let diff = cx.new(ChangeView::new);
            let subscription = cx.subscribe(
                &panel,
                |this: &mut Review, _, request: &DiffRequested, cx| {
                    this.diff
                        .update(cx, |view, cx| view.open(request.clone(), cx));
                },
            );
            Review {
                panel,
                diff,
                _subscription: subscription,
            }
        });
        Root::new(review, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    cx.run_until_parked();
    for group in [Group::Staged, Group::Unstaged] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("commit-panel").visible());
            window
                .within(group.name())
                .click(("change-file", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("diff-title").value(),
                Some(format!("file.txt · {}", group.name()).as_str())
            );
            assert!(window.find("diff-body").visible());
            assert!(window.try_find("diff-error").is_none());
            let left = window.within(("old", 1usize)).find("source").bounds();
            let right = window.within(("new", 1usize)).find("source").bounds();
            assert!(left.right() <= right.left());
            let tree = window.debug_a11y_tree_json().unwrap();
            assert!(tree.contains(if group == Group::Staged {
                "original"
            } else {
                "working"
            }));
        })
        .unwrap();
    }
    std::fs::write(directory.0.join("new.txt"), "untracked\n").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("refresh-changes", cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Unstaged: new.txt").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn checkboxes_bulk_stage_commit_and_delete_confirmation_work(cx: &mut TestAppContext) {
    use super::OperationRequested;
    use crate::git::tests::git;
    use gpui_kit::component::WindowExt;
    let directory = data::tests::repository();
    git(&directory, &["config", "user.name", "Test"]);
    git(&directory, &["config", "user.email", "test@example.test"]);
    git(&directory, &["config", "commit.gpgsign", "false"]);
    git(&directory, &["config", "core.hooksPath", ""]);
    std::fs::write(directory.0.join("new.txt"), "new file").unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let mut subscription = None;
    let handle = cx.open_window(size(px(320.), px(600.)), |window, cx| {
        let panel = cx.new(|cx| CommitPanel::new(window, cx));
        subscription = Some(panel.update(cx, |_, cx| {
            cx.subscribe_in(
                &cx.entity(),
                window,
                |this, _, event: &OperationRequested, window, cx| {
                    this.run(event.clone(), window, cx)
                },
            )
        }));
        panel.update(cx, |panel, cx| {
            panel.set_directory(directory.0.clone(), window, cx)
        });
        view = Some(panel.clone());
        Root::new(panel, window, cx)
    });
    let panel = view.unwrap();
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.within("Unstaged").click(("check-file", 1usize), cx);
        assert_eq!(panel.read(cx).checked.len(), 1);
        assert!(
            panel.read(cx).selected.is_none(),
            "Checking must not open a diff"
        );
        window.render_frame(cx);
        window
            .within("Unstaged")
            .right_click("change-group-header", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("Add to stage")
        );
        window.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(git(&directory, &["diff", "--cached", "--name-only"]).contains("new.txt"));
    assert_eq!(
        git(&directory, &["show", ":file.txt"]),
        "same\nstaged\nend\n"
    );
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.message.update(cx, |input, cx| {
                input.set_value("From the panel", window, cx)
            })
        });
        window.render_frame(cx);
        window.click("commit-changes", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        git(&directory, &["log", "-1", "--format=%s"]).trim(),
        "From the panel"
    );
    assert!(panel.read_with(cx, |panel, cx| panel.message.read(cx).value().is_empty()));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window
            .within("Unstaged")
            .right_click(("change-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(2usize).label(),
            Some("Delete")
        );
        window.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(directory.0.join("file.txt").exists());
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(directory.0.join("file.txt").exists());
    cx.update_window(handle.into(), |_, window, cx| {
        let change = panel.read(cx).status.as_ref().unwrap().changes[0].clone();
        panel.update(cx, |panel, cx| panel.confirm_delete(change, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!directory.0.join("file.txt").exists());
    for width in [160., 240.] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(600.)));
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let button = window.find("commit-push").bounds();
            assert!(
                button.right() <= px(width),
                "Commit buttons must fit the sidebar"
            );
            assert!(button.bottom() <= px(600.));
        })
        .unwrap();
    }
    drop(subscription);
}

#[gpui_kit::test]
fn repository_dropdown_scopes_changes_drafts_and_operations(cx: &mut TestAppContext) {
    use crate::git::{repositories::tests::multiple_repositories, tests::git};
    let (project, alpha, beta) = multiple_repositories();
    std::fs::write(alpha.join("alpha.txt"), "alpha change").unwrap();
    std::fs::write(beta.join("beta.txt"), "beta change").unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let mut subscription = None;
    let handle = cx.open_window(size(px(240.), px(600.)), |window, cx| {
        let panel = cx.new(|cx| CommitPanel::new(window, cx));
        subscription = Some(panel.update(cx, |_, cx| {
            cx.subscribe_in(
                &cx.entity(),
                window,
                |this, _, request: &super::OperationRequested, window, cx| {
                    this.run(request.clone(), window, cx);
                },
            )
        }));
        panel.update(cx, |panel, cx| {
            panel.set_directory(project.0.clone(), window, cx)
        });
        view = Some(panel.clone());
        Root::new(panel, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let view = view.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Unstaged: alpha.txt").visible());
        assert!(window.try_find_by_label("Unstaged: beta.txt").is_none());
        assert!(window.find("commit-repository").bounds().right() <= px(240.));
        view.update(cx, |panel, cx| {
            panel
                .message
                .update(cx, |input, cx| input.set_value("alpha draft", window, cx));
            panel.checked.insert((Group::Unstaged, "alpha.txt".into()));
        });
        window.click("commit-repository", cx);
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
        assert!(view.read(cx).status.is_none());
        assert!(view.read(cx).checked.is_empty());
        assert!(view.read(cx).message.read(cx).value().is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Unstaged: beta.txt").visible());
        assert_eq!(view.read(cx).status.as_ref().unwrap().root, beta);
        view.update(cx, |panel, cx| {
            panel
                .message
                .update(cx, |input, cx| input.set_value("beta draft", window, cx));
            panel.request(
                super::Operation::Stage(panel.status.as_ref().unwrap().changes.clone()),
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        git(&project, &["-C", "beta", "diff", "--cached", "--name-only"]).trim(),
        "beta.txt"
    );
    assert!(
        git(
            &project,
            &["-C", "alpha", "diff", "--cached", "--name-only"]
        )
        .is_empty()
    );
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |panel, cx| {
            panel.select_repository(alpha.clone(), window, cx)
        });
        assert_eq!(
            view.read(cx).message.read(cx).value().as_str(),
            "alpha draft"
        );
        // Cancel this pending load by switching immediately back.
        view.update(cx, |panel, cx| {
            panel.select_repository(beta.clone(), window, cx)
        });
        assert_eq!(
            view.read(cx).message.read(cx).value().as_str(),
            "beta draft"
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).status.as_ref().unwrap().root, beta);
        assert!(window.find_by_label("Staged: beta.txt").visible());
        view.update(cx, |panel, cx| {
            panel.set_directory(alpha.clone(), window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("commit-repository").is_none());
        assert!(window.find_by_label("Unstaged: alpha.txt").visible());
        assert!(view.read(cx).message.read(cx).value().is_empty());
    })
    .unwrap();
    drop(subscription);
}
