use std::path::PathBuf;

#[cfg(test)]
use super::test_support::ShellTransport;
use gpui_kit::{
    component::{ActiveTheme, label::Label, v_flex},
    prelude::FluentBuilder,
    *,
};
#[cfg(not(test))]
use gpui_terminal::PtyTransport as ShellTransport;
use gpui_terminal::{
    PtyCommand, Terminal, TerminalBuilder, TerminalEvent, TerminalPalette, TerminalStyle,
    TerminalView,
};

pub(super) struct Session {
    pub(super) number: usize,
    pub(super) status: Option<String>,
    pub(super) view: Option<Entity<TerminalView<ShellTransport>>>,
    error: Option<String>,
    focus_handle: FocusHandle,
    _starting: Task<()>,
    _events: Option<Subscription>,
    _quit: Subscription,
}

impl Session {
    pub(super) fn new(
        number: usize,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut command = shell_command()
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("TERM_PROGRAM", "tiny-editor");
        if let Some(directory) = directory {
            command = command.cwd(directory);
        }
        let opening = cx.background_executor().spawn(async move {
            TerminalBuilder::new().connect(|sink| ShellTransport::spawn(&command, sink))
        });
        Self::start(number, opening, window, cx)
    }

    fn start(
        number: usize,
        opening: Task<gpui_terminal::Result<Terminal<ShellTransport>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let starting = cx.spawn_in(window, async move |this, cx| {
            let result = opening.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(terminal) => {
                        let palette = TerminalPalette {
                            foreground: TerminalPalette::rgb(cx.theme().foreground),
                            background: TerminalPalette::rgb(cx.theme().background),
                            ..Default::default()
                        };
                        let style =
                            TerminalStyle::new(cx.theme().mono_font_family.clone(), px(13.))
                                .palette(palette);
                        let view = cx.new(|cx| TerminalView::new(terminal, style, cx));
                        this._events = Some(cx.subscribe(&view, |this, _, event, cx| {
                            match event {
                                TerminalEvent::Exited(report) => {
                                    this.status = Some(match report.code {
                                        Some(code) => format!("Exited ({code})"),
                                        None => "Exited".into(),
                                    });
                                }
                                TerminalEvent::TransportFailed(error) => {
                                    this.error = Some(format!("Terminal I/O failed: {error}"));
                                }
                                _ => return,
                            }
                            cx.notify();
                        }));
                        // Only transfer focus if the user is still waiting in this session.
                        if this.focus_handle.is_focused(window) {
                            view.focus_handle(cx).focus(window, cx);
                        }
                        this.view = Some(view);
                        this.status = None;
                    }
                    Err(error) => {
                        this.status = Some("Failed".into());
                        this.error = Some(format!(
                            "Could not start shell: {error}. Use + to try again."
                        ));
                    }
                }
                cx.notify();
            });
        });
        let quit = cx.on_app_quit(|this, cx| {
            this.stop(cx);
            async {}
        });
        Self {
            number,
            status: Some("Starting…".into()),
            view: None,
            error: None,
            focus_handle: cx.focus_handle(),
            _starting: starting,
            _events: None,
            _quit: quit,
        }
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(view) = &self.view
            && let Err(error) = view.read(cx).terminal().terminate()
        {
            self.error = Some(format!("Could not stop shell: {error}"));
            cx.notify();
            return false;
        }
        self._starting = Task::ready(());
        true
    }
}

impl Focusable for Session {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.view {
            Some(view) => view.focus_handle(cx),
            None => self.focus_handle.clone(),
        }
    }
}

fn shell_command() -> PtyCommand {
    if cfg!(windows) {
        PtyCommand::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()))
    } else {
        PtyCommand::user_shell().arg("-li")
    }
}

impl Render for Session {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id(("terminal-session", self.number))
            .test_support()
            .track_focus(&self.focus_handle)
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .when_some(self.error.as_ref(), |panel, error| {
                panel.child(
                    Label::new(error.clone())
                        .id("terminal-error")
                        .text_color(cx.theme().danger)
                        .p_2(),
                )
            })
            .when_some(self.status.as_ref(), |panel, status| {
                panel.child(
                    Label::new(status.clone())
                        .id("terminal-status")
                        .text_color(cx.theme().muted_foreground)
                        .px_2(),
                )
            })
            .when_some(self.view.as_ref(), |panel, view| {
                panel.child(
                    div()
                        .id("terminal-screen")
                        .test_support()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .p_2()
                        .child(view.clone()),
                )
            })
    }
}

#[cfg(test)]
mod tests;
