use super::*;

#[test]
fn selected_typescript_runtime_uses_the_correct_server() {
    let root = tempfile::tempdir().unwrap();
    let sdk = root.path().join("typescript");
    std::fs::create_dir_all(sdk.join("lib")).unwrap();
    std::fs::write(sdk.join("lib/tsserver.js"), "").unwrap();
    let config = Config {
        typescript_sdk: sdk.display().to_string(),
        ..Default::default()
    };
    std::fs::write(
        sdk.join("package.json"),
        r#"{"name":"typescript","version":"5.9.0"}"#,
    )
    .unwrap();
    let command = command(root.path(), Service::TypeScript, &config).unwrap();
    assert_eq!(command.get_program(), "typescript-language-server");
    // The runtime is sent in initialize.options.tsserver.path, not an unsupported CLI flag.
    assert!(command.get_args().next().is_none());
    std::fs::write(
        sdk.join("package.json"),
        r#"{"name":"typescript","version":"7.0.0"}"#,
    )
    .unwrap();
    let native = super::command(root.path(), Service::TypeScript, &config).unwrap();
    assert_eq!(native.get_program(), "node");
    assert_eq!(
        native.get_args().collect::<Vec<_>>(),
        vec![
            sdk.join("bin/tsc").as_os_str(),
            std::ffi::OsStr::new("--lsp")
        ]
    );
}

#[test]
#[ignore = "requires TypeScript in target/lsp-demo/node_modules; writes only to a temporary directory"]
fn real_selected_typescript_runtime() {
    let root = tempfile::tempdir().unwrap();
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/lsp-demo");
    let config = Config {
        typescript_sdk: demo.join("node_modules/typescript").display().to_string(),
        typescript: crate::settings::Tool {
            command: demo
                .join("node_modules/typescript-language-server/lib/cli.mjs")
                .display()
                .to_string(),
            enabled: true,
        },
        ..Default::default()
    };
    smol::block_on(async {
        let server = client::Client::start(
            command(root.path(), Service::TypeScript, &config).unwrap(),
            root.path(),
            Service::TypeScript,
            &config.typescript_sdk,
        )
        .await
        .unwrap();
        let path = root.path().join("runtime.ts");
        let uri = uri(&path).unwrap();
        server.notify("textDocument/didOpen", json!({"textDocument":{"uri":uri,"languageId":"typescript","version":1,"text":"const user = { name: 'Ada' };\nuser.na"}})).await.unwrap();
        let result = server
            .request(
                "textDocument/completion",
                json!({"textDocument":{"uri":uri},"position":{"line":1,"character":7}}),
            )
            .await
            .unwrap();
        assert!(
            result.to_string().contains("\"label\":\"name\""),
            "{result}"
        );
    });
}

#[test]
fn lsp_frames_use_byte_lengths_and_reject_bad_headers() {
    smol::block_on(async {
        let body = serde_json::to_vec(&json!({"text":"한글😀"})).unwrap();
        let frame = [
            format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes(),
            body.clone(),
        ]
        .concat();
        let mut stream = smol::io::Cursor::new([frame.clone(), frame].concat());
        assert_eq!(
            client::read_message(&mut stream).await.unwrap()["text"],
            "한글😀"
        );
        assert_eq!(
            client::read_message(&mut stream).await.unwrap()["text"],
            "한글😀"
        );
        for bytes in [
            b"Content-Length: 999999999\r\n\r\n".as_slice(),
            b"Content-Length: 1\r\nContent-Length: 1\r\n\r\n{}",
            b"Oops\r\n\r\n",
            b"Content-Length: 5\r\n\r\n{}",
        ] {
            assert!(
                client::read_message(&mut smol::io::Cursor::new(bytes))
                    .await
                    .is_err()
            );
        }
    });
}

pub(super) fn document(root: &Path, path: &Path, service: Service, text: &str) -> DocumentServices {
    DocumentServices {
        uri: uri(path).unwrap(),
        language: language_id(path).unwrap(),
        servers: vec![Arc::new(Server {
            root: root.into(),
            service,
            config: Config::default(),
            client: smol::lock::Mutex::new(None),
            reported_error: Mutex::new(None),
        })],
        snapshot: Mutex::new(Snapshot {
            text: text.into(),
            version: 1,
            saved: 0,
        }),
        sent: smol::lock::Mutex::new(HashMap::new()),
    }
}

