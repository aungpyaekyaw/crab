use super::{Approval, Client, CodexConfig, CodexPanel, Conversation, state, thread_options};
use gpui_kit::{AppContext, TestAppContext, px, size};
use serde_json::json;

#[path = "question_tests.rs"]
mod question_tests;

#[gpui_kit::test]
fn send_and_stop_stay_inside_a_small_panel(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.update(gpui_kit::init);
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(700.)), |window, cx| {
        let view = cx.new(|cx| CodexPanel::new(window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
    for viewport in [size(px(400.), px(700.)), size(px(260.), px(400.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        for running in [false, true] {
            cx.update_window(handle.into(), |_, window, cx| {
                panel.update(cx, |panel, cx| {
                    panel.conversation.running = running;
                    cx.notify();
                });
                window.render_frame(cx);
                let bounds = window.find("codex-panel").bounds();
                for id in ["codex-send", "codex-stop"] {
                    let button = window.find(id);
                    assert!(button.visible(), "{id}, {viewport:?}, running={running}");
                    let button = button.bounds();
                    assert!(
                        button.left() >= bounds.left() && button.right() <= bounds.right(),
                        "{id}: {button:?} outside {bounds:?}"
                    );
                    assert!(
                        button.top() >= bounds.top() && button.bottom() <= bounds.bottom(),
                        "{id}: {button:?} outside {bounds:?}"
                    );
                    assert!(button.size.width > px(0.) && button.size.height > px(0.));
                }
            })
            .unwrap();
        }
    }
}

#[test]
fn json_lines_reject_truncated_invalid_and_oversized_messages() {
    smol::block_on(async {
        let mut reader = smol::io::Cursor::new(b"{\"text\":\"hello\"}\n{\"id\":2}\n");
        assert_eq!(
            super::client::read_message(&mut reader).await.unwrap()["text"],
            "hello"
        );
        assert_eq!(
            super::client::read_message(&mut reader).await.unwrap()["id"],
            2
        );
        for bytes in [b"".as_slice(), b"{}", b"not json\n", b"\xff\n"] {
            assert!(
                super::client::read_message(&mut smol::io::Cursor::new(bytes))
                    .await
                    .is_err()
            );
        }
        assert!(
            super::client::read_message(&mut smol::io::Cursor::new(vec![
                b' ';
                16 * 1024 * 1024 + 1
            ]))
            .await
            .is_err()
        );
    });
}

#[cfg(unix)]
fn fake_executable(root: &std::path::Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join("fake-codex");
    std::fs::write(&path, include_str!("fixtures/fake-codex.py")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path.to_str().unwrap().into()
}

#[cfg(unix)]
#[test]
fn transport_fails_pending_requests_when_server_exits() {
    smol::block_on(async {
        let root = tempfile::tempdir().unwrap();
        // Keep the event receiver alive while exercising response routing.
        let (client, _events) = Client::start(&fake_executable(root.path()), root.path())
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(client.request("test/exit", json!({})).await.is_err());
        assert!(client.error().is_some());
        assert!(client.request("model/list", json!({})).await.is_err());
    });
}

#[cfg(unix)]
#[gpui_kit::test]
fn sidebar_opens_refreshes_attaches_streams_and_interrupts(cx: &mut TestAppContext) {
    use crate::settings::Settings;
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let executable = fake_executable(root.path());
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut settings = Settings::load(root.path().join("settings.json"));
        settings.config.codex.executable = executable;
        cx.set_global(settings);
    });
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| CodexPanel::new(window, cx));
        view.update(cx, |panel, cx| panel.set_directory(root.path().into(), cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        panel.update(cx, |panel, cx| {
            panel.opened(window, cx);
            panel.opened(window, cx);
        });
    })
    .unwrap();
    let wait = |cx: &mut TestAppContext, predicate: fn(&CodexPanel) -> bool| {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|cx| predicate(panel.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cx.update(|cx| panic!("Timed out: {:?}", panel.read(cx).error));
    };
    wait(cx, |p| p.client.is_some());
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.conversation.thread = Some("thread".into());
            panel.account.clear();
            panel.models.clear();
            panel.opened(window, cx);
        });
    })
    .unwrap();
    wait(cx, |p| !p.busy());
    cx.update(|cx| {
        let panel = panel.read(cx);
        assert_eq!(panel.account, "apiKey");
        assert_eq!(panel.models[0].0, "test");
        assert_eq!(panel.conversation.thread.as_deref(), Some("thread"));
    });
    let attachment = root.path().join("context.txt");
    std::fs::write(&attachment, "Attached context").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("codex-attach-file", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![attachment.clone()])
    });
    wait(cx, |p| !p.busy());
    let context = format!("File: {}\nAttached context", attachment.display());
    cx.update(|cx| assert_eq!(panel.read(cx).attachment.as_deref(), Some(context.as_str())));
    // Cancelling or choosing an invalid file keeps the previous attachment.
    for choice in [None, Some(root.path().join("missing.txt"))] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("codex-attach-file", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.simulate_path_prompt_response(|_| choice.map(|path| vec![path]));
        wait(cx, |p| !p.busy());
        cx.update(|cx| assert_eq!(panel.read(cx).attachment.as_deref(), Some(context.as_str())));
    }
    for interrupt in [false, true] {
        cx.update_window(handle.into(), |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.conversation = Conversation::default();
                panel
                    .prompt
                    .update(cx, |input, cx| input.set_value("Test", window, cx));
                panel.send(window, cx);
            });
        })
        .unwrap();
        wait(cx, |p| !p.approvals.is_empty() && !p.working);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(panel.read(cx).conversation.rows[1].text, "Checking…");
            if !interrupt {
                assert_eq!(
                    panel.read(cx).conversation.rows[0].text,
                    format!("Test\n\nEditor context:\n{context}")
                );
                assert!(panel.read(cx).attachment.is_none());
            }
            panel.update(cx, |panel, cx| {
                panel.opened(window, cx);
                assert!(
                    !panel.working,
                    "Opening during a turn must not start a refresh"
                );
                assert!(panel.conversation.running);
            });
            if interrupt {
                window.click("codex-stop", cx);
            } else {
                window.click(("codex-decline", 0usize), cx);
            }
        })
        .unwrap();
        wait(cx, |p| !p.busy());
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(panel.read(cx).approvals.is_empty());
            if !interrupt {
                assert_eq!(panel.read(cx).conversation.rows[1].text, "Command denied.");
                assert!(window.find("codex-review").visible());
            }
        })
        .unwrap();
    }
    cx.update(|cx| panel.update(cx, |p, cx| p.disconnect(cx)));
}

