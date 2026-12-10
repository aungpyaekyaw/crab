use super::{ClaudePanel, Client, Conversation, client::Launch, state};
use gpui_kit::{AppContext, BorrowAppContext, TestAppContext, px, size};
use serde_json::json;

#[test]
fn json_lines_reject_truncated_invalid_and_oversized_messages() {
    smol::block_on(async {
        let mut reader = smol::io::Cursor::new(b"{\"type\":\"a\"}\n\n{\"type\":\"b\"}\n");
        for expected in ["a", "b"] {
            assert_eq!(
                super::client::read_message(&mut reader).await.unwrap()["type"],
                expected
            );
        }
        for bytes in [b"".as_slice(), b"{}", b"not json\n", b"\xff\n"] {
            assert!(
                super::client::read_message(&mut smol::io::Cursor::new(bytes))
                    .await
                    .is_err()
            );
        }
    });
}

#[test]
fn command_uses_stream_json_and_stdio_permissions() {
    let mut launch = Launch {
        model: " sonnet ".into(),
        permission_mode: "plan",
        cloud_provider: false,
    };
    let command = super::client::cli_command(
        "/opt/claude/bin/claude",
        std::path::Path::new("/project"),
        &launch,
        Some("/usr/bin".into()),
    )
    .unwrap();
    let args: Vec<_> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let joined = args.join(" ");
    for expected in [
        "-p",
        "--input-format stream-json",
        "--output-format stream-json",
        "--permission-prompt-tool stdio",
        "--permission-mode plan",
        "--model sonnet",
    ] {
        assert!(joined.contains(expected), "{joined}");
    }
    let path = command
        .get_envs()
        .find(|(k, _)| *k == "PATH")
        .and_then(|(_, v)| v)
        .unwrap();
    assert!(path.to_string_lossy().starts_with("/opt/claude/bin"));
    let removed = |command: &std::process::Command, name: &str| {
        command.get_envs().any(|(k, v)| k == name && v.is_none())
    };
    assert!(removed(&command, "CLAUDECODE"));
    // By default the CLI uses the Anthropic account, not a provider from the shell.
    for name in [
        "CLAUDE_CODE_USE_BEDROCK",
        "AWS_BEARER_TOKEN_BEDROCK",
        "ANTHROPIC_MODEL",
    ] {
        assert!(removed(&command, name), "{name}");
    }
    let status = super::client::auth_command(
        "claude",
        std::path::Path::new("/project"),
        false,
        None,
        &["status", "--json"],
    )
    .unwrap();
    assert!(removed(&status, "CLAUDE_CODE_USE_BEDROCK"));
    launch.cloud_provider = true;
    let command =
        super::client::cli_command("claude", std::path::Path::new("/project"), &launch, None)
            .unwrap();
    assert!(!removed(&command, "CLAUDE_CODE_USE_BEDROCK"));
    assert!(removed(&command, "CLAUDECODE"));
}

