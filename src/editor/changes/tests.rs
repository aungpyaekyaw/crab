use super::{ADDED, REMOVED, markers};
use gpui_kit::rgb;

#[test]
fn additions_and_removals_mark_utf8_lines_and_deleted_boundaries() {
    let marks = markers("same\nold\nend\n", "same\n한글\nextra\nend\n");
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].range(), &(5..18));
    assert_eq!(marks[0].color(), Some(rgb(ADDED).into()));
    assert_eq!(marks[1].range(), &(5..5));
    assert_eq!(marks[1].color(), Some(rgb(REMOVED).into()));
    for (before, after, offset) in [
        ("first\nkeep\n", "keep\n", 0),
        ("keep\nlast\n", "keep\n", 5),
        ("keep\nlast", "keep\n", 5),
        ("all", "", 0),
    ] {
        let marks = markers(before, after);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].range(), &(offset..offset));
        assert_eq!(marks[0].color(), Some(rgb(REMOVED).into()));
    }
    assert!(markers("same\r\n", "same\r\n").is_empty());
    assert!(markers("", "").is_empty());
    assert_eq!(markers("", "new\r\n")[0].range(), &(0..5));
    assert_eq!(markers("keep\r\n", "keep\r\nnew")[0].range(), &(6..9));
}

#[gpui_kit::test]
fn gutter_marks_follow_edits_undo_saves_commits_and_reload(cx: &mut gpui_kit::TestAppContext) {
    use crate::{editor::EditorArea, test_support::TestDirectory};
    use gpui_kit::{AppContext, base::Root, test::TestWindowExt};
    use std::{fs, process::Command};

    let directory = TestDirectory::new();
    let root = directory.0.canonicalize().unwrap();
    let path = root.join("file.txt");
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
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
    fs::write(&path, "same\nold\nend\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "Base"]);
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
    });
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        view.update(cx, |editor, cx| {
            editor.open_file(&path, window, cx);
        });
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.run_until_parked();
    let document = editor.read_with(cx, |editor, _| editor.active_document().unwrap().clone());
    let input = document.read_with(cx, |document, _| document.input.clone());
    document.read_with(cx, |document, cx| {
        assert!(document.change_markers.get_ranges(cx).is_empty())
    });
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.replace_all("same\nnew\nend\n", window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let assert_marks = |cx: &mut gpui_kit::TestAppContext| {
        document.read_with(cx, |document, cx| {
            assert_eq!(document.change_markers.get_ranges(cx), [5..9, 5..5])
        });
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let input = input.read(cx);
            let bounds = input.text_bounds().unwrap();
            for color in [ADDED, REMOVED] {
                let quads: Vec<_> = window
                    .painted_quads()
                    .into_iter()
                    .filter(|quad| quad.background == rgb(color).into())
                    .collect();
                assert!(!quads.is_empty(), "The {color:x} gutter marker must paint");
                for quad in quads {
                    let right = quad.bounds.right().0 / window.scale_factor();
                    assert!(gpui_kit::px(right) <= bounds.left() + input.line_number_width());
                    assert!(quad.bounds.size.width.0 / window.scale_factor() <= 4.);
                }
            }
        })
        .unwrap();
    };
    assert_marks(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    document.read_with(cx, |document, cx| {
        assert!(document.change_markers.get_ranges(cx).is_empty())
    });
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |input, cx| {
            input.replace_all("same\nnew\nend\n", window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    document.update(cx, |document, cx| assert!(document.save(cx)));
    cx.run_until_parked();
    assert_marks(cx);
    git(&["add", "."]);
    git(&["commit", "-m", "New baseline"]);
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.reload_clean_files(&root, window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    document.read_with(cx, |document, cx| {
        assert!(document.change_markers.get_ranges(cx).is_empty())
    });
    fs::write(&path, "same\nend\n").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.reload_clean_files(&root, window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    document.read_with(cx, |document, cx| {
        let ranges = document.change_markers.get_ranges(cx);
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0], 5..5);
    });
}
