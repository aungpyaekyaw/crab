use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use std::{path::PathBuf, time::Duration};
mod data;
mod view;
use data::{Change, Status};
pub(crate) use data::{DiffRequested, Group};
pub(crate) use view::{ChangeView, CloseDiff};

pub(crate) struct CommitPanel {
    directory: Option<PathBuf>,
    status: Option<Status>,
    loading: bool,
    error: Option<String>,
    selected: Option<Change>,
    _load: Option<Task<()>>,
    _poll: Option<Task<()>>,
}
impl EventEmitter<DiffRequested> for CommitPanel {}

impl CommitPanel {
    pub(crate) fn new() -> Self {
        Self {
            directory: std::env::current_dir().ok(),
            status: None,
            loading: false,
            error: None,
            selected: None,
            _load: None,
            _poll: None,
        }
    }
    pub(crate) fn set_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self._load = None;
        self.loading = false;
        self.directory = Some(directory);
        self.status = None;
        self.selected = None;
        self.refresh(cx);
    }
    pub(crate) fn show(&mut self, visible: bool, cx: &mut Context<Self>) {
        self._poll = None;
        if !visible {
            return;
        }
        self.refresh(cx);
        self._poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        }));
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let Some(directory) = self.directory.clone() else {
            return;
        };
        self.loading = true;
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { data::read_status(&directory) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(status) => {
                        this.status = Some(status);
                        this.error = None;
                    }
                    Err(error) => {
                        this.status = None;
                        this.error = Some(error);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn group(&self, group: Group, cx: &Context<Self>) -> impl IntoElement {
        let changes: Vec<_> = self
            .status
            .as_ref()
            .into_iter()
            .flat_map(|status| &status.changes)
            .filter(|change| change.group == group)
            .collect();
        v_flex()
            .id(group.name())
            .gap_1()
            .child(
                Label::new(format!("{} ({})", group.name(), changes.len()))
                    .text_sm()
                    .px_2()
                    .py_1(),
            )
            .when(changes.is_empty(), |view| {
                view.child(
                    Label::new("No files")
                        .px_2()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .children(changes.into_iter().enumerate().map(|(index, change)| {
                let request = DiffRequested {
                    root: self.status.as_ref().unwrap().root.clone(),
                    change: change.clone(),
                };
                let color = match group {
                    Group::Staged => rgb(0x6ea8fe),
                    Group::Unstaged => rgb(0xef7d95),
                };
                h_flex()
                    .id(("change-file", index))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("{}: {}", group.name(), change.path))
                    .tab_stop(true)
                    .min_h(px(28.))
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .when(self.selected.as_ref() == Some(change), |row| {
                        row.bg(cx.theme().list_active)
                    })
                    .hover(|row| row.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = Some(request.change.clone());
                        cx.emit(request.clone());
                        cx.notify();
                    }))
                    .child(
                        Label::new(change.status.to_string())
                            .text_xs()
                            .text_color(color)
                            .w(px(14.))
                            .flex_shrink_0(),
                    )
                    .child(
                        Label::new(change.path.clone())
                            .text_sm()
                            .text_color(color)
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                    )
            }))
    }
}
impl Render for CommitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("commit-panel")
            .test_support()
            .size_full()
            .min_h_0()
            .bg(cx.theme().tokens.sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(
                h_flex()
                    .p_2()
                    .justify_between()
                    .child(Label::new("Commit"))
                    .child(
                        Button::new("refresh-changes")
                            .ghost()
                            .xsmall()
                            .label("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .when_some(self.error.as_ref(), |view, error| {
                view.child(
                    Label::new(error.clone())
                        .id("changes-error")
                        .p_2()
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when(self.loading && self.status.is_none(), |view| {
                view.child(Label::new("Loading changes…").p_2().text_sm())
            })
            .child(
                v_flex()
                    .id("changed-files")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_3()
                    .child(self.group(Group::Staged, cx))
                    .child(self.group(Group::Unstaged, cx)),
            )
    }
}
#[cfg(test)]
mod tests;