#[test]
fn streamed_text_is_replaced_by_the_final_message_and_tools_collect_results() {
    use state::RowKind;
    let mut state = Conversation::default();
    state.message(&json!({"type":"system","subtype":"init","session_id":"s"}));
    state.user("Fix it");
    state.running = true;
    let delta = |text: &str| json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":text}}});
    state.message(&json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m"}}}));
    // Subagent stream events never reach the top-level transcript.
    state.message(&json!({"type":"stream_event","parent_tool_use_id":"task","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hidden"}}}));
    for text in ["Hello", " world"] {
        state.message(&delta(text));
    }
    assert_eq!(state.rows[1].text, "Hello world");
    // The CLI sends the final block on its own, so its index differs from the stream.
    state.message(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"text","text":"Hello world!"}]}}));
    state.message(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"cargo test"}}]}}));
    state.message(&json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"t","is_error":true,"content":[{"type":"text","text":"1 failed"}]}]}}));
    state.message(&json!({"type":"assistant","parent_tool_use_id":"t","message":{"id":"sub","content":[{"type":"text","text":"Looking"}]}}));
    assert_eq!(
        state.rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
        vec![
            RowKind::User,
            RowKind::Assistant,
            RowKind::Activity,
            RowKind::Activity
        ]
    );
    assert_eq!(state.rows[1].text, "Hello world!");
    assert_eq!(state.rows[2].title, "Bash · cargo test · failed");
    assert!(state.rows[2].text.contains("1 failed"));
    assert_eq!(state.rows[3].title, "Subagent");
    assert!(state.message(&json!({"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"s2","total_cost_usd":0.5})));
    assert!(!state.running);
    assert_eq!(state.session.as_deref(), Some("s2"));
    assert_eq!(state.error.as_deref(), Some("Claude stopped this task."));
    assert_eq!(state.cost, 0.5);
}

#[test]
fn api_failures_explain_what_to_do() {
    let mut state = Conversation::default();
    state.running = true;
    state.message(&json!({"type":"assistant","parent_tool_use_id":null,"error":"authentication_failed","message":{"id":"x","content":[{"type":"text","text":"Failed to authenticate. API Error: 403"}]}}));
    assert!(
        state
            .error
            .as_deref()
            .unwrap()
            .contains("could not authenticate")
    );
    // The generic result text must not replace the specific explanation.
    assert!(state.message(&json!({"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate. API Error: 403"})));
    assert!(
        state
            .error
            .as_deref()
            .unwrap()
            .contains("could not authenticate")
    );
    assert_eq!(state.rows[0].text, "Failed to authenticate. API Error: 403");
    // The explanation belongs to that turn only.
    state.running = true;
    state.message(
        &json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":""}),
    );
    assert_eq!(state.error.as_deref(), Some("Claude stopped this task."));
}

#[test]
fn approvals_questions_and_settings_map_to_the_cli_protocol() {
    let request = json!({"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf target"},"decision_reason":"Not in allow list"});
    let approval = state::Approval::from_request("r".into(), &request);
    assert_eq!(
        approval.response(true),
        json!({"behavior":"allow","updatedInput":{"command":"rm -rf target"}})
    );
    assert_eq!(approval.response(false)["behavior"], "deny");
    assert!(approval.description().contains("rm -rf target"));
    assert!(approval.description().contains("Not in allow list"));

    let input = json!({"questions":[{"question":"Which?","header":"Pick","options":[{"label":"A"},{"label":"B"}],"multiSelect":false}]});
    let questions = state::questions(&input);
    assert_eq!(questions[0].options, ["A", "B"]);
    let answer = state::answer(&input, &[("Which?".into(), "B".into())]);
    assert_eq!(answer["behavior"], "allow");
    assert_eq!(answer["updatedInput"]["answers"]["Which?"], "B");
    assert_eq!(answer["updatedInput"]["questions"], input["questions"]);

    let mut config = crate::settings::ClaudeConfig::default();
    assert_eq!(config.executable, "claude");
    assert!(!config.cloud_provider);
    assert_eq!(state::permission_mode(&config), "acceptEdits");
    config.read_only = true;
    assert_eq!(state::permission_mode(&config), "plan");

    let init = json!({"models":[{"value":"default","displayName":"Default"},{"value":"opus","displayName":"Opus"}],"account":{"email":"a@b.test","subscriptionType":"max"}});
    assert_eq!(state::models(&init), [("opus".into(), "Opus".into())]);
    assert_eq!(state::account(&init, &json!(null)), "a@b.test · max");
    let status = json!({"loggedIn":true,"email":"a@b.test","subscriptionType":"pro","apiProvider":"firstParty"});
    assert_eq!(
        state::account(&json!({"account":{}}), &status),
        "a@b.test · pro"
    );
    assert_eq!(
        state::account(&json!({"account":{}}), &json!({"apiProvider":"bedrock"})),
        "Cloud provider · bedrock"
    );
    assert_eq!(
        state::account(&json!({"account":{}}), &json!(null)),
        "Connected"
    );
}

#[cfg(unix)]
fn fake_executable(root: &std::path::Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join("fake-claude");
    std::fs::write(&path, include_str!("fixtures/fake-claude.py")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path.to_str().unwrap().into()
}

#[cfg(unix)]
#[test]
fn transport_reports_exit_and_fails_later_requests() {
    smol::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let launch = Launch {
            model: String::new(),
            permission_mode: "acceptEdits",
            cloud_provider: false,
        };
        let (client, events, init) =
            Client::start(&fake_executable(root.path()), root.path(), &launch)
                .await
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(init["account"]["email"], "dev@example.test");
        assert_eq!(events.recv().await.unwrap()["subtype"], "init");
        assert!(client.request(json!({"subtype":"exit"})).await.is_err());
        assert!(client.error().is_some());
        assert!(
            client
                .request(json!({"subtype":"interrupt"}))
                .await
                .is_err()
        );
    });
}

#[cfg(unix)]
#[test]
fn startup_failure_includes_stderr_and_exit_status() {
    use std::os::unix::fs::PermissionsExt;
    smol::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("broken-claude");
        std::fs::write(&executable, "#!/bin/sh\necho 'Not logged in' >&2\nexit 3\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let launch = Launch {
            model: String::new(),
            permission_mode: "acceptEdits",
            cloud_provider: false,
        };
        let error = match Client::start(executable.to_str().unwrap(), root.path(), &launch).await {
            Ok(_) => panic!("Broken CLI unexpectedly started"),
            Err(e) => e.to_string(),
        };
        assert!(error.contains("Not logged in"), "{error}");
        assert!(error.contains('3'), "{error}");
    });
}

