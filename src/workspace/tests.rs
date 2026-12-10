use super::Workspace;
use crate::menu::{self, OpenDirectory};
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};

#[gpui_kit::test]
fn codex_sidebar_fits_and_can_be_hidden(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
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
            assert_eq!(panel.bottom(), viewport.height);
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
fn workspace_fills_the_window_after_resize(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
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
            assert_eq!(panel.size.width, px(240.));
            assert_eq!(editor.origin.x, panel.right());
            assert_eq!(editor.right(), workspace.bounds().right());
            let terminal = window.find("terminal-dock").bounds();
            assert!(terminal.size.height >= px(120.));
            assert!(panel.size.height >= px(100.));
            assert!(terminal.top() >= editor.bottom());
            assert_eq!(terminal.bottom(), workspace.bounds().bottom());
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
        assert!(window.find("save-error").visible());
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
