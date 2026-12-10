mod data;
#[cfg(test)]
mod tests;

pub(crate) use data::DoubleShift;
use data::Entry;
use gpui_kit::{
    component::{
        ActiveTheme, Icon, IconName, WindowExt,
        dialog::DialogEntrance,
        h_flex,
        input::{Input, InputEvent, InputState},
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

pub(crate) struct OpenResult {
    pub root: PathBuf,
    pub path: PathBuf,
    pub line: Option<u32>,
}

pub(crate) struct ProjectSearch {
    root: PathBuf,
    query: Entity<InputState>,
    entries: Arc<Vec<Entry>>,
    results: Vec<data::Match>,
    selected: usize,
    loading: bool,
    indexing: bool,
    unreadable: usize,
    error: Option<String>,
    scroll: UniformListScrollHandle,
    _input: Subscription,
    _index: Option<Task<()>>,
    _filter: Option<Task<()>>,
}

impl EventEmitter<OpenResult> for ProjectSearch {}

impl ProjectSearch {
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search names, paths, file contents, or path:line")
        });
        let input = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter(cx);
            }
        });
        let directory = root.clone();
        let index = cx.spawn(async move |this, cx| {
            let (entries, unreadable) = cx
                .background_executor()
                .spawn(async move { data::index(&directory).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.entries = Arc::new(entries);
                this.unreadable = unreadable;
                this.indexing = false;
                this.filter(cx);
            });
        });
        Self {
            root,
            query,
            entries: Arc::new(vec![]),
            results: vec![],
            selected: 0,
            loading: true,
            indexing: true,
            unreadable: 0,
            error: None,
            scroll: UniformListScrollHandle::new(),
            _input: input,
            _index: Some(index),
            _filter: None,
        }
    }

    pub fn open(view: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let view = view.clone();
        let input = view.read(cx).query.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let submit = view.clone();
            dialog
                .title("Search Everywhere")
                .centered()
                .width(px(640.))
                .entrance(DialogEntrance::None)
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |search, cx| {
                        search.activate(search.selected, window, cx)
                    });
                    false
                })
                .child(view.clone())
        });
        window.defer(cx, move |window, cx| {
            input.focus_handle(cx).focus(window, cx)
        });
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        if self.indexing {
            return;
        }
        let query = self.query.read(cx).value().to_string();
        let entries = self.entries.clone();
        let root = self.root.clone();
        self.loading = true;
        self.results.clear();
        self.selected = 0;
        self.error = None;
        self._filter = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let results = cx
                .background_executor()
                .spawn(async move { data::matches(&root, &entries, &query).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.results = results;
                this.loading = false;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(result) = self.results.get(index) else {
            return;
        };
        let entry = &self.entries[result.entry];
        if entry.folder {
            let value = format!("{}/", entry.path.display());
            self.query.update(cx, |input, cx| {
                input.set_value(value, window, cx);
                input.focus(window, cx);
            });
            self.filter(cx);
            return;
        }
        let path = self.root.join(&entry.path);
        match path.canonicalize() {
            Ok(path) if path.starts_with(&self.root) && path.is_file() => {
                cx.emit(OpenResult {
                    root: self.root.clone(),
                    path,
                    line: result.line,
                });
            }
            _ => {
                self.error = Some("This file is unavailable or outside the project.".into());
                cx.notify();
            }
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                window.close_dialog(cx);
            }
            "up" | "down" if !self.results.is_empty() => {
                self.selected = if event.keystroke.key == "up" {
                    self.selected.saturating_sub(1)
                } else {
                    (self.selected + 1).min(self.results.len() - 1)
                };
                self.scroll
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for ProjectSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = px(48. * self.results.len().min(8) as f32)
            .min((window.viewport_size().height - px(180.)).max(px(48.)));
        v_flex()
            .id("project-search")
            .test_support()
            .w_full()
            .min_w_0()
            .gap_2()
            .capture_key_down(cx.listener(Self::key_down))
            .child(Input::new(&self.query).aria_label("Search project"))
            .when_some(self.error.as_ref(), |view, error| {
                view.child(Label::new(error.clone()).text_color(cx.theme().danger))
            })
            .child(
                Label::new(if self.loading {
                    "Searching…".into()
                } else if self.results.is_empty() {
                    "No matches".into()
                } else {
                    format!(
                        "{} results · ↑↓ to select · Enter to open · Esc to close",
                        self.results.len()
                    )
                })
                .id("project-search-status")
                .text_xs()
                .text_color(cx.theme().muted_foreground),
            )
            .when(self.unreadable > 0, |view| {
                view.child(
                    Label::new(format!("{} unreadable entries skipped", self.unreadable)).text_xs(),
                )
            })
            .when(!self.results.is_empty(), |view| {
                view.child(
                    div()
                        .id("project-search-list")
                        .test_support()
                        .h(height)
                        .role(Role::ListBox)
                        .aria_label("Project search results")
                        .child(
                            uniform_list(
                                "project-search-results",
                                self.results.len(),
                                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                    range
                                        .map(|index| {
                                            let result = &this.results[index];
                                            let entry = &this.entries[result.entry];
                                            let detail = match (&result.preview, result.line) {
                                                (Some(preview), Some(line)) => format!(
                                                    "{}:{line} · {preview}",
                                                    entry.path.display()
                                                ),
                                                _ => entry.path.display().to_string(),
                                            };
                                            h_flex()
                                                .id(("project-search-result", index))
                                                .test_support()
                                                .role(Role::ListBoxOption)
                                                .aria_label(detail.clone())
                                                .aria_selected(index == this.selected)
                                                .h(px(48.))
                                                .w_full()
                                                .px_2()
                                                .gap_2()
                                                .cursor_pointer()
                                                .when(index == this.selected, |row| {
                                                    row.bg(cx.theme().accent)
                                                })
                                                .child(
                                                    Icon::new(if entry.folder {
                                                        IconName::Folder
                                                    } else {
                                                        IconName::File
                                                    })
                                                    .size_4(),
                                                )
                                                .child(
                                                    v_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(
                                                            Label::new(
                                                                entry
                                                                    .path
                                                                    .file_name()
                                                                    .unwrap_or_default()
                                                                    .to_string_lossy()
                                                                    .into_owned(),
                                                            )
                                                            .text_sm()
                                                            .truncate(),
                                                        )
                                                        .child(
                                                            Label::new(detail)
                                                                .text_xs()
                                                                .text_color(
                                                                    cx.theme().muted_foreground,
                                                                )
                                                                .truncate(),
                                                        ),
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.activate(index, window, cx)
                                                    },
                                                ))
                                        })
                                        .collect::<Vec<_>>()
                                }),
                            )
                            .h_full()
                            .track_scroll(&self.scroll),
                        ),
                )
            })
    }
}
