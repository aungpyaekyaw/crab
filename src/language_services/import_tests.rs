use super::*;
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, Render, Styled, TestAppContext, Window, WindowHandle,
    base::Root,
    component::input::{Editor, EditorState},
    test::TestWindowExt,
};
use lsp_types::Position;
use std::rc::Rc;

struct View(Entity<EditorState>);
impl Render for View {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Editor::new(&self.0)
            .readonly(self.0.read(cx).is_readonly())
            .size_full()
    }
}

fn editor(
    cx: &mut TestAppContext,
    services: Arc<DocumentServices>,
    text: &str,
) -> (WindowHandle<Root>, Entity<EditorState>) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
        crate::menu::init(cx);
    });
    let mut input = None;
    let handle = cx.add_window(|window, cx| {
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("typescript")
                .default_value(text);
            let provider = Rc::new(Provider(services));
            state.lsp_mut().completion_provider = Some(provider.clone());
            state.lsp_mut().code_action_providers = vec![provider];
            state
        });
        input = Some(state.clone());
        let view = cx.new(|_| View(state));
        Root::new(view, window, cx)
    });
    let input = input.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.activate_window();
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            let line = text.lines().count() - 1;
            input.set_cursor_position(
                Position::new(
                    line as u32,
                    text.lines().last().unwrap().chars().count() as u32,
                ),
                window,
                cx,
            );
        });
        window.render_frame(cx);
    })
    .unwrap();
    (handle, input)
}

fn wait(cx: &mut TestAppContext, mut condition: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if condition(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("Timed out waiting for language service");
}

fn fake_document(root: &Path, text: &str) -> Arc<DocumentServices> {
    let mut command = std::process::Command::new("python3");
    command.arg(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/language_services/fixtures/import_server.py"),
    );
    let client = smol::block_on(client::Client::start(
        command,
        root,
        Service::TypeScript,
        "",
    ))
    .unwrap();
    let mut document =
        super::tests::document(root, &root.join("main.ts"), Service::TypeScript, text);
    *Arc::get_mut(&mut document.servers[0])
        .unwrap()
        .client
        .get_mut() = Some(Ok(client));
    Arc::new(document)
}

#[gpui_kit::test]
fn import_completion_resolves_applies_and_undoes_together(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let text = "const icon = '😀'; make";
    let (handle, input) = editor(cx, fake_document(root.path(), text), text);
    cx.update_window(handle.into(), |_, window, cx| window.input("T", cx))
        .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).completion_menu_state().open)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        assert_eq!(
            input.read(cx).completion_menu_state().items[0]
                .detail
                .as_deref(),
            Some("./tea")
        );
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    let expected = "import { makeTea } from \"./tea\";\n\nconst icon = '😀'; makeTea";
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).value().as_ref() == expected)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        assert_eq!(input.read(cx).selections().len(), 1);
        assert_eq!(
            input.read(cx).selected_range(),
            expected.len()..expected.len()
        );
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(input.read(cx).value().as_ref(), format!("{text}T"));
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-shift-z"
            } else {
                "ctrl-shift-z"
            },
            cx,
        );
        assert_eq!(input.read(cx).value().as_ref(), expected);
        assert_eq!(input.read(cx).selections().len(), 1);
        assert_eq!(
            input.read(cx).selected_range(),
            expected.len()..expected.len()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn import_completion_rejects_edits_and_readonly_during_resolution(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let text = "// 😀\nmake";
    let (handle, input) = editor(cx, fake_document(root.path(), text), text);
    for readonly in [false, true] {
        cx.update_window(handle.into(), |_, window, cx| {
            input.update(cx, |input, cx| {
                input.set_readonly(false, cx);
                input.set_value(text, window, cx);
                input.set_cursor_position(Position::new(1, 4), window, cx);
            });
            window.input("T", cx);
        })
        .unwrap();
        wait(cx, |cx| {
            cx.update(|cx| input.read(cx).completion_menu_state().open)
        });
        cx.update_window(handle.into(), |_, window, cx| {
            input.update(cx, |input, cx| {
                let item = input.completion_menu_state().items[0].clone();
                input.insert_completion(&item, "// 😀\n".len()..input.value().len(), window, cx);
                if readonly {
                    input.set_readonly(true, cx);
                } else {
                    input.set_value("// 😀\nmakeT!", window, cx);
                }
            });
        })
        .unwrap();
        for _ in 0..12 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(25));
        }
        cx.update(|cx| {
            assert_eq!(
                input.read(cx).value().as_ref(),
                if readonly {
                    "// 😀\nmakeT"
                } else {
                    "// 😀\nmakeT!"
                }
            )
        });
    }
}

