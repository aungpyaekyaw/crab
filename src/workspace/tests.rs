use super::Workspace;
use crate::menu::{self, OpenDirectory};
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};

#[gpui_kit::test]
fn double_shift_search_scrolls_opens_a_path_and_escape_closes_it(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, component::WindowExt, test::TestEventExt};
    use std::{fs, time::Duration};
    cx.executor().allow_parking();
    let directory = crate::test_support::TestDirectory::new();
    fs::create_dir_all(directory.0.join("src/test")).unwrap();
    let example = directory.0.join("src/test/example.ts");
    fs::write(
        &example,
        (1..=60)
            .map(|line| format!("// line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    for i in 0..12 {
        fs::write(directory.0.join(format!("item-{i:02}.txt")), "sample").unwrap();
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let mut workspace = None;
    let handle = cx.open_window(size(px(1000.), px(800.)), |window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        view.update(cx, |workspace, _| {
            workspace.project_root = Some(directory.0.clone())
        });
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    let workspace = workspace.unwrap();
    let double_shift = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        for _ in 0..2 {
            window.change_modifiers(
                Modifiers {
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
            window.change_modifiers(Modifiers::default(), cx);
        }
    };
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        double_shift(window, cx);
    })
    .unwrap();
    let wait_for_results = |cx: &mut TestAppContext| {
        for _ in 0..200 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            let ready = cx
                .update_window(handle.into(), |_, window, cx| {
                    window.render_frame(cx);
                    window
                        .try_find("project-search-status")
                        .and_then(|row| row.value().map(|value| value.contains("results")))
                        .unwrap_or(false)
                })
                .unwrap();
            if ready {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let status = cx
            .update_window(handle.into(), |_, window, cx| {
                (
                    window.has_active_dialog(cx),
                    window
                        .try_find("project-search-status")
                        .and_then(|row| row.value().map(str::to_owned)),
                )
            })
            .unwrap();
        panic!("Search did not produce results: {status:?}");
    };
    wait_for_results(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        let list = window.find("project-search-list").bounds();
        assert_eq!(list.size.height, px(8. * 48.));
        let popup = window.find("project-search").bounds();
        assert!((popup.center().x - px(500.)).abs() < px(2.));
        for _ in 0..10 {
            window.press("down", cx);
        }
        window.render_frame(cx);
        assert!(window.find(("project-search-result", 10usize)).visible());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("/src/test/example.ts:54", cx);
    })
    .unwrap();
    wait_for_results(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        let status = window.find("project-search-status");
        assert!(
            status.value().unwrap().starts_with("1 results"),
            "{:?}",
            status.value()
        );
        assert_eq!(
            window.find_by_label("Search project").value(),
            Some("/src/test/example.ts:54")
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert!(
            workspace
                .read(cx)
                .editor
                .read(cx)
                .codex_context(cx)
                .unwrap()
                .contains("src/test/example.ts")
        );
        double_shift(window, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert!(window.try_find("project-search").is_none());
        window.dispatch_action(Box::new(crate::menu::ReplaceInFile), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("replace-all").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn project_and_commit_share_a_draggable_sidebar(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, point, test::TestEventExt};
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let edge = window.find("project-panel").bounds().right();
        let start = point(edge, px(180.));
        let end = point(edge + px(120.), px(180.));
        window.pointer_down(start, MouseButton::Left, cx);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);
        let width = window.find("project-panel").bounds().size.width;
        assert!(width > px(300.), "{width:?}");
        window.within("sidebar-tabs").click(1usize, cx);
        window.render_frame(cx);
        assert_eq!(window.find("commit-panel").bounds().size.width, width);
    })
    .unwrap();
}

#[gpui_kit::test]
fn codex_sidebar_fits_and_can_be_hidden(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(crate::menu::ShowCodex), cx)
    })
    .unwrap();
    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(700.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let panel = window.find("codex-panel").bounds();
            assert!(panel.left() >= px(0.));
            assert_eq!(panel.right(), viewport.width);
            assert_eq!(panel.bottom(), window.find("status-bar").bounds().top());
            assert_eq!(window.find("status-bar").bounds().bottom(), viewport.height);
            assert!(window.find("codex-send").bounds().bottom() <= viewport.height);
            assert!(window.find("editor-area").bounds().right() <= panel.left());
        })
        .unwrap();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("codex-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("codex-panel").is_none());
        assert!(window.find("project-panel").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn claude_sidebar_fits_replaces_codex_and_can_be_hidden(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(crate::menu::ShowCodex), cx);
        window.dispatch_action(Box::new(crate::menu::ShowClaude), cx);
    })
    .unwrap();
    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(700.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("codex-panel").is_none());
            let panel = window.find("claude-panel").bounds();
            assert!(panel.left() >= px(0.));
            assert_eq!(panel.right(), viewport.width);
            assert_eq!(panel.bottom(), window.find("status-bar").bounds().top());
            assert!(window.find("claude-send").bounds().bottom() <= viewport.height);
            assert!(window.find("editor-area").bounds().right() <= panel.left());
        })
        .unwrap();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("claude-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("claude-panel").is_none());
        assert!(window.find("project-panel").visible());
        window.dispatch_action(Box::new(crate::menu::ShowCodex), cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("codex-panel").visible());
        assert!(window.try_find("claude-panel").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn agent_sidebar_tabs_keep_drafts_and_width_when_switching_and_reopened(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, point, test::TestEventExt};
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(crate::menu::ShowCodex), cx);
    })
    .unwrap();
    let width = cx
        .update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let panel = window.find("codex-panel").bounds();
            let start = point(panel.left(), px(180.));
            let end = point(panel.left() - px(100.), px(180.));
            window.pointer_down(start, MouseButton::Left, cx);
            window.pointer_move(end, Some(MouseButton::Left), cx);
            window.pointer_up(end, MouseButton::Left, cx);
            window.render_frame(cx);
            let width = window.find("codex-panel").bounds().size.width;
            assert!(width > panel.size.width + px(80.), "{width:?}");
            window.click("codex-close", cx);
            width
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_action(Box::new(crate::menu::ShowCodex), cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("codex-panel").bounds().size.width, width);
        for (index, label, panel, draft) in [
            (0usize, "Message Codex", "codex-panel", "Codex draft"),
            (1usize, "Message Claude", "claude-panel", "Claude draft"),
        ] {
            window.within("agent-tabs").click(index, cx);
            window.render_frame(cx);
            let bounds = window.find(panel).bounds();
            assert_eq!(bounds.size.width, width);
            assert!(window.within("agent-tabs").find(0usize).bounds().bottom() <= bounds.top());
            assert_eq!(bounds.bottom(), window.find("status-bar").bounds().top());
            let prompt = window.find_by_label(label).bounds().center();
            window.pointer_down(prompt, MouseButton::Left, cx);
            window.pointer_up(prompt, MouseButton::Left, cx);
            window.input(draft, cx);
        }
        for (index, label, panel, hidden, draft) in [
            (
                0usize,
                "Message Codex",
                "codex-panel",
                "claude-panel",
                "Codex draft",
            ),
            (
                1usize,
                "Message Claude",
                "claude-panel",
                "codex-panel",
                "Claude draft",
            ),
        ] {
            window.within("agent-tabs").click(index, cx);
            window.render_frame(cx);
            assert_eq!(window.find(panel).bounds().size.width, width);
            assert!(window.try_find(hidden).is_none());
            assert_eq!(window.find_by_label(label).value(), Some(draft));
        }
        window.click("claude-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("agent-sidebar").is_none());
        window.dispatch_action(Box::new(crate::menu::ShowClaude), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("claude-panel").bounds().size.width, width);
        assert_eq!(
            window.find_by_label("Message Claude").value(),
            Some("Claude draft")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn workspace_fills_the_window_after_resize(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        Root::new(view, window, cx)
    });

    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let workspace = window.find("workspace");
            assert!(workspace.visible());
            assert_eq!(workspace.bounds().size, viewport);
            let panel = window.find("project-panel").bounds();
            let editor = window.find("editor-area").bounds();
            assert_eq!(panel.origin.x, workspace.bounds().origin.x);
            assert!(panel.size.width >= px(160.) && panel.size.width <= px(600.));
            assert_eq!(editor.origin.x, panel.right());
            assert_eq!(editor.right(), workspace.bounds().right());
            let terminal = window.find("terminal-dock").bounds();
            assert!(terminal.size.height >= px(120.));
            assert!(panel.size.height >= px(100.));
            assert!(terminal.top() >= editor.bottom());
            let status = window.find("status-bar").bounds();
            assert_eq!(terminal.bottom(), status.top());
            assert_eq!(status.bottom(), workspace.bounds().bottom());
            assert_eq!(status.size.height, px(24.));
            assert_eq!(terminal.size.width, viewport.width);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn git_log_action_uses_the_open_project_and_switching_back_keeps_the_terminal(
    cx: &mut TestAppContext,
) {
    let directory = crate::test_support::TestDirectory::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let handle = cx.add_window(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        Root::new(workspace, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(OpenDirectory), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(vec![directory.0.clone()]));
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_action(Box::new(crate::menu::ShowGitLog), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("git-log").visible());
        assert!(window.find("git-error").visible());
        assert!(window.try_find("terminal-dock").is_none());
        window.within("tool-tabs").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("terminal-dock").visible());
        assert!(window.find_by_label("Terminal 1").visible());
        assert!(window.try_find("git-log").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn open_directory_action_reaches_project_panel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_action(Box::new(OpenDirectory), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![env!("CARGO_MANIFEST_DIR").into()]));
    cx.run_until_parked();

    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Cargo.toml").visible());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-o"
            } else {
                "ctrl-o"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn nested_project_file_opens_editor_and_window_blur_saves_without_losing_conflicts(
    cx: &mut TestAppContext,
) {
    use crate::test_support::TestDirectory;
    use gpui_kit::{MouseButton, test::TestEventExt};
    use std::fs;

    let directory = TestDirectory::new();
    fs::create_dir_all(directory.0.join("src/deep")).unwrap();
    fs::write(directory.0.join("root.txt"), "root file").unwrap();
    let path = directory.0.join("src/deep/notes.txt");
    fs::write(&path, "original").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    cx.update(|window, cx| {
        window.activate_window();
        window.render_frame(cx);
        window.dispatch_action(Box::new(OpenDirectory), cx);
    });
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(vec![directory.0.clone()]));
    cx.run_until_parked();
    for folder in ["src", "deep"] {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find_by_label(folder).bounds().center();
            window.pointer_down(row, MouseButton::Left, cx);
            window.pointer_up(row, MouseButton::Left, cx);
        });
        cx.run_until_parked();
    }
    cx.update(|window, cx| {
        window.render_frame(cx);
        let row = window.find_by_label("notes.txt").bounds().center();
        window.pointer_down(row, MouseButton::Left, cx);
        window.pointer_up(row, MouseButton::Left, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("File contents").visible());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("saved on terminal focus", cx);
    });
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.within("terminal-tabs").click(0usize, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "saved on terminal focus"
    );
    cx.update(|window, cx| {
        window.render_frame(cx);
        let input = window.find_by_label("File contents").bounds().center();
        window.pointer_down(input, MouseButton::Left, cx);
        window.pointer_up(input, MouseButton::Left, cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("saved on window blur", cx);
    });
    cx.run_until_parked();
    cx.deactivate_window();
    assert_eq!(fs::read_to_string(&path).unwrap(), "saved on window blur");
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("unsaved conflict", cx);
    });
    cx.run_until_parked();
    fs::write(&path, "external edit").unwrap();
    assert!(!cx.simulate_close());
    assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find(("editor-log-message", 0usize)).visible());
    });
    fs::write(&path, "saved on window blur").unwrap();
    assert!(cx.simulate_close());
    assert_eq!(fs::read_to_string(&path).unwrap(), "unsaved conflict");
    assert_eq!(
        fs::read_to_string(directory.0.join("root.txt")).unwrap(),
        "root file"
    );
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("close-tab", 0usize), cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-o"
            } else {
                "ctrl-o"
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn editor_errors_open_the_log_and_survive_switching_tabs(cx: &mut TestAppContext) {
    let directory = crate::test_support::TestDirectory::new();
    cx.update(gpui_kit::init);
    let mut workspace = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    let workspace = workspace.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        workspace.read(cx).editor.clone().update(cx, |editor, cx| {
            editor.open_file(&directory.0.join("missing.txt"), window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("editor-log").visible());
        assert!(window.try_find("open-error").is_none());
        assert!(
            window
                .find(("editor-log-message", 0usize))
                .value()
                .unwrap()
                .contains("missing.txt")
        );
        window.within("tool-tabs").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("terminal-dock").visible());
        window.within("tool-tabs").click(2usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(("editor-log-message", 0usize)).visible());
        window.click("clear-editor-log", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("editor-log").visible());
        assert!(
            cx.global::<crate::editor_log::EditorLog>()
                .entries
                .is_empty()
        );
        assert!(window.try_find(("editor-log-message", 0usize)).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn language_service_startup_errors_reach_the_bottom_log(cx: &mut TestAppContext) {
    use crate::settings::Settings;
    let directory = crate::test_support::TestDirectory::new();
    let path = directory.0.join("example.ts");
    std::fs::write(&path, "const a = 1;").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::language_services::init(cx);
        let mut settings = Settings::load(directory.0.join("settings.json"));
        settings.config.typescript.command =
            directory.0.join("missing-server").display().to_string();
        settings.config.eslint.enabled = false;
        settings.config.tailwind.enabled = false;
        cx.set_global(settings);
    });
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        view.read(cx)
            .editor
            .clone()
            .update(cx, |editor, cx| editor.open_file(&path, window, cx));
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let log = cx.global::<crate::editor_log::EditorLog>();
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].source, "TypeScript");
        assert!(window.find("editor-log").visible());
        assert!(
            window
                .find(("editor-log-message", 0usize))
                .value()
                .unwrap()
                .contains("Could not start TypeScript")
        );
        assert!(window.try_find("language-service-status").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn commit_files_and_diffs_share_tabs_and_update_the_status_path(cx: &mut TestAppContext) {
    use std::{fs, process::Command};
    let directory = crate::test_support::TestDirectory::new();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&directory.0)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.test",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--initial-branch=main", "--template="]);
    let path = directory.0.join("changed.txt");
    let other = directory.0.join("normal.txt");
    fs::write(&path, "original\n").unwrap();
    fs::write(&other, "normal file\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "Initial"]);
    fs::write(&path, "staged\n").unwrap();
    git(&["add", "changed.txt"]);
    fs::write(&path, "working\n").unwrap();
    cx.update(gpui_kit::init);
    let mut workspace = None;
    let handle = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
        let view = cx.new(|cx| project_workspace(window, cx));
        view.update(cx, |workspace, cx| {
            workspace.commit_visible = true;
            workspace.commit_panel.update(cx, |panel, cx| {
                panel.set_directory(directory.0.clone(), window, cx)
            });
            workspace
                .editor
                .update(cx, |editor, cx| editor.open_file(&other, window, cx));
        });
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    let workspace = workspace.unwrap();
    cx.run_until_parked();
    let assert_path =
        |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, path: &std::path::Path| {
            window.render_frame(cx);
            assert_eq!(
                window.find("current-file-path").value(),
                Some(path.canonicalize().unwrap().to_str().unwrap())
            );
            assert!(
                window.find("current-file-path").bounds().left()
                    >= window.find("current-branch").bounds().right()
            );
        };
    cx.update_window(handle.into(), |_, window, cx| {
        assert_path(window, cx, &other);
        window.within("Unstaged").click(("change-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        assert_path(window, cx, &path);
        assert!(window.within("file-tabs").find(0usize).visible());
        assert!(window.find("diff-body").visible());
        assert_eq!(
            window.find("diff-title").value(),
            Some("changed.txt · Unstaged")
        );
        window.within("file-tabs").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        assert_path(window, cx, &other);
        assert!(window.find_by_label("File contents").visible());
        window
            .within("Unstaged")
            .right_click(("change-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(1usize).label(),
            Some("Edit file")
        );
        window.within("popup-menu").click(1usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        assert_path(window, cx, &path);
        assert!(window.find_by_label("File contents").visible());
        assert!(
            workspace
                .read(cx)
                .editor
                .read(cx)
                .codex_context(cx)
                .unwrap()
                .ends_with("working\n")
        );
        window.within("Staged").click(("change-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("diff-title").value(),
            Some("changed.txt · Staged")
        );
        assert!(window.within("file-tabs").find(3usize).visible());
        window.within("Unstaged").click(("change-file", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("diff-title").value(),
            Some("changed.txt · Unstaged")
        );
        assert!(
            window.within("file-tabs").try_find(4usize).is_none(),
            "Reopening a diff must reuse its tab"
        );
        window.click("close-diff", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("File contents").visible());
        assert!(window.within("file-tabs").try_find(3usize).is_none());
        // Closing a background file keeps the active working copy and its path.
        window.click(("close-tab", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        assert_path(window, cx, &path);
        window.click(("close-tab", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("close-tab", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("current-file-path").value().unwrap_or(""), "");
        assert!(window.try_find(("close-tab", 0usize)).is_none());
    })
    .unwrap();
}

fn project_workspace(
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<Workspace>,
) -> Workspace {
    let mut workspace = Workspace::new(window, cx);
    workspace.project_root = Some(env!("CARGO_MANIFEST_DIR").into());
    workspace
}

#[gpui_kit::test]
fn welcome_handles_empty_history_cancel_errors_and_opening(cx: &mut TestAppContext) {
    let directory = crate::test_support::TestDirectory::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let handle = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("welcome-screen").visible());
            assert!(window.find("welcome-empty").visible());
            assert!(window.try_find("terminal-dock").is_none());
            let button = window.find("welcome-open-project").bounds();
            assert!(button.right() <= viewport.width);
            assert!(button.bottom() <= viewport.height);
        })
        .unwrap();
    }
    for selection in [
        None,
        Some(directory.0.join("missing")),
        Some(directory.0.clone()),
    ] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.click("welcome-open-project", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| selection.clone().map(|path| vec![path]));
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            if selection == Some(directory.0.clone()) {
                assert!(window.try_find("welcome-screen").is_none());
                assert!(window.find("project-panel").visible());
                assert_eq!(
                    cx.global::<crate::recent_projects::RecentProjects>().paths,
                    vec![directory.0.canonicalize().unwrap()]
                );
            } else {
                assert!(window.find("welcome-screen").visible());
                assert_eq!(
                    window.try_find("welcome-error").is_some(),
                    selection.is_some()
                );
                assert!(
                    cx.global::<crate::recent_projects::RecentProjects>()
                        .paths
                        .is_empty()
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn welcome_reopens_saved_projects_and_reports_missing_folders(cx: &mut TestAppContext) {
    use crate::recent_projects::RecentProjects;
    let directory = crate::test_support::TestDirectory::new();
    let project = directory.0.join("example-project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("hello.txt"), "hello").unwrap();
    let missing = directory.0.join("removed-project");
    std::fs::create_dir(&missing).unwrap();
    let path = directory.0.join("recent-projects.json");
    let mut recent = RecentProjects::load(path.clone());
    recent.remember(project.clone()).unwrap();
    recent.remember(missing.clone()).unwrap();
    std::fs::remove_dir(&missing).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(RecentProjects::load(path.clone()));
    });
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find_by_label(&format!(
                    "Open example-project, {}",
                    project.canonicalize().unwrap().display()
                ))
                .visible()
        );
        window.click(("recent-project", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find("welcome-error")
                .value()
                .unwrap()
                .contains("removed-project")
        );
        window.click(("recent-project", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("welcome-screen").is_none());
        assert!(window.find_by_label("hello.txt").visible());
        assert_eq!(
            RecentProjects::load(path.clone()).paths[0],
            project.canonicalize().unwrap()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn project_operations_create_open_files_and_delete_folders_only_after_saving(
    cx: &mut TestAppContext,
) {
    use crate::project::{ProjectOperation, ProjectOperationRequested};
    use gpui_kit::test::TestEventExt;
    use std::fs;

    let directory = crate::test_support::TestDirectory::new();
    fs::create_dir(directory.0.join("folder")).unwrap();
    let original = directory.0.join("folder/original.txt");
    fs::write(&original, "original").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let mut workspace = None;
    let handle = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        view.update(cx, |workspace, cx| {
            workspace.open_project(Some(directory.0.clone()), cx)
        });
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    let workspace = workspace.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let point = window.find_by_label("folder").bounds().center();
        window.pointer_down(point, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(point, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let request = |operation, cx: &mut TestAppContext| {
        workspace.update(cx, |workspace, cx| {
            workspace.project_panel.update(cx, |_, cx| {
                cx.emit(ProjectOperationRequested {
                    root: directory.0.clone(),
                    operation,
                })
            });
        });
        cx.run_until_parked();
    };
    request(
        ProjectOperation::NewFile {
            directory: directory.0.join("folder"),
            name: "new.txt".into(),
        },
        cx,
    );
    let created = directory.0.join("folder/new.txt");
    assert!(created.is_file());
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(
            workspace.editor.read(cx).active_path(cx),
            Some(created.canonicalize().unwrap())
        );
        assert!(!workspace.project_panel.read(cx).busy());
    });
    cx.update_window(handle.into(), |_, window, cx| {
        workspace.update(cx, |workspace, cx| {
            workspace.editor.update(cx, |editor, cx| {
                editor.open_file(&original, window, cx);
            })
        });
        window.render_frame(cx);
        assert!(window.find_by_label("new.txt").visible());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("unsaved", cx);
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&original, "external change").unwrap();
    request(ProjectOperation::Delete(directory.0.join("folder")), cx);
    assert_eq!(fs::read_to_string(&original).unwrap(), "external change");
    assert!(created.exists());
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(
            workspace.editor.read(cx).active_path(cx),
            Some(original.canonicalize().unwrap())
        );
        assert!(!workspace.project_panel.read(cx).busy());
    });
    fs::write(&original, "original").unwrap();
    request(ProjectOperation::Delete(directory.0.join("folder")), cx);
    assert!(!directory.0.join("folder").exists());
    workspace.read_with(cx, |workspace, cx| {
        assert!(workspace.editor.read(cx).active_path(cx).is_none());
        assert!(!workspace.project_panel.read(cx).busy());
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("folder").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn language_badge_tracks_active_files_and_hides_for_diff_tabs(cx: &mut TestAppContext) {
    let directory = crate::test_support::TestDirectory::new();
    let ts = directory.0.join("main.ts");
    let rs = directory.0.join("main.rs");
    std::fs::write(&ts, "const value = 1;").unwrap();
    std::fs::write(&rs, "fn main() {}").unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        workspace.update(cx, |workspace, _| {
            workspace.project_root = Some(directory.0.clone())
        });
        view = Some(workspace.clone());
        Root::new(workspace, window, cx)
    });
    let view = view.unwrap();
    for (path, label) in [
        (&ts, "TypeScript language services"),
        (&rs, "Rust language services"),
        (&ts, "TypeScript language services"),
    ] {
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |workspace, cx| {
                workspace.editor.update(cx, |editor, cx| {
                    editor.open_file(path, window, cx);
                });
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("language-service-badge").label(), Some(label));
            let badge = window.find("language-service-badge").bounds();
            let bar = window.find("status-bar").bounds();
            assert!(badge.right() <= bar.right());
            assert!(badge.bottom() <= bar.bottom());
        })
        .unwrap();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |workspace, cx| {
            workspace.editor.update(cx, |editor, cx| {
                editor.open_patch("Review", "diff --git a/main.ts b/main.ts\n--- a/main.ts\n+++ b/main.ts\n@@ -1 +1 @@\n-old\n+new\n", window, cx);
            });
        });
    }).unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("language-service-badge").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn codex_visibility_is_restored_per_project(cx: &mut TestAppContext) {
    use crate::recent_projects::RecentProjects;
    let directory = crate::test_support::TestDirectory::new();
    let first = directory.0.join("first");
    let second = directory.0.join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    let path = directory.0.join("recent-projects.json");
    let mut recent = RecentProjects::load(path.clone());
    recent.set_codex_open(&first, true).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(RecentProjects::load(path.clone()));
        let mut settings = crate::settings::Settings::load(directory.0.join("settings.json"));
        settings.config.codex.executable = directory
            .0
            .join("missing-codex")
            .to_string_lossy()
            .into_owned();
        cx.set_global(settings);
    });
    let mut workspace = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    let workspace = workspace.unwrap();
    for (project, expected) in [(&first, true), (&second, false), (&first, true)] {
        cx.update_window(handle.into(), |_, _, cx| {
            workspace
                .read(cx)
                .project_panel
                .clone()
                .update(cx, |_, cx| {
                    cx.emit(crate::project::DirectoryOpened(project.clone()));
                });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(workspace.read(cx).codex_visible, expected);
            assert_eq!(window.try_find("codex-panel").is_some(), expected);
        })
        .unwrap();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("codex-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!RecentProjects::load(path).codex_open(&first));
}