#[gpui_kit::test]
#[ignore = "requires npm packages in target/lsp-demo; see README"]
fn real_editor_completion(cx: &mut gpui_kit::TestAppContext) {
    cx.executor().allow_parking();
    use gpui_kit::{
        base::Root,
        component::input::{Editor, EditorState},
        test::TestWindowExt,
        *,
    };
    struct View(Entity<EditorState>);
    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Editor::new(&self.0).size_full()
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/lsp-demo");
    let text = "const user = { name: 'Ada' };\nuser.na";
    let services = Arc::new(document(
        &root,
        &root.join("completion-test.ts"),
        Service::TypeScript,
        text,
    ));
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::editor::init(cx);
    });
    let mut input = None;
    let handle = cx.add_window(|window, cx| {
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("typescript")
                .default_value(text);
            state.lsp_mut().completion_provider = Some(std::rc::Rc::new(Provider(services)));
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
            input.set_cursor_position(lsp_types::Position::new(1, 7), window, cx);
        });
        window.render_frame(cx);
        window.input("m", cx);
    })
    .unwrap();
    let mut opened = false;
    for _ in 0..200 {
        cx.run_until_parked();
        opened = cx.update(|cx| input.read(cx).completion_menu_state().open);
        if opened {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(opened, "Typing must open the real completion popup");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("completion-menu").is_some());
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            input.read(cx).value().as_ref(),
            "const user = { name: 'Ada' };\nuser.name"
        );
    });
}

#[test]
#[ignore = "requires npm packages in target/lsp-demo; see README"]
fn real_typescript_tailwind_eslint_and_prettier() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/lsp-demo");
    assert!(
        root.join("node_modules").exists(),
        "Install demo dependencies first"
    );
    std::fs::write(root.join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"jsx":"preserve","target":"ES2022"},"include":["*.ts","*.tsx"]}"#).unwrap();
    std::fs::write(
        root.join("eslint.config.mjs"),
        r#"export default [{ files: ['**/*.js'], rules: { 'no-unused-vars': 'error' } }];"#,
    )
    .unwrap();
    std::fs::write(root.join("styles.css"), "@import 'tailwindcss';\n").unwrap();
    let ts = "const user = { name: 'Ada' };\nuser.na";
    let jsx = "export const Demo = () => <div className=\"p-4 bg-r\">Hello</div>;";
    std::fs::write(root.join("demo.ts"), ts).unwrap();
    std::fs::write(root.join("demo.tsx"), jsx).unwrap();
    std::fs::write(root.join("demo.js"), "const unused = 1;\n").unwrap();
    smol::block_on(async {
        let ts_doc = document(&root, &root.join("demo.ts"), Service::TypeScript, ts);
        let (_, clients) = ts_doc.sync().await;
        assert_eq!(clients.len(), 1, "{}", ts_doc.servers[0].status());
        let completions = clients[0]
            .1
            .request(
                "textDocument/completion",
                json!({"textDocument":{"uri":ts_doc.uri},"position":{"line":1,"character":7}}),
            )
            .await
            .unwrap();
        assert!(
            completions.to_string().contains("\"label\":\"name\""),
            "{completions}"
        );
        assert!(
            serde_json::from_value::<lsp_types::CompletionResponse>(completions.clone()).is_ok(),
            "{completions}"
        );
        ts_doc.update("const age: number = 'wrong';\n", false);
        let mut errors = vec![];
        for _ in 0..30 {
            errors = ts_doc.poll().await.1;
            if !errors.is_empty() {
                break;
            }
            smol::Timer::after(Duration::from_millis(200)).await;
        }
        assert!(
            errors.iter().any(|d| d.message.contains("not assignable")),
            "{errors:?}"
        );
        let eslint = document(
            &root,
            &root.join("demo.js"),
            Service::Eslint,
            "const unused = 1;\n",
        );
        let mut lint = vec![];
        for _ in 0..30 {
            lint = eslint.poll().await.1;
            if !lint.is_empty() {
                break;
            }
            smol::Timer::after(Duration::from_millis(200)).await;
        }
        assert!(
            lint.iter().any(|d| d.message.contains("unused")),
            "{}: {lint:?}",
            eslint.servers[0].status()
        );
        let tailwind = document(&root, &root.join("demo.tsx"), Service::Tailwind, jsx);
        let (_, clients) = tailwind.sync().await;
        assert_eq!(clients.len(), 1, "{}", tailwind.servers[0].status());
        let mut classes = Value::Null;
        for _ in 0..30 {
            classes = clients[0].1.request("textDocument/completion", json!({"textDocument":{"uri":tailwind.uri},"position":{"line":0,"character":jsx.find("bg-r").unwrap()+4},"context":{"triggerKind":1}})).await.unwrap();
            if classes.to_string().contains("bg-red-500") {
                break;
            }
            smol::Timer::after(Duration::from_millis(200)).await;
        }
        assert!(
            classes.to_string().contains("bg-red-500"),
            "{}: {classes}",
            tailwind.servers[0].status()
        );
        let hover = clients[0].1.request("textDocument/hover", json!({"textDocument":{"uri":tailwind.uri},"position":{"line":0,"character":jsx.find("p-4").unwrap()+1}})).await.unwrap();
        assert!(hover.to_string().contains("padding"), "{hover}");
        let formatted = format(
            root.join("demo.js"),
            "const item={name:'Ada',count:1}".into(),
            Config::default(),
        )
        .await
        .unwrap();
        assert_eq!(formatted, "const item = { name: \"Ada\", count: 1 };\n");
    });
}