#[test]
fn streamed_messages_are_scoped_and_completion_is_authoritative() {
    let mut state = Conversation {
        thread: Some("thread".into()),
        ..Default::default()
    };
    state.event(
        "turn/started",
        &json!({"threadId":"thread","turn":{"id":"turn"}}),
    );
    state.event(
        "item/agentMessage/delta",
        &json!({"threadId":"other","turnId":"turn","itemId":"a","delta":"wrong"}),
    );
    state.event(
        "item/agentMessage/delta",
        &json!({"threadId":"thread","turnId":"old","itemId":"a","delta":"wrong"}),
    );
    assert!(state.rows.is_empty());
    for text in ["Hello", " world"] {
        state.event(
            "item/agentMessage/delta",
            &json!({"threadId":"thread","turnId":"turn","itemId":"a","delta":text}),
        );
    }
    assert_eq!(state.rows[0].text, "Hello world");
    state.event("item/completed",&json!({"threadId":"thread","turnId":"turn","item":{"type":"agentMessage","id":"a","text":"Hello world!"}}));
    assert_eq!(state.rows.len(), 1);
    assert_eq!(state.rows[0].text, "Hello world!");
    assert!(state.event(
        "turn/completed",
        &json!({"threadId":"thread","turn":{"id":"turn","status":"interrupted"}})
    ));
    assert!(!state.running);
}

#[test]
fn progress_stays_collapsible_during_streaming_and_history_restores_row_kinds() {
    use state::RowKind;
    let mut state = Conversation {
        thread: Some("thread".into()),
        ..Default::default()
    };
    state.item(
        &json!({"id":"progress","type":"agentMessage","phase":"commentary","text":"Checking"}),
    );
    state.rows[0].expanded = true;
    state.event(
        "item/agentMessage/delta",
        &json!({"threadId":"thread","itemId":"progress","delta":" files…"}),
    );
    assert_eq!(state.rows[0].kind, RowKind::Activity);
    assert_eq!(state.rows[0].title, "Progress");
    assert_eq!(state.rows[0].text, "Checking files…");
    let progress =
        json!({"id":"progress","type":"agentMessage","phase":"commentary","text":"Checked files."});
    state.item(&progress);
    assert!(state.rows[0].expanded);
    assert_eq!(state.rows[0].text, "Checked files.");

    state.resume(&json!({"id":"thread","turns":[{"status":"completed","items":[
        {"id":"user","type":"userMessage","content":[{"text":"Fix it"}]},
        progress,
        {"id":"command","type":"commandExecution","command":"cargo test","status":"failed","aggregatedOutput":"failure details"},
        {"id":"files","type":"fileChange","status":"completed","changes":[{"path":"src/main.rs","diff":"-before\n+after"}]},
        {"id":"final","type":"agentMessage","phase":"final_answer","text":"**Done.**"},
        {"id":"legacy","type":"agentMessage","text":"Older reply without phase."}
    ]}]}));
    assert_eq!(
        state.rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        vec![
            RowKind::User,
            RowKind::Activity,
            RowKind::Activity,
            RowKind::Activity,
            RowKind::Assistant,
            RowKind::Assistant,
        ]
    );
    assert!(state.rows.iter().all(|row| !row.expanded));
    assert!(state.rows[2].title.contains("failed"));
    assert!(state.rows[2].text.contains("failure details"));
    assert!(state.rows[3].text.contains("-before\n+after"));
}

