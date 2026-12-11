use super::EditorArea;
use crate::settings::Settings;
use gpui_kit::{
    AppContext, BorrowAppContext, Entity, TestAppContext, WindowHandle, base::Root,
    test::TestWindowExt,
};
use lsp_types::{Position, Range};
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};

fn setup(
    root: &Path,
    real: bool,
    cx: &mut TestAppContext,
) -> (WindowHandle<Root>, Entity<EditorArea>) {
    cx.executor().allow_parking();
    let mut settings = Settings::load(root.join("settings.json"));
    settings.config.eslint.enabled = false;
    settings.config.tailwind.enabled = false;
    if real {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/lsp-demo/node_modules");
        settings.config.typescript.command = packages
            .join("typescript-language-server/lib/cli.mjs")
            .display()
            .to_string();
        settings.config.typescript_sdk = packages.join("typescript").display().to_string();
    } else {
        let script = root.join("server.py");
        fs::write(
            &script,
            include_str!("../../language_services/fixtures/definition_server.py"),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        settings.config.typescript.command = script.display().to_string();
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
        crate::menu::init(cx);
        crate::language_services::init(cx);
        cx.set_global(settings);
    });
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| EditorArea::default());
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    (handle, editor.unwrap())
}

fn wait(cx: &mut TestAppContext, mut condition: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if condition(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("Timed out waiting for definition navigation");
}

fn shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    }
}

fn range(line: u32, start: u32, end: u32) -> Range {
    Range::new(Position::new(line, start), Position::new(line, end))
}

fn location(path: &Path, range: Range) -> serde_json::Value {
    json!({"uri": url::Url::from_file_path(path).unwrap().as_str(), "range": range})
}

#[gpui_kit::test]
fn definition_shortcut_navigates_tsx_and_reuses_live_buffers(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("main.tsx");
    let target = root.path().join("component.tsx");
    fs::write(&source, "const saved = 0;").unwrap();
    fs::write(&target, "export const Component = () => null;").unwrap();
    let (handle, editor) = setup(root.path(), false, cx);
    // Same-file scalar Location, after an unsaved edit and a non-BMP character.
    let text = "/* 😀 */ const Local = () => null;\nconst view = <Local />;";
    fs::write(
        root.path().join("definition.json"),
        json!({"result": location(&source, range(0, 15, 20))}).to_string(),
    )
    .unwrap();
    let input = cx
        .update_window(handle.into(), |_, window, cx| {
            window.activate_window();
            editor.update(cx, |editor, cx| editor.open_file(&source, window, cx));
            let input = editor
                .read(cx)
                .active_document()
                .unwrap()
                .read(cx)
                .input
                .clone();
            input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.set_cursor_position(Position::new(1, 16), window, cx);
            });
            window.render_frame(cx);
            window.press(shortcut(), cx);
            input
        })
        .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).selected_text() == "Local")
    });
    assert_eq!(fs::read_to_string(&source).unwrap(), "const saved = 0;");
    let request: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.path().join("requested.json")).unwrap())
            .unwrap();
    assert_eq!(request["document"]["languageId"], "typescriptreact");
    assert_eq!(request["document"]["text"], text);
    assert_eq!(request["position"], json!({"line":1,"character":16}));

    // Cross-file LocationLink: choose targetSelectionRange, not the full range.
    fs::write(
        root.path().join("definition.json"),
        json!({"result": [{
            "targetUri":url::Url::from_file_path(&target).unwrap().as_str(),
            "targetRange":range(0, 0, 36), "targetSelectionRange":range(0, 13, 22),
            "originSelectionRange":range(1, 14, 19)
        }]})
        .to_string(),
    )
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |input, cx| {
            input.set_cursor_position(Position::new(1, 16), window, cx)
        });
        window.press(shortcut(), cx);
    })
    .unwrap();
    wait(cx, |cx| {
        editor.read_with(cx, |editor, cx| {
            editor.active_path(cx) == Some(target.canonicalize().unwrap())
        })
    });
    let destination = editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.tabs.len(), 2);
        let input = editor.active_document().unwrap().read(cx).input.clone();
        assert_eq!(input.read(cx).selected_text().to_string(), "Component");
        input
    });
    // Read-only sources can navigate. Settings reconnects retain the host hook.
    cx.update(|cx| cx.update_global::<Settings, _>(|_, _| {}));
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| editor.open_file(&source, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        destination.update(cx, |input, cx| {
            input.set_value("/* 😀 */ const Component = () => null;", window, cx)
        });
        input.update(cx, |input, cx| {
            input.set_readonly(true, cx);
            input.set_cursor_position(Position::new(1, 16), window, cx);
        });
    })
    .unwrap();
    fs::write(
        root.path().join("definition.json"),
        json!({"result": [location(&target, range(0, 15, 24))]}).to_string(),
    )
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("f12", cx);
    })
    .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| destination.read(cx).selected_text() == "Component")
    });
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.tabs.len(), 2);
        assert_eq!(
            editor.active_document().unwrap().read(cx).input,
            destination
        );
        assert_eq!(
            destination.read(cx).value().as_ref(),
            "/* 😀 */ const Component = () => null;"
        );
    });
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "export const Component = () => null;"
    );
}