#[cfg(unix)]
#[gpui_kit::test]
fn sidebar_connects_streams_denies_and_interrupts(cx: &mut TestAppContext) {
    use crate::settings::Settings;
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let executable = fake_executable(root.path());
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut settings = Settings::load(root.path().join("settings.json"));
        settings.config.claude.executable = executable;
        cx.set_global(settings);
    });
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| ClaudePanel::new(window, cx));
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
    let wait = |cx: &mut TestAppContext, predicate: fn(&ClaudePanel) -> bool| {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|cx| predicate(panel.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cx.update(|cx| panic!("Timed out: {:?}", panel.read(cx).error));
    };
    wait(cx, |p| {
        p.client.is_some() && p.conversation.session.is_some()
    });
    cx.update(|cx| {
        let panel = panel.read(cx);
        assert_eq!(panel.account, "dev@example.test");
        assert_eq!(panel.models, [("test-model".into(), "Test model".into())]);
        assert_eq!(panel.active.permission_mode, "acceptEdits");
    });
    // Read-only applies to the next task without reconnecting.
    cx.update(|cx| cx.update_global::<Settings, _>(|s, _| s.config.claude.read_only = true));
    for interrupt in [false, true] {
        cx.update_window(handle.into(), |_, window, cx| {
            panel.update(cx, |panel, cx| {
                panel.conversation.rows.clear();
                panel.attachment = Some("File: notes.txt\nContext".into());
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
            let p = panel.read(cx);
            assert_eq!(
                p.conversation.rows[0].text,
                "Test\n\nEditor context:\nFile: notes.txt\nContext"
            );
            assert_eq!(p.conversation.rows[1].text, "Checking…");
            assert_eq!(p.conversation.rows[2].title, "Bash · Print test");
            assert!(p.attachment.is_none());
            assert_eq!(p.active.permission_mode, "plan");
            assert!(window.find(("claude-approval", 0usize)).visible());
            if interrupt {
                window.click("claude-stop", cx);
            } else {
                window.click(("claude-decline", 0usize), cx);
            }
        })
        .unwrap();
        wait(cx, |p| !p.busy());
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let p = panel.read(cx);
            assert!(p.approvals.is_empty());
            if interrupt {
                assert_eq!(
                    p.conversation.error.as_deref(),
                    Some("Claude stopped this task.")
                );
            } else {
                assert!(p.conversation.error.is_none());
                assert!(p.conversation.rows[2].title.ends_with("failed"));
                assert_eq!(p.conversation.rows[3].text, "Command denied (plan).");
            }
        })
        .unwrap();
    }
    cx.update(|cx| panel.update(cx, |p, cx| p.disconnect(cx)));
    cx.update(|cx| assert!(panel.read(cx).client.is_none()));
}

