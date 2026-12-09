use super::Session;
use crate::test_support::TestDirectory;
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Task, TestAppContext};
use gpui_terminal::{PtyCommand, PtyTransport, TerminalBuilder};
use std::time::{Duration, Instant};

#[gpui_kit::test]
fn a_failed_shell_is_reported_without_panicking(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (root, cx) = cx.add_window_view(|window, cx| {
        let session = cx.new(|cx| {
            Session::start(
                1,
                Task::ready(Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "shell not found",
                )
                .into())),
                window,
                cx,
            )
        });
        Root::new(session, window, cx)
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find("terminal-error").visible());
        assert!(window.find("terminal-status").visible());
    });
    drop(root);
}

#[cfg(unix)]
#[test]
fn real_shell_supports_cwd_ansi_resize_and_exit() {
    let directory = TestDirectory::new();
    let command = PtyCommand::new("/bin/sh")
        .cwd(&directory.0)
        .env("TERM", "xterm-256color");
    let terminal = TerminalBuilder::new()
        .connect(|sink| PtyTransport::spawn(&command, sink))
        .unwrap();
    terminal
        .resize(gpui_terminal::GridSize {
            columns: 120,
            rows: 24,
        })
        .unwrap();
    terminal
        .write(b"stty -echo; printf '\\033[32mCOLOR_OK\\033[0m\\n'; pwd; stty size; exit 7\n")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while terminal.exit_report().is_none() {
        assert!(Instant::now() < deadline, "shell did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(terminal.exit_report().unwrap().code, Some(7));
    assert!(terminal.process_id().is_none());
    let text = terminal.with_grid(|grid| {
        (0..grid.size().rows)
            .map(|row| grid.row_text(row))
            .collect::<Vec<_>>()
            .join("\n")
    });
    assert!(text.contains("COLOR_OK"), "{text}");
    assert!(
        text.contains(&directory.0.canonicalize().unwrap().display().to_string()),
        "{text}"
    );
    assert!(text.contains("24 120"), "{text}");
    assert!(!text.contains('\u{1b}'), "ANSI escapes must be parsed");
}