#[test]
fn service_failures_are_reported_once_across_shared_documents() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.ts");
    let mut first = document(root.path(), &path, Service::TypeScript, "const a = 1;");
    let server = Arc::get_mut(&mut first.servers[0]).unwrap();
    server.config.typescript.command = root.path().join("missing-server").display().to_string();
    let mut second = document(root.path(), &path, Service::TypeScript, "const b = 2;");
    second.servers = first.servers.clone();
    smol::block_on(async {
        let (_, diagnostics, errors) = first.poll().await;
        assert!(diagnostics.is_empty());
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].source, "TypeScript");
        assert_eq!(errors[0].path, root.path());
        assert!(errors[0].message.contains("Could not start TypeScript"));
        assert!(first.poll().await.2.is_empty());
        assert!(second.poll().await.2.is_empty());
        *first.servers[0].client.lock().await = Some(Err("server exited unexpectedly".into()));
        assert_eq!(
            second.poll().await.2[0].message,
            "server exited unexpectedly"
        );
    });
}

#[gpui_kit::test]
fn file_service_statuses_only_include_enabled_servers_attached_to_that_document(
    cx: &mut gpui_kit::TestAppContext,
) {
    use indicator::ServiceState;
    let first_root = tempfile::tempdir().unwrap();
    let second_root = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        init(cx);
        let mut settings = Settings::load(first_root.path().join("settings.json"));
        settings.config.tailwind.enabled = false;
        cx.set_global(settings);
        let first = DocumentServices::new(&first_root.path().join("a.ts"), "", cx).unwrap();
        let second = DocumentServices::new(&second_root.path().join("b.ts"), "", cx).unwrap();
        assert_eq!(
            first
                .statuses()
                .iter()
                .map(|s| s.service)
                .collect::<Vec<_>>(),
            vec![Service::TypeScript, Service::Eslint]
        );
        assert!(
            first
                .statuses()
                .iter()
                .all(|s| s.root == first_root.path() && s.state == ServiceState::Starting)
        );
        assert!(
            second
                .statuses()
                .iter()
                .all(|s| s.root == second_root.path())
        );
        *smol::block_on(first.servers[0].client.lock()) = Some(Err("Failed to initialize".into()));
        assert_eq!(
            first.statuses()[0].state,
            ServiceState::Failed("Failed to initialize".into())
        );
        assert_eq!(second.statuses()[0].state, ServiceState::Starting);
        assert!(DocumentServices::new(&first_root.path().join("main.rs"), "", cx).is_none());
        cx.global_mut::<Settings>().config.typescript.enabled = false;
        cx.global_mut::<Settings>().config.eslint.enabled = false;
        let disabled =
            DocumentServices::new(&first_root.path().join("disabled.ts"), "", cx).unwrap();
        assert!(disabled.statuses().is_empty());
    });
}
