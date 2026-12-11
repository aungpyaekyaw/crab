use super::{ADDED, REMOVED, markers};
use gpui_kit::rgb;

#[test]
fn additions_and_removals_mark_utf8_lines_and_deleted_boundaries() {
    let marks = markers("same\nold\nend\n", "same\n한글\nextra\nend\n").decorations;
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
        let marks = markers(before, after).decorations;
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].range(), &(offset..offset));
        assert_eq!(marks[0].color(), Some(rgb(REMOVED).into()));
    }
    assert!(markers("same\r\n", "same\r\n").decorations.is_empty());
    assert!(markers("", "").decorations.is_empty());
    assert_eq!(markers("", "new\r\n").decorations[0].range(), &(0..5));
    assert_eq!(
        markers("keep\r\n", "keep\r\nnew").decorations[0].range(),
        &(6..9)
    );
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

#[test]
fn previews_preserve_previous_hunks_and_distinguish_added_lines() {
    let changes = markers(
        "keep\r\nold 😀\r\nolder\r\nend\r\n",
        "keep\r\nnew\r\nend\r\n",
    );
    assert_eq!(
        changes.previews[&(6..11)].previous.as_ref(),
        "old 😀\r\nolder\r\n"
    );
    assert_eq!(
        changes.previews[&(6..6)].previous.as_ref(),
        "old 😀\r\nolder\r\n"
    );
    assert_eq!(changes.previews[&(6..6)].title, "Previous text");
    for (before, after, range, previous) in [
        ("first\nkeep\n", "keep\n", 0..0, "first\n"),
        ("keep\nlast", "keep\n", 5..5, "last"),
        ("all 😀", "", 0..0, "all 😀"),
    ] {
        let changes = markers(before, after);
        assert_eq!(changes.previews[&range].previous.as_ref(), previous);
        assert_eq!(changes.previews[&range].title, "Deleted text");
    }
    let added = markers("same\n", "same\nnew\n");
    assert_eq!(added.previews[&(5..9)].title, "Added lines");
    assert!(added.previews[&(5..9)].previous.is_empty());
    assert!(markers("same", "same").previews.is_empty());
}

