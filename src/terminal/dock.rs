use std::path::PathBuf;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        tab::{Tab, TabBar},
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
    tab_scroll: ScrollHandle,
}

impl TerminalDock {
    pub(crate) fn new() -> Self {
        Self {
            sessions: Vec::new(),
            active: None,
            next_number: 1,
            directory: None,
            tab_scroll: ScrollHandle::new(),
        }
    }

    pub(crate) fn set_directory(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.directory = Some(directory);
        if self.sessions.is_empty() {
            self.add(false, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.active {
            self.select(active, window, cx);
        }
    }

    fn add(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.directory.is_none() {
            return;
        }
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
        self.tab_scroll.scroll_to_item(self.sessions.len() - 1);
        cx.notify();
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = Some(index);
        self.tab_scroll.scroll_to_item(index);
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
                    .id("terminal-header")
                    .test_support()
                    .min_w_0()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new("Terminal")
                            .id("terminal-heading")
                            .text_sm()
                            .flex_shrink_0(),
                    )
                    .child(
                        div().min_w_0().child(
                            TabBar::new("terminal-tabs")
                                .small()
                                .selected_index(self.active.unwrap_or(0))
                                .track_scroll(&self.tab_scroll)
                                .last_empty_space(div())
                                .children(self.sessions.iter().enumerate().map(|(index, entry)| {
                                    let session = entry.session.read(cx);
                                    Tab::new()
                                        .label(format!("Terminal {}", session.number))
                                        .suffix(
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
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.close(index, window, cx);
                                                    },
                                                )),
                                        )
                                }))
                                .on_click(cx.listener(|this, index, window, cx| {
                                    this.select(*index, window, cx)
                                })),
                        ),
                    )
                    .child(
                        Button::new("new-terminal")
                            .ghost()
                            .xsmall()
                            .flex_shrink_0()
                            .icon(IconName::Plus)
                            .accessibility_label("New terminal")
                            .tooltip("New terminal")
                            .disabled(self.directory.is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add(true, window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when_some(self.active, |panel, index| {
                        panel.child(self.sessions[index].session.clone())
                    })
                    .when(self.active.is_none(), |panel| {
                        panel.child(
                            Label::new(if self.directory.is_some() {
                                "Use + to open a terminal."
                            } else {
                                "Open a project directory to start a terminal."
                            })
                            .p_2(),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
