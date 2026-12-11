use super::*;
use gpui_kit::{base::Root, test::TestWindowExt};

#[cfg(unix)]
#[gpui_kit::test]
fn questions_show_choices_and_send_answers_over_stdio(cx: &mut TestAppContext) {
    use crate::settings::Settings;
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
        let view = cx.new(|cx| {
            let mut panel = CodexPanel::new(window, cx);
            panel.root = Some(root.path().into());
            panel
        });
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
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
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |p, cx| p.opened(window, cx));
    })
    .unwrap();
    wait(cx, |p| p.client.is_some() && !p.busy());
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |p, cx| {
            p.prompt.update(cx, |input, cx| {
                input.set_value("Test questions", window, cx)
            });
            p.send(window, cx);
        });
    })
    .unwrap();
    wait(cx, |p| p.questions.len() == 2 && !p.working);
    for viewport in [size(px(400.), px(800.)), size(px(260.), px(400.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("codex-question").visible());
            assert_eq!(window.find("codex-answer").disabled(), Some(true));
            let panel_bounds = window.find("codex-panel").bounds();
            for id in ["codex-answer", "codex-stop", "codex-question-fields"] {
                let bounds = window.find(id).bounds();
                assert!(
                    bounds.top() >= panel_bounds.top() && bounds.bottom() <= panel_bounds.bottom(),
                    "{id}: {bounds:?} outside {panel_bounds:?}"
                );
                assert!(
                    bounds.left() >= panel_bounds.left() && bounds.right() <= panel_bounds.right()
                );
                assert!(bounds.size.height > px(0.));
            }
            window.click("codex-answer", cx);
            assert_eq!(panel.read(cx).questions.len(), 2);
        })
        .unwrap();
    }
    cx.simulate_window_resize(handle.into(), size(px(400.), px(800.)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        for option in 0..3 {
            window.click(
                gpui_kit::SharedString::from(format!("codex-question-0-option-{option}")),
                cx,
            );
            assert_eq!(panel.read(cx).questions[0].fields[0].selected, Some(option));
            window.render_frame(cx);
        }
        window.click("codex-question-0-option-0", cx);
        window.render_frame(cx);
        assert_ne!(window.find("codex-answer").disabled(), Some(true));
        window.click("codex-answer", cx);
    })
    .unwrap();
    wait(cx, |p| p.questions.len() == 1);
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |p, cx| {
            let request = &p.questions[0];
            assert_eq!(request.id, "question-2");
            assert!(request.fields[1].input.read(cx).presentation().is_masked());
        });
        window.render_frame(cx);
        for (index, answer) in ["Keep Unicode 🦀", "private"].into_iter().enumerate() {
            window.click(("codex-question-input", index), cx);
            window.input(answer, cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("codex-answer").disabled(), Some(true));
        window.click("codex-answer", cx);
    })
    .unwrap();
    wait(cx, |p| !p.busy());
    cx.update(|cx| {
        assert!(panel.read(cx).questions.is_empty());
        assert!(
            panel
                .read(cx)
                .conversation
                .rows
                .iter()
                .any(|r| r.text == "Answers received.")
        );
        panel.update(cx, |p, cx| p.disconnect(cx));
    });
}

#[gpui_kit::test]
fn question_edits_and_lifecycle_preserve_only_active_requests(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut panel = None;
    let handle = cx.open_window(size(px(400.), px(800.)), |window, cx| {
        let view = cx.new(|cx| CodexPanel::new(window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
    let request = json!({"id":"question", "method":"item/tool/requestUserInput", "params": {
        "threadId":"thread", "turnId":"turn", "questions":[{"id":"pick", "question":"Choose?", "isOther":true, "options":[{"label":"A"},{"label":"B"}]}]
    }});
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |p, cx| {
            p.conversation.thread = Some("thread".into());
            p.conversation.turn = Some("turn".into());
            p.conversation.running = true;
            let mut stale = request.clone();
            stale["params"]["turnId"] = "old".into();
            p.receive(stale, window, cx);
            assert!(p.questions.is_empty());
            p.receive(request.clone(), window, cx);
        });
        window.render_frame(cx);
        window.click("codex-question-0-option-0", cx);
        panel.update(cx, |p, cx| {
            p.receive(request.clone(), window, cx);
            assert_eq!(p.questions.len(), 1);
            assert_eq!(p.questions[0].fields[0].selected, Some(0));
        });
        window.render_frame(cx);
        window.click(("codex-question-input", 0usize), cx);
        window.input("Custom answer", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |p, cx| {
            assert_eq!(p.questions[0].fields[0].selected, None);
            assert_eq!(p.questions[0].response(cx).unwrap(), json!({"answers":{"pick":{"answers":["Custom answer"]}}}));
            p.receive(json!({"method":"serverRequest/resolved", "params":{"threadId":"other", "requestId":"question"}}), window, cx);
            assert_eq!(p.questions.len(), 1);
            p.receive(json!({"method":"serverRequest/resolved", "params":{"threadId":"thread", "requestId":"question"}}), window, cx);
            assert!(p.questions.is_empty());
            p.receive(request.clone(), window, cx);
            p.receive(json!({"method":"turn/completed", "params":{"threadId":"thread", "turn":{"id":"turn", "status":"interrupted"}}}), window, cx);
            assert!(p.questions.is_empty());
            p.receive(request.clone(), window, cx);
            p.disconnect(cx);
            assert!(p.questions.is_empty());
        });
    }).unwrap();
}
