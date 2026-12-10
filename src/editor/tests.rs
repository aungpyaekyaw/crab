use super::EditorArea;
use crate::test_support::TestDirectory;
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    test::{TestQueryExt, TestWindowExt},
};
use std::fs;

#[gpui_kit::test]
fn tabs_keep_buffers_and_save_on_blur_and_close(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let first = directory.0.join("first.txt");
    let second = directory.0.join("second.txt");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.update_window(handle.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| editor.open_file(&first, window, cx));
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("edited first\nsecond line", cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_ne!(
            editor.read(cx).tabs[0]
                .document
                .read(cx)
                .input
                .read(cx)
                .value()
                .as_ref(),
            "edited first\nsecond line"
        );
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-y"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&first).unwrap(), "first");
    cx.update_window(handle.into(), |_, window, cx| {
        window.blur(cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        fs::read_to_string(&first).unwrap(),
        "edited first\nsecond line"
    );

    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&second, window, cx);
            editor.open_file(&first, window, cx);
            assert_eq!(editor.tabs.len(), 2);
            assert_eq!(editor.active, Some(0));
            assert_eq!(
                editor.tabs[0]
                    .document
                    .read(cx)
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                "edited first\nsecond line"
            );
        });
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
        window.input("saved on close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("close-tab", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&first).unwrap(), "saved on close");
    editor.read_with(cx, |editor, _| assert_eq!(editor.tabs.len(), 1));
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("close-tab", 0usize), cx)
    })
    .unwrap();
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert!(editor.tabs.is_empty());
        assert!(editor.active.is_none());
    });
}

#[gpui_kit::test]
fn failed_saves_keep_edits_and_prevent_closing(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let path = directory.0.join("file.txt");
    fs::write(&path, "original").unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| editor.open_file(&path, window, cx));
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("unsaved edits", cx);
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&path, "external change").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.close(0, window, cx);
            assert!(!editor.save_all(cx));
            assert_eq!(editor.tabs.len(), 1);
            let document = editor.tabs[0].document.read(cx);
            assert!(document.dirty);
            assert!(document.error.is_some());
            assert_eq!(document.input.read(cx).value().as_ref(), "unsaved edits");
        });
        window.render_frame(cx);
        assert!(window.find("save-error").visible());
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "external change");
}

#[gpui_kit::test]
fn merge_refresh_updates_clean_buffers_and_preserves_unsaved_edits(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let path = directory.0.join("merged.txt");
    fs::write(&path, "before merge").unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| editor.open_file(&path, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&path, "merged result").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.reload_clean_files(&directory.0.canonicalize().unwrap(), window, cx);
            assert_eq!(
                editor.tabs[0]
                    .document
                    .read(cx)
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                "merged result"
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.activate_window();
        editor.update(cx, |editor, cx| {
            editor.tabs[0]
                .document
                .update(cx, |document, cx| document.focus(window, cx))
        });
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("unsaved edits", cx);
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&path, "external changes").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.reload_clean_files(&directory.0.canonicalize().unwrap(), window, cx);
            let document = editor.tabs[0].document.read(cx);
            assert!(document.dirty);
            assert_eq!(document.input.read(cx).value().as_ref(), "unsaved edits");
            assert!(!editor.save_all(cx));
        });
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "external changes");
}