#[gpui_kit::test]
fn import_quick_fix_menu_applies_and_undoes(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let text = "makeTea();";
    let services = fake_document(root.path(), text);
    let (handle, input) = editor(cx, services, text);
    cx.update_window(handle.into(), |_, window, cx| window.press("alt-enter", cx))
        .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).code_action_menu_state().open)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).value().starts_with("import"))
    });
    cx.update_window(handle.into(), |_, window, cx| {
        assert_eq!(
            input.read(cx).value().as_ref(),
            "import { makeTea } from \"./tea\";\n\nmakeTea();"
        );
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        assert_eq!(input.read(cx).value().as_ref(), text);
    })
    .unwrap();
}

#[gpui_kit::test]
#[ignore = "requires TypeScript and typescript-language-server in target/lsp-demo; uses a temporary project"]
fn real_import_completion_and_quick_fix(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/lsp-demo/node_modules");
    std::fs::write(root.path().join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"target":"ES2022","module":"ESNext"},"include":["*.ts"]}"#).unwrap();
    std::fs::write(
        root.path().join("tea.ts"),
        "export function makeTea() { return 'tea'; }\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("other.ts"),
        "export function makeTea() { return 'other'; }\n",
    )
    .unwrap();
    let text = "// 😀\nmakeT";
    let mut services = super::tests::document(
        root.path(),
        &root.path().join("main.ts"),
        Service::TypeScript,
        text,
    );
    let config = &mut Arc::get_mut(&mut services.servers[0]).unwrap().config;
    config.typescript.command = demo
        .join("typescript-language-server/lib/cli.mjs")
        .display()
        .to_string();
    config.typescript_sdk = demo.join("typescript").display().to_string();
    let services = Arc::new(services);
    let (handle, input) = editor(cx, services.clone(), text);
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |input, cx| input.show_completions(window, cx));
    })
    .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).completion_menu_state().open)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |input, cx| {
            let items = &input.completion_menu_state().items;
            let matches: Vec<_> = items
                .iter()
                .filter(|item| item.label == "makeTea")
                .collect();
            assert_eq!(
                matches.len(),
                2,
                "must retain both module choices: {matches:?}"
            );
            let item = matches
                .iter()
                .find(|item| {
                    item.detail
                        .as_deref()
                        .is_some_and(|detail| detail.contains("./tea"))
                })
                .unwrap();
            let item = (**item).clone();
            input.insert_completion(&item, "// 😀\n".len()..text.len(), window, cx);
        });
    })
    .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).value().contains("import { makeTea }"))
    });
    cx.update_window(handle.into(), |_, window, cx| {
        let result = input.read(cx).value().to_string();
        assert!(result.contains("from \"./tea\""), "{result}");
        assert!(result.ends_with("makeTea"), "{result}");
        input.update(cx, |input, cx| {
            input.set_value("makeTea();\n", window, cx);
            input.set_cursor_position(Position::new(0, 3), window, cx);
        });
    })
    .unwrap();
    services.update("makeTea();\n", false);
    let mut found = false;
    for _ in 0..40 {
        if !smol::block_on(services.poll()).1.is_empty() {
            found = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(found, "TypeScript must diagnose the missing import");
    cx.update_window(handle.into(), |_, window, cx| window.press("alt-enter", cx))
        .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).code_action_menu_state().open)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        let actions = &input.read(cx).code_action_menu_state().items;
        assert_eq!(actions.len(), 2, "{actions:?}");
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    wait(cx, |cx| {
        cx.update(|cx| input.read(cx).value().contains("import { makeTea }"))
    });
}
