use std::{collections::VecDeque, path::PathBuf};

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        scroll::ScrollableElement,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub source: &'static str,
    pub path: PathBuf,
    pub message: String,
}

#[derive(Default)]
pub(crate) struct EditorLog {
    pub entries: VecDeque<Entry>,
}
impl Global for EditorLog {}

pub(crate) fn record(entry: Entry, cx: &mut App) {
    if cx
        .try_global::<EditorLog>()
        .is_some_and(|log| log.entries.back() == Some(&entry))
    {
        return;
    }
    let log = cx.default_global::<EditorLog>();
    // Keep session history bounded even if a service keeps producing new failures.
    if log.entries.len() == 500 {
        log.entries.pop_front();
    }
    log.entries.push_back(entry);
}

pub(crate) struct LogPanel {
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl LogPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.default_global::<EditorLog>();
        Self {
            scroll: ScrollHandle::new(),
            _subscription: cx.observe_global::<EditorLog>(|_, cx| cx.notify()),
        }
    }
}

impl Render for LogPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = cx.global::<EditorLog>();
        v_flex()
            .id("editor-log")
            .test_support()
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .justify_between()
                    .flex_shrink_0()
                    .p_2()
                    .child(format!("Editor Log · {} errors", log.entries.len()))
                    .child(
                        Button::new("clear-editor-log")
                            .small()
                            .ghost()
                            .label("Clear")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.global_mut::<EditorLog>().entries.clear();
                                this.scroll.set_offset(point(px(0.), px(0.)));
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("editor-log-entries")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p_2()
                    .gap_2()
                    .when(log.entries.is_empty(), |view| {
                        view.child(
                            Label::new("No editor errors.").text_color(cx.theme().muted_foreground),
                        )
                    })
                    .children(log.entries.iter().rev().enumerate().map(|(index, entry)| {
                        v_flex()
                            .flex_shrink_0()
                            .gap_1()
                            .child(
                                Label::new(format!("{} · {}", entry.source, entry.path.display()))
                                    .id(("editor-log-source", index))
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                Label::new(entry.message.clone())
                                    .id(("editor-log-message", index))
                                    .text_sm()
                                    .text_color(cx.theme().danger),
                            )
                    }))
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
