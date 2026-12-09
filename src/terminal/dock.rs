use std::path::PathBuf;

use gpui_kit::{
    component::{
        ActiveTheme, IconName, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::session::Session;

struct DockSession {
    session: Entity<Session>,
    _subscription: Subscription,
}

pub(crate) struct TerminalDock {
    sessions: Vec<DockSession>,
    active: Option<usize>,
    next_number: usize,
    directory: Option<PathBuf>,
}

impl TerminalDock {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut dock = Self {
            sessions: Vec::new(),
            active: None,
            next_number: 1,
            directory: std::env::current_dir().ok(),
        };
        dock.add(false, window, cx);
        dock
    }

    pub(crate) fn set_directory(&mut self, directory: PathBuf) {
        self.directory = Some(directory);
    }

    fn add(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session =
            cx.new(|cx| Session::new(self.next_number, self.directory.clone(), window, cx));
        let subscription = cx.observe(&session, |_, _, cx| cx.notify());
        self.next_number += 1;
        self.active = Some(self.sessions.len());
        if focus {
            session.focus_handle(cx).focus(window, cx);
        }
        self.sessions.push(DockSession {
            session,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = Some(index);
        self.sessions[index]
            .session
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sessions[index]
            .session
            .update(cx, |session, cx| session.stop(cx))
        {
            self.select(index, window, cx);
            return;
        }
        self.sessions.remove(index);
        self.active = self.active.and_then(|active| {
            if self.sessions.is_empty() {
                None
            } else if active > index {
                Some(active - 1)
            } else {
                Some(active.min(self.sessions.len() - 1))
            }
        });
        if let Some(active) = self.active {
            self.select(active, window, cx);
        }
        cx.notify();
    }
}

impl Render for TerminalDock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("terminal-dock")
            .test_support()
            .size_full()
            .min_h_0()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .h_8()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(Label::new("Terminal").text_sm())
                    .child(
                        Button::new("new-terminal")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Plus)
                            .accessibility_label("New terminal")
                            .tooltip("New terminal")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add(true, window, cx)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .id("terminal-list")
                            .test_support()
                            .w(px(180.))
                            .flex_shrink_0()
                            .overflow_y_scroll()
                            .border_r_1()
                            .border_color(cx.theme().border)
                            .p_1()
                            .children(self.sessions.iter().enumerate().map(|(index, entry)| {
                                let session = entry.session.read(cx);
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("select-terminal", session.number))
                                            .ghost()
                                            .small()
                                            .flex_1()
                                            .min_w_0()
                                            .label(format!("Terminal {}", session.number))
                                            .selected(self.active == Some(index))
                                            .tooltip(
                                                session
                                                    .status
                                                    .clone()
                                                    .unwrap_or_else(|| "Running".into()),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.select(index, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new(("close-terminal", session.number))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Close)
                                            .accessibility_label(format!(
                                                "Close Terminal {}",
                                                session.number
                                            ))
                                            .tooltip(format!(
                                                "Close Terminal {} and stop its shell",
                                                session.number
                                            ))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.close(index, window, cx)
                                            })),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when_some(self.active, |panel, index| {
                                panel.child(self.sessions[index].session.clone())
                            })
                            .when(self.active.is_none(), |panel| {
                                panel.child(Label::new("Use + to open a terminal.").p_2())
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
