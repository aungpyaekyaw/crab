use super::{Session, TerminalDock};
use gpui_kit::{
    AppContext, Entity, Focusable, TestAppContext, VisualTestContext,
    base::Root,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};

fn text(session: &Entity<Session>, cx: &mut VisualTestContext) -> String {
    session.read_with(cx, |session, cx| {
        session
            .view
            .as_ref()
            .unwrap()
            .read(cx)
            .terminal()
            .with_grid(|grid| grid.row_text(0))
    })
}

#[gpui_kit::test]
fn header_tabs_fit_between_the_label_and_add_button_with_full_width_content(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let mut dock = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| TerminalDock::new());
        view.update(cx, |dock, cx| {
            dock.set_directory(std::env::temp_dir(), window, cx)
        });
        dock = Some(view.clone());
        Root::new(view, window, cx)
    });
    let dock = dock.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            for _ in 0..5 {
                dock.add(true, window, cx);
            }
        });
    })
    .unwrap();
    cx.run_until_parked();
    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            dock.update(cx, |dock, cx| dock.select(5, window, cx));
            window.render_frame(cx);
            let header = window.find("terminal-header").bounds();
            let heading = window.find("terminal-heading").bounds();
            let tabs = dock.read(cx).tab_scroll.bounds();
            let add = window.find("new-terminal").bounds();
            assert!(heading.right() <= tabs.left());
            assert!(tabs.right() <= add.left());
            assert!(add.right() <= header.right());
            let tab = window.find_by_label("Terminal 6").bounds();
            let close = window.find(("close-terminal", 6usize)).bounds();
            assert!(tab.left() >= tabs.left());
            assert!(tab.right() <= tabs.right());
            assert!(add.left() >= tab.right());
            assert!(
                add.left() - tab.right() <= px(16.),
                "add button must follow the last tab"
            );
            assert!(close.left() >= tab.left() && close.right() <= tab.right());
            for bounds in [heading, tab, close, add] {
                assert!(bounds.top() >= header.top());
                assert!(bounds.bottom() <= header.bottom());
            }
            let screen = window.find("terminal-screen").bounds();
            assert_eq!(screen.size.width, viewport.width);
            assert!(screen.top() >= header.bottom());
            assert!(window.try_find("terminal-list").is_none());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn terminals_keep_independent_output_and_focus_and_can_be_closed(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut dock = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|_| TerminalDock::new());
        view.update(cx, |dock, cx| {
            dock.set_directory(std::env::temp_dir(), window, cx)
        });
        dock = Some(view.clone());
        Root::new(view, window, cx)
    });
    let dock = dock.unwrap();
    cx.run_until_parked();
    let first = dock.read_with(cx, |dock, _| {
        assert_eq!(dock.sessions.len(), 1);
        assert_eq!(dock.active, Some(0));
        dock.sessions[0].session.clone()
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.within("terminal-tabs").click(0usize, cx);
        window.press("a", cx);
        window.click("new-terminal", cx);
    });
    cx.run_until_parked();
    let second = dock.read_with(cx, |dock, _| {
        assert_eq!(dock.sessions.len(), 2);
        assert_eq!(dock.active, Some(1));
        assert_eq!(dock.sessions[0].session, first);
        dock.sessions[1].session.clone()
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Terminal 1").visible());
        assert!(window.find_by_label("Terminal 2").visible());
        assert!(second.focus_handle(cx).is_focused(window));
        window.press("b", cx);
        window.within("terminal-tabs").click(0usize, cx);
    });
    cx.run_until_parked();
    assert_eq!(text(&first, cx).trim(), "a");
    assert_eq!(text(&second, cx).trim(), "b");
    cx.update(|window, cx| {
        assert_eq!(dock.read(cx).active, Some(0));
        assert!(first.focus_handle(cx).is_focused(window));
        window.render_frame(cx);
        window.press("c", cx);
        window.click(("close-terminal", 2usize), cx);
    });
    cx.run_until_parked();
    assert_eq!(text(&first, cx).trim(), "ac");
    second.read_with(cx, |session, cx| {
        assert!(
            session
                .view
                .as_ref()
                .unwrap()
                .read(cx)
                .terminal()
                .exit_report()
                .is_some()
        );
    });
    dock.read_with(cx, |dock, _| {
        assert_eq!(dock.sessions.len(), 1);
        assert_eq!(dock.active, Some(0));
        assert_eq!(dock.sessions[0].session, first);
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("close-terminal", 1usize), cx);
    });
    cx.run_until_parked();
    assert_eq!(dock.read_with(cx, |dock, _| dock.active), None);
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("new-terminal", cx);
    });
    cx.run_until_parked();
    dock.read_with(cx, |dock, cx| {
        assert_eq!(dock.sessions.len(), 1);
        assert_eq!(dock.sessions[0].session.read(cx).number, 3);
    });
}

#[gpui_kit::test]
fn terminal_waits_for_a_project_and_keeps_existing_sessions(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let directory = crate::test_support::TestDirectory::new();
    let mut dock = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|_| TerminalDock::new());
        dock = Some(view.clone());
        Root::new(view, window, cx)
    });
    let dock = dock.unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("new-terminal").disabled(), Some(true));
        dock.update(cx, |dock, cx| {
            dock.add(true, window, cx);
            assert!(dock.sessions.is_empty());
            assert!(dock.directory.is_none());
            dock.set_directory(directory.0.clone(), window, cx);
            assert_eq!(dock.sessions.len(), 1);
            assert_eq!(dock.directory.as_ref(), Some(&directory.0));
            let first = dock.sessions[0].session.clone();
            dock.set_directory(std::env::temp_dir(), window, cx);
            assert_eq!(dock.sessions.len(), 1);
            assert_eq!(dock.sessions[0].session, first);
        });
        window.render_frame(cx);
        assert_ne!(window.find("new-terminal").disabled(), Some(true));
    })
    .unwrap();
}
