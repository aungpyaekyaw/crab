use super::EditorArea;
use crate::test_support::TestDirectory;
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    test::{TestQueryExt, TestWindowExt},
};
use std::fs;

#[gpui_kit::test]
fn tab_context_menu_closes_relative_to_the_clicked_tab(cx: &mut TestAppContext) {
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
    for (action, clicked, remaining, active) in [
        (0, 1, vec![], None),
        (1, 1, vec![1], Some(0)),
        (2, 1, vec![1, 2], Some(1)),
        (3, 1, vec![0, 1], Some(1)),
        (2, 0, vec![0, 1, 2], Some(2)),
        (3, 2, vec![0, 1, 2], Some(2)),
        (1, 2, vec![2], Some(0)),
    ] {
        let original = cx
            .update_window(handle.into(), |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    let tabs: Vec<_> = editor.tabs.iter().map(super::OpenTab::id).collect();
                    editor.close_tabs(&tabs, window, cx);
                    editor.open_file(&first, window, cx);
                    editor.open_file(&second, window, cx);
                    editor.open_patch("Review", "", window, cx);
                    editor
                        .tabs
                        .iter()
                        .map(super::OpenTab::id)
                        .collect::<Vec<_>>()
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.within("file-tabs").right_click(clicked, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            for (index, label) in [
                "Close All",
                "Close Other Tabs",
                "Close Tabs to the Left",
                "Close Tabs to the Right",
            ]
            .iter()
            .enumerate()
            {
                assert_eq!(
                    window.within("popup-menu").find(index).label(),
                    Some(*label)
                );
            }
            window.within("popup-menu").click(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor
                    .tabs
                    .iter()
                    .map(super::OpenTab::id)
                    .collect::<Vec<_>>(),
                remaining
                    .iter()
                    .map(|index| original[*index])
                    .collect::<Vec<_>>(),
                "action {action} on tab {clicked}",
            );
            assert_eq!(editor.active, active);
        });
        cx.update_window(handle.into(), |_, window, cx| window.press("escape", cx))
            .unwrap();
    }
}

#[gpui_kit::test]
fn bulk_close_saves_edits_and_stops_on_a_save_failure(cx: &mut TestAppContext) {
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
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&first, window, cx);
            editor.open_file(&second, window, cx);
            editor.tabs[1]
                .document()
                .unwrap()
                .read(cx)
                .input
                .clone()
                .update(cx, |input, cx| {
                    input.set_value("edited", window, cx);
                });
        });
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&second, "external change").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            let tabs: Vec<_> = editor.tabs.iter().map(super::OpenTab::id).collect();
            editor.close_tabs(&tabs, window, cx);
            assert_eq!(editor.tabs.len(), 2);
            assert_eq!(editor.active, Some(1));
            let document = editor.tabs[1].document().unwrap().read(cx);
            assert!(document.dirty);
            assert!(document.error.is_some());
            assert_eq!(document.input.read(cx).value().as_ref(), "edited");
            assert_eq!(fs::read_to_string(&second).unwrap(), "external change");
            fs::write(&second, "second").unwrap();
            editor.close_tabs(&tabs, window, cx);
            assert!(editor.tabs.is_empty());
            assert!(editor.active.is_none());
        });
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&second).unwrap(), "edited");
}