#[gpui_kit::test]
fn definition_ignores_stale_responses_and_reports_failures(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("main.tsx");
    fs::write(&source, "/* 😀 */ const view = <Component />;").unwrap();
    let (handle, editor) = setup(root.path(), false, cx);
    let input = cx
        .update_window(handle.into(), |_, window, cx| {
            window.activate_window();
            editor.update(cx, |editor, cx| editor.open_file(&source, window, cx));
            editor
                .read(cx)
                .active_document()
                .unwrap()
                .read(cx)
                .input
                .clone()
        })
        .unwrap();
    for change in ["cursor", "text", "blur"] {
        fs::write(
            root.path().join("definition.json"),
            json!({"delay":0.2,"result": location(&source, range(0, 0, 2))}).to_string(),
        )
        .unwrap();
        let _ = fs::remove_file(root.path().join("requested.json"));
        cx.update_window(handle.into(), |_, window, cx| {
            input.update(cx, |input, cx| {
                input.set_value("/* 😀 */ const view = <Component />;", window, cx);
                input.set_cursor_position(Position::new(0, 24), window, cx);
            });
            window.render_frame(cx);
            window.press(shortcut(), cx);
        })
        .unwrap();
        wait(cx, |_| root.path().join("requested.json").exists());
        let request: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.path().join("requested.json")).unwrap())
                .unwrap();
        assert_eq!(
            request["position"]["character"], 25,
            "request must use UTF-16"
        );
        cx.update_window(handle.into(), |_, window, cx| match change {
            "cursor" => input.update(cx, |input, cx| {
                input.set_cursor_position(Position::new(0, 0), window, cx)
            }),
            "text" => input.update(cx, |input, cx| input.set_value("changed", window, cx)),
            _ => window.blur(cx),
        })
        .unwrap();
        for _ in 0..16 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(25));
        }
        cx.update(|cx| {
            assert!(
                input.read(cx).selected_range().is_empty(),
                "stale {change} response navigated"
            )
        });
    }
    for config in [
        json!({"error":"definition failed"}),
        json!({"result":{"uri":"untitled:test", "range":range(0, 0, 1)}}),
        json!({"result":location(&root.path().join("missing.tsx"), range(0, 0, 1))}),
    ] {
        fs::write(root.path().join("definition.json"), config.to_string()).unwrap();
        let count = cx.update(|cx| {
            cx.try_global::<crate::editor_log::EditorLog>()
                .map_or(0, |log| log.entries.len())
        });
        cx.update_window(handle.into(), |_, window, cx| {
            input.update(cx, |input, cx| {
                input.set_cursor_position(Position::new(0, 0), window, cx)
            });
            window.render_frame(cx);
            window.press(shortcut(), cx);
        })
        .unwrap();
        wait(cx, |cx| {
            cx.update(|cx| {
                cx.try_global::<crate::editor_log::EditorLog>()
                    .is_some_and(|log| log.entries.len() > count)
            })
        });
        editor.read_with(cx, |editor, cx| {
            assert_eq!(editor.tabs.len(), 1);
            assert_eq!(input.read(cx).selected_range(), 0..0);
        });
    }
}

#[gpui_kit::test]
#[ignore = "requires TypeScript and typescript-language-server in target/lsp-demo; uses a temporary project"]
fn real_tsx_definition_shortcut(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("main.tsx");
    let target = root.path().join("component.tsx");
    fs::write(root.path().join("tsconfig.json"), r#"{"compilerOptions":{"jsx":"preserve","target":"ES2022","module":"ESNext","moduleResolution":"bundler"},"include":["*.tsx"]}"#).unwrap();
    fs::write(&source, "// original on disk\n").unwrap();
    fs::write(&target, "/* 😀 */ export const Component = () => null;\n").unwrap();
    let (handle, editor) = setup(root.path(), true, cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.activate_window();
        editor.update(cx, |editor, cx| editor.open_file(&source, window, cx));
        let input = editor
            .read(cx)
            .active_document()
            .unwrap()
            .read(cx)
            .input
            .clone();
        input.update(cx, |input, cx| {
            input.set_value(
                "import { Component } from './component';\n/* 😀 */ const view = <Component />;\n",
                window,
                cx,
            );
            input.set_cursor_position(Position::new(1, 24), window, cx);
        });
        window.render_frame(cx);
        window.press(shortcut(), cx);
    })
    .unwrap();
    wait(cx, |cx| {
        editor.read_with(cx, |editor, cx| {
            editor.active_path(cx) == Some(target.canonicalize().unwrap())
        })
    });
    editor.read_with(cx, |editor, cx| {
        let input = editor.active_document().unwrap().read(cx).input.read(cx);
        assert_eq!(input.selected_text().to_string(), "Component");
        assert_eq!(editor.tabs.len(), 2);
    });
}
