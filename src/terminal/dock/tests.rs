use super::{Session, TerminalDock};
use gpui_kit::{
    AppContext, Entity, Focusable, TestAppContext, VisualTestContext,
    base::Root,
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
fn terminals_keep_independent_output_and_focus_and_can_be_closed(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut dock = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| TerminalDock::new(window, cx));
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
        window.click(("select-terminal", 1usize), cx);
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
        window.click(("select-terminal", 1usize), cx);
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