#[gpui_kit::test]
fn find_replace_is_per_file_undoable_and_respects_readonly(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let first = directory.0.join("first.txt");
    let second = directory.0.join("second.txt");
    fs::write(&first, "hello hello").unwrap();
    fs::write(&second, "second file").unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&first, window, cx);
            editor.find(true, window, cx);
            let input = editor.tabs[0].document().unwrap().read(cx).input.clone();
            input.update(cx, |input, cx| {
                assert!(input.search_session().open);
                assert!(input.search_session().replace_mode);
                input.set_search_query("hello", false, cx);
                assert_eq!(input.replace_all_search_matches("bye", window, cx), 2);
                assert_eq!(input.value().as_ref(), "bye bye");
                input.close_search(cx);
                input.focus(window, cx);
            });
        });
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert!(
            editor
                .read(cx)
                .codex_context(cx)
                .unwrap()
                .ends_with("hello hello")
        );
        editor.update(cx, |editor, cx| {
            editor.open_file(&second, window, cx);
            assert!(
                !editor.tabs[1]
                    .document()
                    .unwrap()
                    .read(cx)
                    .input
                    .read(cx)
                    .search_session()
                    .open
            );
            assert_eq!(
                editor.tabs[0]
                    .document()
                    .unwrap()
                    .read(cx)
                    .input
                    .read(cx)
                    .search_session()
                    .query,
                "hello"
            );
            editor.set_agent_lock(Some(directory.0.canonicalize().unwrap()), cx);
            editor.find(true, window, cx);
            editor.tabs[1]
                .document()
                .unwrap()
                .read(cx)
                .input
                .clone()
                .update(cx, |input, cx| {
                    assert!(input.search_session().open);
                    assert!(!input.search_session().replace_mode);
                    input.set_search_query("second", false, cx);
                    assert_eq!(input.replace_all_search_matches("blocked", window, cx), 0);
                });
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn opening_a_search_result_jumps_to_a_one_based_line_and_clamps_to_eof(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let path = directory.0.join("example.ts");
    fs::write(
        &path,
        (1..=60)
            .map(|line| format!("// line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.simulate_window_resize(
        handle.into(),
        gpui_kit::size(gpui_kit::px(800.), gpui_kit::px(500.)),
    );
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file_at(&path, Some(54), window, cx)
        });
        window.render_frame(cx);
        let input = editor.read(cx).tabs[0]
            .document()
            .unwrap()
            .read(cx)
            .input
            .clone();
        assert!(
            input.read(cx).scroll_offset().y < gpui_kit::px(0.),
            "bounds {:?}, line height {:?}, cursor {:?}",
            input.read(cx).text_bounds(),
            input.read(cx).line_height(),
            input.read(cx).cursor_position()
        );
        editor.update(cx, |editor, cx| {
            editor.open_file_at(&path, Some(54), window, cx);
            let input = editor.tabs[0].document().unwrap().read(cx).input.clone();
            assert_eq!(input.read(cx).cursor_position().line, 53);
            editor.open_file_at(&path, Some(999), window, cx);
            assert_eq!(editor.tabs.len(), 1);
            assert_eq!(input.read(cx).cursor_position().line, 59);
            editor.open_file_at(&directory.0.join("missing.ts"), Some(1), window, cx);
            assert_eq!(input.read(cx).cursor_position().line, 59);
        })
    })
    .unwrap();
}