#[gpui_kit::test]
fn hovering_change_markers_shows_previous_text_without_editing(cx: &mut gpui_kit::TestAppContext) {
    use crate::{
        editor::{document::Document, file::TextFile},
        test_support::TestDirectory,
    };
    use gpui_kit::{
        AppContext, Focusable, SharedString,
        base::Root,
        test::{TestQueryExt, TestWindowExt},
    };
    use std::time::Duration;

    let directory = TestDirectory::new();
    let path = directory.0.join("hover.txt");
    let before = "same\nprevious 😀\nend\n";
    std::fs::write(&path, before).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
    });
    let mut document = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Document::new(TextFile::open(&path).unwrap(), window, cx));
        document = Some(view.clone());
        Root::new(view, window, cx)
    });
    let document = document.unwrap();
    cx.run_until_parked();
    let input = document.read_with(cx, |document, _| document.input.clone());
    for (after, expected, title) in [
        (
            "same\ncurrent\nend\n",
            Some("previous 😀\n"),
            "Previous text · Git HEAD",
        ),
        (
            "same\nend\n",
            Some("previous 😀\n"),
            "Deleted text · Git HEAD",
        ),
        (
            "same\nprevious 😀\nend\nadded\n",
            None,
            "Added lines · Git HEAD",
        ),
        ("", Some(before), "Deleted text · Git HEAD"),
    ] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.activate_window();
            document.update(cx, |document, cx| {
                document._change_base_task = None;
                document.change_base = Some(before.into());
                document.input.update(cx, |input, cx| {
                    input.replace_all(after, window, cx);
                    input.focus(window, cx);
                });
                document.update_change_markers(cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            // Focus refresh is asynchronous; keep this test's baseline deterministic.
            document.update(cx, |document, cx| {
                document._change_base_task = None;
                document.change_base = Some(before.into());
                document.update_change_markers(cx);
            });
            window.render_frame(cx);
            let revision = document.read(cx).change_preview_revision;
            let range = input.read(cx).gutter_decoration_bounds()[0].0.clone();
            let marker = SharedString::from(format!(
                "change-marker-{revision}-{}-{}-0",
                range.start, range.end
            ));
            assert!(window.find(marker.clone()).visible());
            window.hover(marker, cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(350));
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let popup = window.find("change-preview");
            assert_eq!(popup.label(), Some(title));
            if let Some(expected) = expected {
                assert_eq!(
                    window.find_by_label("Previous file text").value(),
                    Some(expected)
                );
            }
            assert_eq!(input.read(cx).value().as_ref(), after);
            assert!(
                input.focus_handle(cx).is_focused(window),
                "hover must not steal editor focus"
            );
            input.update(cx, |input, cx| input.replace_all(before, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("change-preview").is_none(),
                "preview must disappear when the change is undone"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn hover_targets_follow_scrolling_and_wrapped_lines(cx: &mut gpui_kit::TestAppContext) {
    use crate::{
        editor::{document::Document, file::TextFile},
        test_support::TestDirectory,
    };
    use gpui_kit::{
        AppContext, SharedString,
        base::Root,
        point, px, size,
        test::{TestQueryExt, TestWindowExt},
    };
    use std::time::Duration;

    let directory = TestDirectory::new();
    let path = directory.0.join("scroll.txt");
    let before: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let after = before.replace("line 70\n", &format!("{}\n", "changed ".repeat(80)));
    std::fs::write(&path, &before).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
    });
    let mut document = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Document::new(TextFile::open(&path).unwrap(), window, cx));
        document = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.simulate_window_resize(handle.into(), size(px(480.), px(320.)));
    let document = document.unwrap();
    cx.run_until_parked();
    let input = document.read_with(cx, |document, _| document.input.clone());
    cx.update_window(handle.into(), |_, window, cx| {
        window.activate_window();
        input.update(cx, |input, cx| {
            input.set_value(after.clone(), window, cx);
            input.set_soft_wrap(true, window, cx);
            input.set_cursor_position(lsp_types::Position::new(0, 0), window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        document.update(cx, |document, cx| {
            document._change_base_task = None;
            document.change_base = Some(before.clone());
            document.update_change_markers(cx);
        });
        window.render_frame(cx);
        assert!(
            input.read(cx).gutter_decoration_bounds().is_empty(),
            "offscreen markers must have no hover targets"
        );
        input.update(cx, |input, cx| {
            input.set_cursor_position(lsp_types::Position::new(70, 0), window, cx);
            input.set_scroll_offset(point(px(0.), -input.line_height().unwrap() * 70.), cx);
        });
        window.render_frame(cx);
        let targets = input.read(cx).gutter_decoration_bounds();
        let (range, bounds) = &targets[0];
        assert!(
            bounds.size.height > input.read(cx).line_height().unwrap(),
            "the change bar must span wrapped rows"
        );
        let revision = document.read(cx).change_preview_revision;
        let marker = SharedString::from(format!(
            "change-marker-{revision}-{}-{}-0",
            range.start, range.end
        ));
        let hit = window.find(marker.clone()).bounds();
        assert!(hit.top() >= px(0.) && hit.bottom() <= px(320.));
        window.hover(marker, cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(350));
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_by_label("Previous file text").value(),
            Some("line 70\n")
        );
        let popup = window.find("change-preview").bounds();
        assert!(popup.size.width <= px(480.) && popup.size.height <= px(320.));
        input.update(cx, |input, cx| {
            input.set_cursor_position(lsp_types::Position::new(0, 0), window, cx);
            input.set_scroll_offset(point(px(0.), px(0.)), cx);
        });
        window.render_frame(cx);
        assert!(input.read(cx).gutter_decoration_bounds().is_empty());
        assert!(window.try_find("change-preview").is_none());
    })
    .unwrap();
}
