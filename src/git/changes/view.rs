use super::{DiffRequested, Group, data};
use gpui_kit::component::Disableable;
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Sizable,
        button::{Button, ButtonVariants},
        diff::{Diff, DiffFile, DiffMode, DiffState},
        h_flex,
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

pub(crate) struct CloseDiff;
pub(crate) struct ChangeView {
    request: Option<DiffRequested>,
    title: Option<String>,
    state: Entity<DiffState>,
    error: Option<String>,
    loading: bool,
    _load: Option<Task<()>>,
}
impl EventEmitter<CloseDiff> for ChangeView {}
impl ChangeView {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            request: None,
            title: None,
            state: cx.new(|cx| DiffState::new([], cx).with_mode(DiffMode::Split)),
            error: None,
            loading: false,
            _load: None,
        }
    }
    pub(crate) fn matches(&self, request: &DiffRequested) -> bool {
        self.request.as_ref().is_some_and(|open| {
            open.root == request.root
                && open.change.path == request.change.path
                && open.change.group == request.change.group
        })
    }
    pub(crate) fn is_patch(&self, title: &str) -> bool {
        self.title.as_deref() == Some(title)
    }
    pub(crate) fn path(&self) -> Option<std::path::PathBuf> {
        self.request
            .as_ref()
            .map(|request| request.root.join(&request.change.path))
    }
    pub(crate) fn title(&self) -> String {
        self.title.clone().unwrap_or_else(|| {
            self.request.as_ref().map_or_else(String::new, |request| {
                format!("{} · {}", request.change.path, request.change.group.name())
            })
        })
    }
    pub(crate) fn tab_title(&self) -> String {
        self.request.as_ref().map_or_else(
            || self.title(),
            |request| {
                let name = std::path::Path::new(&request.change.path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                format!("{name} · {} diff", request.change.group.name())
            },
        )
    }
    pub(crate) fn open(&mut self, request: DiffRequested, cx: &mut Context<Self>) {
        self.title = None;
        self.request = Some(request);
        self.refresh(cx);
    }
    pub(crate) fn open_patch(&mut self, title: &str, patch: &str, cx: &mut Context<Self>) {
        self._load = None;
        self.loading = false;
        self.request = None;
        self.title = Some(title.into());
        self.error = None;
        match DiffFile::parse(patch) {
            Ok(files) => self
                .state
                .update(cx, |state, cx| state.set_files(files, cx)),
            Err(error) => {
                self.state.update(cx, |state, cx| state.set_files([], cx));
                self.error = Some(format!("Could not display Codex diff: {error}"));
            }
        }
        cx.notify();
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.request.clone() else {
            return;
        };
        self.error = None;
        self.loading = true;
        self.state.update(cx, |state, cx| state.set_files([], cx));
        self._load = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let patch = data::read_diff(&request)?;
                    DiffFile::parse(&patch)
                        .map_err(|error| format!("Could not display diff: {error}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(files) => this
                        .state
                        .update(cx, |state, cx| state.set_files(files, cx)),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
impl Render for ChangeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.title();
        let conflicted = self
            .request
            .as_ref()
            .is_some_and(|request| request.change.conflict);
        let staged = self
            .request
            .as_ref()
            .is_some_and(|request| request.change.group == Group::Staged);
        v_flex()
            .id("change-view")
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .p_2()
                    .gap_2()
                    .child(
                        Label::new(title)
                            .id("diff-title")
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        Button::new("refresh-diff")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .accessibility_label("Refresh")
                            .tooltip("Refresh")
                            .disabled(self.request.is_none())
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    )
                    .child(
                        Button::new("close-diff")
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .accessibility_label("Close")
                            .tooltip("Close")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseDiff))),
                    ),
            )
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .text_sm()
                    .child(
                        Label::new(if self.title.is_some() {
                            "Before · − deletions"
                        } else if staged {
                            "HEAD · − deletions"
                        } else if conflicted {
                            "Current (merge) · − deletions"
                        } else {
                            "Index · − deletions"
                        })
                        .flex_1()
                        .text_color(rgb(0xef7d95)),
                    )
                    .child(
                        Label::new(if self.title.is_some() {
                            "After · + additions"
                        } else if staged {
                            "Index · + additions"
                        } else {
                            "Working tree · + additions"
                        })
                        .flex_1()
                        .text_color(rgb(0x5ec9a5)),
                    ),
            )
            .when(self.loading, |view| {
                view.child(Label::new("Loading diff…").p_3())
            })
            .when_some(self.error.as_ref(), |view, error| {
                view.child(Label::new(error.clone()).id("diff-error").p_3().text_sm())
            })
            .when(
                !self.loading && self.error.is_none() && self.state.read(cx).files().is_empty(),
                |view| {
                    view.child(
                        Label::new("No text changes. File metadata may have changed.")
                            .id("diff-empty")
                            .p_3()
                            .text_sm(),
                    )
                },
            )
            .child(
                Diff::new(&self.state)
                    .header_visible(false)
                    .change_background(true)
                    .flex_1()
                    .min_h_0(),
            )
    }
}