#[gpui_kit::test]
fn agent_lock_blocks_edits_and_reloads_changes(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    let root = directory.0.canonicalize().unwrap();
    let path = root.join("agent.txt");
    fs::write(&path, "before").unwrap();
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&path, window, cx);
            assert_eq!(
                editor.codex_context(cx).unwrap(),
                format!("File: {}\nbefore", path.display())
            );
            editor.set_agent_lock(Some(root.clone()), cx);
            let input = editor.tabs[0].document().unwrap().read(cx).input.clone();
            assert!(!input.read(cx).is_editable());
            fs::write(&path, "after").unwrap();
            editor.set_agent_lock(None, cx);
            editor.reload_clean_files(&root, window, cx);
            assert!(input.read(cx).is_editable());
            assert_eq!(input.read(cx).value().as_ref(), "after");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn formatting_is_undoable_and_preserves_newer_edits(cx: &mut TestAppContext) {
    use super::{document::Document, file::TextFile};
    let directory = TestDirectory::new();
    let path = directory.0.join("format.txt");
    let before = "const item={name:'Ada'}";
    let formatted = "const item = { name: \"Ada\" };\n";
    fs::write(&path, before).unwrap();
    cx.update(gpui_kit::init);
    let mut document = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Document::new(TextFile::open(&path).unwrap(), window, cx));
        document = Some(view.clone());
        Root::new(view, window, cx)
    });
    let document = document.unwrap();
    cx.update_window(handle.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        document.update(cx, |doc, cx| {
            doc.focus(window, cx);
            doc.apply_format(before, Ok(formatted.into()), window, cx);
        });
        window.render_frame(cx);
        let input = document.read(cx).input.clone();
        assert_eq!(input.read(cx).value().as_ref(), formatted);
        assert!(document.read(cx).dirty);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(input.read(cx).value().as_ref(), before);
        input.update(cx, |input, cx| input.set_value("newer edit", window, cx));
        document.update(cx, |doc, cx| {
            doc.apply_format(before, Ok(formatted.into()), window, cx)
        });
        assert_eq!(input.read(cx).value().as_ref(), "newer edit");
        window.render_frame(cx);
        assert!(window.try_find("format-error").is_none());
        let entry = cx
            .global::<crate::editor_log::EditorLog>()
            .entries
            .back()
            .unwrap();
        assert_eq!(entry.source, "Prettier");
        assert_eq!(entry.path, path.canonicalize().unwrap());
        assert!(entry.message.contains("changed while formatting"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn rust_uses_vscode_colors_and_rehighlights_edits(cx: &mut TestAppContext) {
    use gpui_kit::{
        component::{ActiveTheme, highlighter::SyntaxHighlighter},
        rgb,
    };
    let directory = TestDirectory::new();
    let path = directory.0.join("sample.rs");
    let source = include_str!("fixtures/sample.rs");
    fs::write(&path, source).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx);
    });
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
        let area = editor.read(cx);
        let document = area.tabs[area.active.unwrap()].document().unwrap().clone();
        let input = document.read(cx).input.clone();
        assert_eq!(input.read(cx).language_name(), "rust");
        let mut highlighter = SyntaxHighlighter::new("rust");
        assert!(highlighter.update(None, input.read(cx).text(), None));
        let theme = cx.theme().highlight_theme.clone();
        let colors = highlighter.styles(&(0..source.len()), theme.as_ref());
        for (token, hex) in [
            ("// Rust", 0x6a9955),
            ("/// A", 0x6a9955),
            ("pub", 0x569cd6),
            ("fn", 0x569cd6),
            ("true", 0x569cd6),
            ("self", 0x569cd6),
            ("if enabled", 0xc586c0),
            ("return", 0xc586c0),
            ("Greeting", 0x4ec9b0),
            ("usize", 0x4ec9b0),
            ("welcome", 0xdcdcaa),
            ("println", 0xdcdcaa),
            ("to_string", 0xdcdcaa),
            ("name:", 0x9cdcfe),
            ("LIMIT", 0x4fc1ff),
            ("42", 0xb5cea8),
            ("1.5", 0xb5cea8),
            ("Hello, editor!", 0xce9178),
            ("raw string", 0xce9178),
            ("'x'", 0xce9178),
            ("\\n", 0xd7ba7d),
            ("&&", 0xd4d4d4),
        ] {
            let offset = source.find(token).unwrap();
            let style = colors.iter().find(|(range, _)| range.contains(&offset));
            assert_eq!(
                style.and_then(|(_, style)| style.color),
                Some(rgb(hex).into()),
                "Rust token {token:?} should use #{hex:x}"
            );
        }
        let edited = "fn updated() { let value = 123; /* changed */ }";
        input.update(cx, |input, cx| input.set_value(edited, window, cx));
        window.render_frame(cx);
        assert!(highlighter.update(None, input.read(cx).text(), None));
        let colors = highlighter.styles(&(0..edited.len()), theme.as_ref());
        for (token, hex) in [
            ("updated", 0xdcdcaa),
            ("123", 0xb5cea8),
            ("changed", 0x6a9955),
        ] {
            let offset = edited.find(token).unwrap();
            assert!(
                colors.iter().any(|(range, style)| range.contains(&offset)
                    && style.color == Some(rgb(hex).into()))
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn web_languages_use_webstorm_colors_and_keep_highlighting_after_edits(cx: &mut TestAppContext) {
    use gpui_kit::{
        component::{ActiveTheme, highlighter::SyntaxHighlighter},
        rgb,
    };
    let directory = TestDirectory::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::init(cx);
    });
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    let editor = editor.unwrap();
    for (name, language, source) in [
        (
            "sample.js",
            "javascript",
            include_str!("fixtures/sample.js"),
        ),
        (
            "sample.ts",
            "typescript",
            include_str!("fixtures/sample.ts"),
        ),
        ("sample.tsx", "tsx", include_str!("fixtures/sample.tsx")),
    ] {
        let path = directory.0.join(name);
        fs::write(&path, source).unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            editor.update(cx, |editor, cx| editor.open_file(&path, window, cx));
            window.render_frame(cx);
            let area = editor.read(cx);
            let document = area.tabs[area.active.unwrap()].document().unwrap().clone();
            let input = document.read(cx).input.clone();
            assert_eq!(input.read(cx).language_name(), language);
            let mut highlighter = SyntaxHighlighter::new(language);
            assert!(highlighter.update(None, input.read(cx).text(), None));
            let theme = cx.theme().highlight_theme.clone();
            let colors = highlighter.styles(&(0..source.len()), theme.as_ref());
            for (token, hex) in [
                ("//", 0x7a7e85),
                ("const", 0xcf8e6d),
                ("true", 0xcf8e6d),
                ("42", 0x2aacb8),
                ("Hello, editor!", 0x6aab73),
                ("welcome", 0x56a8f5),
                ("/**", 0x5f826b),
            ] {
                let offset = source.find(token).unwrap();
                assert!(
                    colors.iter().any(|(range, style)| range.contains(&offset)
                        && style.color == Some(rgb(hex).into())),
                    "{name}: {token} should use #{hex:x}; {colors:?}"
                );
            }
            if language != "javascript" {
                for token in ["interface", "string"] {
                    let offset = source.find(token).unwrap();
                    assert!(
                        colors.iter().any(|(range, style)| range.contains(&offset)
                            && style.color == Some(rgb(0xcf8e6d).into())),
                        "{name}: {token}"
                    );
                }
            }
            if language == "tsx" {
                for (token, color) in [("section", 0xd5b778), ("className", 0xbababa)] {
                    let offset = source.find(token).unwrap();
                    assert!(
                        colors.iter().any(|(range, style)| range.contains(&offset)
                            && style.color == Some(rgb(color).into())),
                        "TSX: {token}"
                    );
                }
            }
            input.update(cx, |input, cx| {
                input.set_value("const updated = 123;", window, cx)
            });
            window.render_frame(cx);
            assert!(highlighter.update(None, input.read(cx).text(), None));
            assert!(
                highlighter
                    .styles(&(0..20), theme.as_ref())
                    .iter()
                    .any(|(range, style)| range.contains(&16)
                        && style.color == Some(rgb(0x2aacb8).into()))
            );
        })
        .unwrap();
    }
    assert_eq!(
        super::appearance::language(std::path::Path::new("notes.txt")),
        "plain"
    );
    for extension in ["jsx", "mjs", "cjs"] {
        assert_eq!(
            super::appearance::language(std::path::Path::new(&format!("sample.{extension}"))),
            "javascript"
        );
    }
}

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
                .document()
                .unwrap()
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
                    .document()
                    .unwrap()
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
            let document = editor.tabs[0].document().unwrap().read(cx);
            assert!(document.dirty);
            assert!(document.error.is_some());
            assert_eq!(document.input.read(cx).value().as_ref(), "unsaved edits");
        });
        window.render_frame(cx);
        assert!(window.try_find("save-error").is_none());
        let log = cx.global::<crate::editor_log::EditorLog>();
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].source, "Save");
        assert_eq!(log.entries[0].path, path.canonicalize().unwrap());
        assert!(log.entries[0].message.contains("Could not save"));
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
                    .document()
                    .unwrap()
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
                .document()
                .unwrap()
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
            let document = editor.tabs[0].document().unwrap().read(cx);
            assert!(document.dirty);
            assert_eq!(document.input.read(cx).value().as_ref(), "unsaved edits");
            assert!(!editor.save_all(cx));
        });
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "external changes");
}