#[gpui_kit::test]
fn transcript_hides_activity_details_until_expanded(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.update(gpui_kit::init);
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(1000.)), |window, cx| {
        let view = cx.new(|cx| CodexPanel::new(window, cx));
        view.update(cx, |panel, _| {
            panel.conversation.item(&json!({"id":"command","type":"commandExecution","command":"cargo test","status":"completed","aggregatedOutput":"All tests passed"}));
            panel.conversation.item(&json!({"id":"answer","type":"agentMessage","phase":"final_answer","text":"**Fixed.**\n\n- Tests passed.\n\n```rust\nlet ready = true;\n```"}));
        });
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(("codex-activity-toggle", 0usize)).visible());
        assert!(
            window
                .try_find(("codex-activity-details", 0usize))
                .is_none()
        );
        assert!(window.find(("codex-message", 1usize)).visible());
        window.click(("codex-activity-toggle", 0usize), cx);
        window.render_frame(cx);
        assert!(window.find(("codex-activity-details", 0usize)).visible());
        assert!(panel.as_ref().unwrap().read(cx).conversation.rows[0].expanded);
        window.click(("codex-activity-toggle", 0usize), cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find(("codex-activity-details", 0usize))
                .is_none()
        );
    })
    .unwrap();
}
#[test]
fn permissions_are_explicit_and_login_urls_are_checked() {
    let a = Approval {
        id: json!("server-1"),
        method: "item/permissions/requestApproval".into(),
        params: json!({"permissions":{"network":{"enabled":true}}}),
    };
    assert_eq!(a.response(false), json!({"permissions":{},"scope":"turn"}));
    assert_eq!(a.response(true)["permissions"], a.params["permissions"]);
    assert_eq!(a.response(true)["scope"], "turn");
    assert!(state::login_url(
        "https://auth.openai.com/oauth/authorize?x=y"
    ));
    for url in [
        "file:///etc/passwd",
        "https://openai.com.evil.test",
        "https://user@auth.openai.com",
        "http://chatgpt.com",
    ] {
        assert!(!state::login_url(url));
    }
    let opts = thread_options(std::path::Path::new("/project"), &CodexConfig::default());
    assert_eq!(opts["sandbox"], "workspace-write");
    assert_eq!(opts["approvalPolicy"], "on-request");
    assert_eq!(opts["approvalsReviewer"], "user");
    assert_eq!(opts["config"]["model_verbosity"], "low");
}
#[gpui_kit::test]
fn sidebar_does_not_start_a_server_until_connect(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.update(gpui_kit::init);
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| CodexPanel::new(window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("codex-account").is_none());
        assert!(window.try_find("codex-account-refresh").is_none());
        window.click("codex-connect", cx);
        window.render_frame(cx);
        assert!(
            window
                .find("codex-error")
                .value()
                .unwrap()
                .contains("project directory")
        );
        assert!(panel.as_ref().unwrap().read(cx).client.is_none());
    })
    .unwrap();
}

#[test]
#[ignore = "requires installed Codex CLI and an existing signed-in account; sends a minimal read-only test prompt"]
fn real_app_server_turn() {
    smol::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let (client, events) = Client::start("codex", root.path()).await.unwrap();
        let models = client
            .request("model/list", json!({"limit":100}))
            .await
            .unwrap();
        assert!(models["data"].as_array().is_some());
        let config = CodexConfig {
            read_only: true,
            ..Default::default()
        };
        let mut options = thread_options(root.path(), &config);
        options["ephemeral"] = true.into();
        let thread = client.request("thread/start", options).await.unwrap();
        let id = thread["thread"]["id"].as_str().unwrap();
        client.request("turn/start",json!({"threadId":id,"input":[{"type":"text","text":"Reply with exactly: Crab connected. Do not use any tools."}]})).await.unwrap();
        let outcome = async {
            let mut text = String::new();
            loop {
                let event = events.recv().await.unwrap();
                if let Some(id) = event.get("id") {
                    client.unsupported(id.clone()).await.unwrap();
                }
                if event["method"] == "item/completed"
                    && event["params"]["item"]["type"] == "agentMessage"
                {
                    text.push_str(event["params"]["item"]["text"].as_str().unwrap_or(""));
                }
                if event["method"] == "turn/completed" {
                    assert_eq!(event["params"]["turn"]["status"], "completed", "{event}");
                    break;
                }
            }
            assert!(text.contains("Crab connected"), "{text}");
        };
        use smol::future::FutureExt;
        outcome
            .or(async {
                smol::Timer::after(std::time::Duration::from_secs(90)).await;
                panic!("Codex smoke test timed out");
            })
            .await;
    });
}