#[cfg(unix)]
#[gpui_kit::test]
fn signed_out_cli_offers_sign_in_then_connects(cx: &mut TestAppContext) {
    use crate::settings::Settings;
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.executor().allow_parking();
    let root = tempfile::tempdir().unwrap();
    let executable = fake_executable(root.path());
    std::fs::write(root.path().join("signed-out"), "").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut settings = Settings::load(root.path().join("settings.json"));
        settings.config.claude.executable = executable;
        cx.set_global(settings);
    });
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| ClaudePanel::new(window, cx));
        view.update(cx, |panel, cx| panel.set_directory(root.path().into(), cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
    let wait = |cx: &mut TestAppContext, predicate: fn(&ClaudePanel) -> bool| {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|cx| predicate(panel.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        cx.update(|cx| panic!("Timed out: {:?}", panel.read(cx).error));
    };
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |panel, cx| panel.opened(window, cx));
    })
    .unwrap();
    wait(cx, |p| p.signed_out && !p.working);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(panel.read(cx).client.is_none());
        assert!(
            window
                .find("claude-error")
                .value()
                .unwrap()
                .contains("Anthropic account")
        );
        window.click("claude-sign-in", cx);
    })
    .unwrap();
    wait(cx, |p| p.client.is_some());
    cx.update(|cx| {
        let p = panel.read(cx);
        assert!(!p.signed_out && p.error.is_none());
        assert_eq!(p.account, "dev@example.test");
    });
    cx.update(|cx| panel.update(cx, |p, cx| p.disconnect(cx)));
}

#[gpui_kit::test]
fn sidebar_does_not_start_the_cli_until_a_project_is_open(cx: &mut TestAppContext) {
    use gpui_kit::{base::Root, test::TestWindowExt};
    cx.update(gpui_kit::init);
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| ClaudePanel::new(window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("claude-connect", cx);
        window.render_frame(cx);
        assert!(
            window
                .find("claude-error")
                .value()
                .unwrap()
                .contains("project directory")
        );
        assert!(panel.as_ref().unwrap().read(cx).client.is_none());
    })
    .unwrap();
}

#[test]
#[ignore = "requires an installed, signed-in Claude Code CLI; sends one minimal prompt with tools disabled by plan mode"]
fn real_cli_turn() {
    smol::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let launch = Launch {
            model: String::new(),
            permission_mode: "plan",
            cloud_provider: false,
        };
        let (client, events, init) = Client::start("claude", root.path(), &launch).await.unwrap();
        assert!(init["models"].as_array().is_some(), "{init}");
        client
            .send_user(
                "Reply with exactly: Tiny Editor connected. Do not use any tools.".into(),
                None,
            )
            .await
            .unwrap();
        let outcome = async {
            let mut state = Conversation::default();
            loop {
                let event = events.recv().await.unwrap();
                if event["type"] == "control_request" {
                    let id = event["request_id"].as_str().unwrap().to_owned();
                    client
                        .respond(
                            id,
                            json!({"behavior":"deny","message":"No tools in this test"}),
                        )
                        .await
                        .unwrap();
                }
                if state.message(&event) {
                    break;
                }
            }
            assert!(state.error.is_none(), "{:?}", state.error);
            assert!(
                state
                    .rows
                    .iter()
                    .any(|r| r.text.contains("Tiny Editor connected")),
                "{:?}",
                state.rows
            );
        };
        use smol::future::FutureExt;
        outcome
            .or(async {
                smol::Timer::after(std::time::Duration::from_secs(120)).await;
                panic!("Claude smoke test timed out");
            })
            .await;
    });
}