#[gpui_kit::test]
fn diff_tabs_preserve_save_failures_and_patch_review_is_readonly(cx: &mut TestAppContext) {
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
        editor.update(cx, |editor, cx| {
            editor.open_file(&path, window, cx);
            editor.tabs[0]
                .document()
                .unwrap()
                .read(cx)
                .input
                .clone()
                .update(cx, |input, cx| input.set_value("unsaved", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&path, "external").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_patch("Review", "", window, cx);
            assert_eq!(editor.tabs.len(), 1);
            assert_eq!(editor.active, Some(0));
            assert!(editor.tabs[0].document().unwrap().read(cx).dirty);
        });
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    fs::write(&path, "original").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_patch("Review", "", window, cx);
            assert_eq!(editor.tabs.len(), 2);
            assert_eq!(editor.active, Some(1));
            assert!(editor.active_path(cx).is_none());
            assert!(editor.codex_context(cx).is_err());
            editor.find(true, window, cx);
            editor.format_active(window, cx);
            assert!(editor.save_all(cx));
            editor.open_patch("Review", "", window, cx);
            assert_eq!(editor.tabs.len(), 2);
            editor.forget_deleted_file(&path.canonicalize().unwrap(), cx);
            assert_eq!(editor.tabs.len(), 1);
            assert_eq!(editor.active, Some(0));
            editor.close(0, window, cx);
            assert!(editor.active.is_none());
        });
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "unsaved");
}

#[gpui_kit::test]
fn split_menu_moves_clicked_tab_in_each_direction_and_keeps_its_buffer(cx: &mut TestAppContext) {
    use gpui_kit::{point, px};

    let directory = TestDirectory::new();
    let first = directory.0.join("first.txt");
    let second = directory.0.join("second.txt");
    fs::write(&first, "first").unwrap();
    fs::write(&second, "second").unwrap();
    cx.update(gpui_kit::init);
    for (action, label) in ["Split Right", "Split Left", "Split Top", "Split Bottom"]
        .iter()
        .enumerate()
    {
        let mut editor = None;
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|_| EditorArea::default());
            editor = Some(view.clone());
            Root::new(view, window, cx)
        });
        let editor = editor.unwrap();
        let original = cx
            .update_window(handle.into(), |_, window, cx| {
                editor.update(cx, |editor, cx| {
                    editor.open_file(&first, window, cx);
                    editor.open_file(&second, window, cx);
                    let document = editor.tabs[0].document().unwrap().clone();
                    document
                        .read(cx)
                        .input
                        .clone()
                        .update(cx, |input, cx| input.set_value("unsaved", window, cx));
                    document.entity_id()
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.within("file-tabs").right_click(0usize, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.within("popup-menu").find(action + 5).label(),
                Some(*label)
            );
            window.within("popup-menu").click(action + 5, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            editor.read_with(cx, |editor, cx| {
                assert_eq!(editor.tabs.len(), 2);
                assert_eq!(editor.tabs[0].id(), original);
                assert_eq!(editor.tabs[0].pane, 1);
                assert_eq!(editor.active, Some(0));
                assert_eq!(editor.active_path(cx), Some(first.canonicalize().unwrap()));
                let document = editor.tabs[0].document().unwrap().read(cx);
                assert_eq!(document.input.read(cx).value().as_ref(), "unsaved");
            });
            let source = window.find(("editor-pane", 0usize)).bounds();
            let target = window.find(("editor-pane", 1usize)).bounds();
            assert!(source.size.width > px(0.) && source.size.height > px(0.));
            assert!(target.size.width > px(0.) && target.size.height > px(0.));
            match action {
                0 => assert!(source.right() <= target.left()),
                1 => assert!(target.right() <= source.left()),
                2 => assert!(target.bottom() <= source.top()),
                3 => assert!(source.bottom() <= target.top()),
                _ => unreachable!(),
            }
            // Clicking inside the other editor must route commands and new tabs to it.
            window.click_at(("editor-pane", 0usize), point(px(60.), px(80.)), cx);
            assert_eq!(editor.read(cx).active_pane, 0);
            assert_eq!(
                editor.read(cx).active_path(cx),
                Some(second.canonicalize().unwrap())
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.close(0, window, cx);
                assert_eq!(editor.tabs.len(), 1);
                assert!(matches!(
                    editor.layout,
                    super::PaneLayout::Pane { id: 0, .. }
                ));
                assert_eq!(editor.active_path(cx), Some(second.canonicalize().unwrap()));
            });
            window.render_frame(cx);
            assert!(window.try_find(("editor-pane", 1usize)).is_none());
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "unsaved");
        fs::write(&first, "first").unwrap();
    }
}

#[gpui_kit::test]
fn nested_splits_keep_close_actions_local_and_preserve_failed_saves(cx: &mut TestAppContext) {
    use super::{PaneLayout, SplitDirection};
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
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&first, window, cx);
            editor.open_file(&second, window, cx);
            editor.split_tab(editor.tabs[1].id(), SplitDirection::Right, window, cx);
            editor.open_patch("Review", "", window, cx);
            assert_eq!(editor.tabs[2].pane, 1);
            editor.split_tab(editor.tabs[2].id(), SplitDirection::Bottom, window, cx);
            assert_eq!(editor.tabs[2].pane, 2);
            editor.tabs[1]
                .document()
                .unwrap()
                .read(cx)
                .input
                .clone()
                .update(cx, |input, cx| input.set_value("edited", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    fs::write(&second, "external").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.close(1, window, cx);
            assert_eq!(editor.tabs.len(), 3);
            assert_eq!(editor.active_pane, 1);
            assert_eq!(editor.active_path(cx), Some(second.canonicalize().unwrap()));
            assert!(editor.tabs[1].document().unwrap().read(cx).dirty);
        });
        window.render_frame(cx);
        window
            .within(("editor-pane", 2usize))
            .within("file-tabs")
            .right_click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, _, cx| {
        editor.update(cx, |editor, cx| {
            assert_eq!(editor.tabs.len(), 2);
            let PaneLayout::Split { children, .. } = &editor.layout else {
                panic!("outer split should survive")
            };
            assert!(matches!(*children[0], PaneLayout::Pane { id: 0, .. }));
            assert!(matches!(*children[1], PaneLayout::Pane { id: 1, .. }));
            fs::write(&second, "second").unwrap();
            assert!(editor.save_all(cx));
            editor.forget_deleted_file(&second.canonicalize().unwrap(), cx);
            assert_eq!(editor.tabs.len(), 1);
            assert!(matches!(editor.layout, PaneLayout::Pane { id: 0, .. }));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn splitting_the_only_tab_leaves_a_pane_that_can_open_files(cx: &mut TestAppContext) {
    use super::{PaneLayout, SplitDirection};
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
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            editor.open_file(&first, window, cx);
            editor.split_tab(editor.tabs[0].id(), SplitDirection::Left, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("editor-pane", 0usize), cx);
        editor.update(cx, |editor, cx| {
            assert_eq!(editor.active_pane, 0);
            assert!(editor.active.is_none());
            editor.open_file(&second, window, cx);
            assert_eq!(editor.tabs[1].pane, 0);
            // Reopening an existing file selects its original pane.
            editor.open_file(&first, window, cx);
            assert_eq!(editor.active_pane, 1);
            let tabs: Vec<_> = editor.tabs.iter().map(super::OpenTab::id).collect();
            editor.close_tabs(&tabs, window, cx);
            assert!(editor.tabs.is_empty());
            assert!(matches!(
                editor.layout,
                PaneLayout::Pane {
                    id: 0,
                    active: None
                }
            ));
            editor.open_file(&second, window, cx);
            assert_eq!(editor.tabs[0].pane, 0);
        });
    })
    .unwrap();
}
