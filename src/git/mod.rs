use std::path::PathBuf;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        menu::{ContextMenuExt, DropdownMenu, PopupMenuItem},
        resizable::{ResizableState, h_resizable, resizable_panel},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

pub(crate) mod branch;
pub(crate) mod changes;
mod cherry_pick;
mod graph;
mod history;
mod merge;
mod repositories;
pub(crate) use merge::{CherryPickRequest, GitAction};
use merge::{MergeRequest, Operation};
pub(crate) struct RepositoryChanged(pub PathBuf);
impl EventEmitter<GitAction> for GitLog {}
impl EventEmitter<RepositoryChanged> for GitLog {}

use history::{ChangedFile, Commit, History};

const ROW_HEIGHT: f32 = 28.;
const LANE_WIDTH: f32 = 16.;
const COLORS: [u32; 6] = [0x6ea8fe, 0xc28aef, 0x5ec9a5, 0xf0b56b, 0xef7d95, 0x64c9df];

pub(crate) struct GitLog {
    directory: Option<PathBuf>,
    repositories: Option<Vec<PathBuf>>,
    history: Option<History>,
    rows: Vec<graph::Row>,
    lanes: usize,
    selected: Option<usize>,
    files: Vec<ChangedFile>,
    error: Option<String>,
    files_error: Option<String>,
    loading: bool,
    files_loading: bool,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    panes: Entity<ResizableState>,
    _load_task: Option<Task<()>>,
    _files_task: Option<Task<()>>,
    merge_dialog: Option<Entity<merge::dialog::MergeDialog>>,
    _merge_subscription: Option<Subscription>,
    merge_error: Option<String>,
}

impl GitLog {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            directory: std::env::current_dir().ok(),
            repositories: None,
            history: None,
            rows: Vec::new(),
            lanes: 1,
            selected: None,
            files: Vec::new(),
            error: None,
            files_error: None,
            loading: false,
            files_loading: false,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            panes: cx.new(|_| ResizableState::default()),
            _load_task: None,
            _files_task: None,
            merge_dialog: None,
            _merge_subscription: None,
            merge_error: None,
        }
    }

    pub(crate) fn set_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.directory = Some(directory);
        self.repositories = None;
        self.merge_error = None;
        self.history = None;
        self.refresh(cx);
    }

    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if self.history.is_none() && !self.loading {
            self.refresh(cx);
        }
    }

    pub(crate) fn merge_busy(&self, cx: &App) -> bool {
        self.merge_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.read(cx).busy())
    }

    pub(crate) fn merge_error(&mut self, message: &str, cx: &mut Context<Self>) {
        self.merge_error = Some(message.into());
        cx.notify();
    }

    pub(crate) fn begin_operation(
        &mut self,
        request: GitAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.merge_busy(cx) {
            return;
        }
        let Some(directory) = self.directory.clone() else {
            return;
        };
        let requested_directory = match &request {
            GitAction::Merge(request) => Some(&request.directory),
            GitAction::CherryPick(request) => Some(&request.directory),
            GitAction::Resume => None,
        };
        if requested_directory.is_some_and(|requested| requested != &directory) {
            self.merge_error(
                "The project changed. Reopen the commit menu and try again.",
                cx,
            );
            return;
        }
        let (operation, label) = match &request {
            GitAction::Merge(request) => (Operation::Merge, request.branch.clone()),
            GitAction::CherryPick(request) => (
                Operation::CherryPick,
                request.commit.chars().take(8).collect(),
            ),
            GitAction::Resume => (
                self.history
                    .as_ref()
                    .and_then(|history| history.pending)
                    .unwrap_or(Operation::Merge),
                "pending operation".into(),
            ),
        };
        let dialog = cx.new(|_| merge::dialog::MergeDialog::new(directory, label, operation));
        self._merge_subscription = Some(cx.subscribe(
            &dialog,
            |this, _, event: &RepositoryChanged, cx| {
                this.refresh(cx);
                cx.emit(RepositoryChanged(event.0.clone()));
            },
        ));
        self.merge_error = None;
        self.merge_dialog = Some(dialog.clone());
        merge::dialog::MergeDialog::open(&dialog, request, window, cx);
    }

    fn select_repository(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if self.merge_busy(cx)
            || self.directory.as_ref() == Some(&directory)
            || !self
                .repositories
                .as_ref()
                .is_some_and(|roots| roots.contains(&directory))
        {
            return;
        }
        self.directory = Some(directory);
        self.history = None;
        self.merge_error = None;
        self.refresh(cx);
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self._load_task = None;
        self._files_task = None;
        self.files_loading = false;
        self.error = None;
        let Some(directory) = self.directory.clone() else {
            self.error = Some("Open a project directory to view its Git history.".into());
            cx.notify();
            return;
        };
        let selected_id = self
            .selected
            .and_then(|index| self.history.as_ref()?.commits.get(index))
            .map(|commit| commit.id.clone());
        self.history = None;
        self.selected = None;
        self.files.clear();
        self.files_error = None;
        self.rows.clear();
        self.loading = true;
        let discover = self.repositories.is_none();
        cx.notify();
        self._load_task = Some(cx.spawn(async move |this, cx| {
            let (roots, directory, result) = cx
                .background_executor()
                .spawn(async move {
                    let roots = discover.then(|| repositories::discover(&directory));
                    let directory = roots
                        .as_ref()
                        .and_then(|roots| roots.first())
                        .cloned()
                        .unwrap_or(directory);
                    let result = history::read_history(&directory);
                    (roots, directory, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(roots) = roots {
                    this.repositories = Some(roots);
                }
                this.directory = Some(directory);
                this.loading = false;
                match result {
                    Ok(history) => {
                        (this.rows, this.lanes) = graph::layout(&history.commits);
                        let selected = history
                            .commits
                            .iter()
                            .position(|commit| Some(&commit.id) == selected_id.as_ref())
                            .unwrap_or(0);
                        let empty = history.commits.is_empty();
                        this.history = Some(history);
                        if !empty {
                            this.select(selected, cx);
                        }
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(commit) = self
            .history
            .as_ref()
            .and_then(|history| history.commits.get(index))
            .cloned()
        else {
            return;
        };
        let Some(directory) = self.directory.clone() else {
            return;
        };
        self.selected = Some(index);
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        self.files.clear();
        self.files_error = None;
        self.files_loading = true;
        self._files_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { history::read_files(&directory, &commit) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.files_loading = false;
                match result {
                    Ok(files) => this.files = files,
                    Err(error) => this.files_error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let current = self.selected.unwrap_or(0);
        let next = match event.keystroke.key.as_str() {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(count - 1),
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        self.select(next, cx);
        cx.stop_propagation();
    }

    fn commit_row(&self, index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let commit = &self.history.as_ref().unwrap().commits[index];
        let selected = self.selected == Some(index);
        let history = self.history.as_ref().unwrap();
        let requests: Vec<_> = history
            .current_branch
            .as_ref()
            .into_iter()
            .flat_map(|current| {
                history
                    .branches
                    .iter()
                    .filter(move |branch| {
                        branch.tip == commit.id
                            && branch.reference != format!("refs/heads/{current}")
                    })
                    .map(move |branch| MergeRequest {
                        directory: self.directory.clone().unwrap(),
                        current: current.clone(),
                        head: history.head.clone(),
                        branch: branch.name.clone(),
                        reference: branch.reference.clone(),
                        tip: branch.tip.clone(),
                    })
            })
            .collect();
        let log = cx.entity().downgrade();
        let row = h_flex()
            .id(("commit", index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(format!(
                "{} · {} · {}",
                commit.subject(),
                commit.author,
                &commit.id[..8]
            ))
            .aria_selected(selected)
            .h(px(ROW_HEIGHT))
            .w_full()
            .gap_2()
            .pr_2()
            .text_sm()
            .cursor_pointer()
            .when(selected, |row| row.bg(cx.theme().list_active))
            .hover(|row| row.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus.focus(window, cx);
                this.select(index, cx);
            }))
            .child(paint_graph(self.rows[index].clone(), self.lanes))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .when(!commit.refs.is_empty(), |row| {
                        row.child(
                            Label::new(commit.refs.clone())
                                .text_xs()
                                .px_1()
                                .rounded_sm()
                                .max_w(px(180.))
                                .truncate()
                                .bg(rgb(0x263b51))
                                .text_color(rgb(0x8ebcff)),
                        )
                    })
                    .child(Label::new(commit.subject().to_owned()).truncate()),
            )
            .child(
                Label::new(
                    commit
                        .author
                        .split(" <")
                        .next()
                        .unwrap_or(&commit.author)
                        .to_owned(),
                )
                .w(px(110.))
                .flex_shrink_0()
                .truncate()
                .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(commit.date.get(..10).unwrap_or(&commit.date).to_owned())
                    .w(px(82.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(commit.id[..8].to_owned())
                    .w(px(68.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        let pick = CherryPickRequest {
            directory: self.directory.clone().unwrap(),
            current: history.current_branch.clone(),
            head: history.head.clone(),
            commit: commit.id.clone(),
            mainline: None,
        };
        let parents = commit.parents.clone();
        let disabled = history.pending.is_some() || self.merge_busy(cx);
        row.context_menu(move |mut menu, window, cx| {
            for request in &requests {
                let request = request.clone();
                let log = log.clone();
                menu = menu.submenu(
                    format!("Branch '{}'", request.branch),
                    window,
                    cx,
                    move |menu, _, _| {
                        let request = request.clone();
                        let log = log.clone();
                        menu.item(
                            PopupMenuItem::new(format!(
                                "Merge '{}' into {}",
                                request.branch, request.current
                            ))
                            .on_click(move |_, _, cx| {
                                let _ = log
                                    .update(cx, |_, cx| cx.emit(GitAction::Merge(request.clone())));
                            }),
                        )
                    },
                );
            }
            if parents.len() > 1 {
                let parents = parents.clone();
                let pick = pick.clone();
                let log = log.clone();
                menu.submenu("Cherry-pick", window, cx, move |mut menu, _, _| {
                    for (index, parent) in parents.iter().enumerate() {
                        let mut pick = pick.clone();
                        pick.mainline = Some(index + 1);
                        let log = log.clone();
                        menu = menu.item(
                            PopupMenuItem::new(format!(
                                "Relative to parent {} ({})",
                                index + 1,
                                &parent[..8]
                            ))
                            .disabled(disabled)
                            .on_click(move |_, _, cx| {
                                let _ = log.update(cx, |_, cx| {
                                    cx.emit(GitAction::CherryPick(pick.clone()))
                                });
                            }),
                        );
                    }
                    menu
                })
            } else {
                let pick = pick.clone();
                let log = log.clone();
                menu.item(
                    PopupMenuItem::new("Cherry-pick")
                        .disabled(disabled)
                        .on_click(move |_, _, cx| {
                            let _ = log
                                .update(cx, |_, cx| cx.emit(GitAction::CherryPick(pick.clone())));
                        }),
                )
            }
        })
        .into_any_element()
    }

    fn details(&self, commit: &Commit, cx: &Context<Self>) -> impl IntoElement {
        let id = commit.id.clone();
        v_flex()
            .id("commit-details")
            .test_support()
            .size_full()
            .min_w_0()
            .p_3()
            .gap_2()
            .overflow_y_scroll()
            .child(
                Label::new(commit.message.clone())
                    .id("commit-message")
                    .text_sm(),
            )
            .child(
                Label::new(commit.author.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(commit.date.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Button::new("copy-commit-hash")
                    .ghost()
                    .xsmall()
                    .label(format!("{} · Copy hash", &id[..8]))
                    .accessibility_label("Copy commit hash")
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))
                    }),
            )
            .child(
                Label::new(if commit.parents.len() > 1 {
                    "Changed files · vs first parent"
                } else {
                    "Changed files"
                })
                .text_xs(),
            )
            .when(self.files_loading, |panel| {
                panel.child(Label::new("Loading changed files…").text_xs())
            })
            .when_some(self.files_error.as_ref(), |panel, error| {
                panel.child(
                    Label::new(error.clone())
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when(
                !self.files_loading && self.files_error.is_none() && self.files.is_empty(),
                |panel| panel.child(Label::new("No file changes.").text_xs()),
            )
            .children(self.files.iter().enumerate().map(|(index, file)| {
                h_flex()
                    .id(("changed-file-row", index))
                    .gap_2()
                    .child(
                        Label::new(file.status.clone())
                            .w(px(16.))
                            .text_xs()
                            .text_color(rgb(match file.status.as_str() {
                                "A" => 0x5ec9a5,
                                "D" => 0xef7d95,
                                _ => 0x6ea8fe,
                            })),
                    )
                    .child(
                        Label::new(file.path.clone())
                            .id(("changed-file", index))
                            .text_xs(),
                    )
            }))
    }
}

impl Render for GitLog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self
            .history
            .as_ref()
            .map_or(0, |history| history.commits.len());
        let status = if self.loading {
            "Loading history…".to_owned()
        } else if self
            .history
            .as_ref()
            .is_some_and(|history| history.truncated)
        {
            format!("Latest {count} commits")
        } else {
            format!("{count} commits")
        };
        v_flex()
            .id("git-log")
            .test_support()
            .size_full()
            .min_h_0()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .h(px(32.))
                    .flex_shrink_0()
                    .px_2()
                    .gap_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(Label::new("All branches").text_sm().flex_shrink_0())
                    .when(
                        self.repositories
                            .as_ref()
                            .is_some_and(|roots| roots.len() > 1),
                        |header| {
                            let roots = self.repositories.clone().unwrap();
                            let selected = self.directory.clone();
                            let log = cx.entity().downgrade();
                            header.child(
                                Button::new("git-log-repository")
                                    .small()
                                    .label(
                                        selected
                                            .as_deref()
                                            .map(repositories::folder_name)
                                            .unwrap_or_default(),
                                    )
                                    .icon(IconName::ChevronDown)
                                    .accessibility_label("Git Log repository")
                                    .tooltip(
                                        selected
                                            .as_ref()
                                            .map(|path| path.display().to_string())
                                            .unwrap_or_default(),
                                    )
                                    .max_w(px(180.))
                                    .overflow_hidden()
                                    .disabled(self.merge_busy(cx))
                                    .dropdown_menu(move |mut menu, _, _| {
                                        for root in &roots {
                                            let log = log.clone();
                                            let root = root.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(repositories::folder_name(
                                                    &root,
                                                ))
                                                .checked(selected.as_ref() == Some(&root))
                                                .on_click(move |_, _, cx| {
                                                    let _ = log.update(cx, |log, cx| {
                                                        log.select_repository(root.clone(), cx)
                                                    });
                                                }),
                                            );
                                        }
                                        menu
                                    }),
                            )
                        },
                    )
                    .child(
                        Label::new(self.directory.as_ref().map_or_else(
                            || "No project".into(),
                            |path| path.display().to_string(),
                        ))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        Label::new(status)
                            .text_xs()
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        Button::new("refresh-git-log")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .accessibility_label("Refresh")
                            .tooltip("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .when_some(self.merge_error.as_ref(), |panel, error| {
                panel.child(
                    Label::new(error.clone())
                        .id("merge-action-error")
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when_some(
                self.history.as_ref().and_then(|h| h.pending),
                |panel, operation| {
                    panel.child(
                        Button::new("resume-merge")
                            .small()
                            .label(format!("Resolve {}…", operation.name()))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(GitAction::Resume))),
                    )
                },
            )
            .when_some(self.error.as_ref(), |panel, error| {
                panel.child(
                    Label::new(error.clone())
                        .id("git-error")
                        .p_3()
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when(self.history.is_some() && count == 0, |panel| {
                panel.child(
                    Label::new("No commits yet.")
                        .id("git-empty")
                        .p_3()
                        .text_sm(),
                )
            })
            .when(count > 0, |panel| {
                let history = v_flex()
                    .flex_1()
                    .min_w(px(520. + self.lanes as f32 * LANE_WIDTH))
                    .h_full()
                    .child(
                        h_flex()
                            .h(px(26.))
                            .flex_shrink_0()
                            .gap_2()
                            .pr_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                Label::new("Graph")
                                    .w(px(graph_width(self.lanes)))
                                    .flex_shrink_0(),
                            )
                            .child(Label::new("Commit").flex_1())
                            .child(Label::new("Author").w(px(110.)))
                            .child(Label::new("Date").w(px(82.)))
                            .child(Label::new("Hash").w(px(68.))),
                    )
                    .child(
                        div()
                            .id("commit-history")
                            .role(Role::ListBox)
                            .aria_label("Commit history")
                            .track_focus(&self.focus)
                            .on_key_down(cx.listener(Self::key_down))
                            .flex_1()
                            .min_h_0()
                            .child(
                                uniform_list(
                                    "commit-list",
                                    count,
                                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                        range
                                            .map(|index| this.commit_row(index, cx))
                                            .collect::<Vec<_>>()
                                    }),
                                )
                                .track_scroll(&self.scroll)
                                .h_full(),
                            ),
                    );
                panel.child(
                    h_resizable("git-content")
                        .with_state(&self.panes)
                        .child(
                            resizable_panel().size_range(px(160.)..Pixels::MAX).child(
                                h_flex()
                                    .id("git-history-pane")
                                    .test_support()
                                    .size_full()
                                    .min_w_0()
                                    .overflow_x_scroll()
                                    .child(history),
                            ),
                        )
                        .when_some(self.selected, |panel, index| {
                            panel.child(
                                resizable_panel()
                                    .size(px(280.))
                                    .flex_none()
                                    .size_range(px(180.)..Pixels::MAX)
                                    .child(self.details(
                                        &self.history.as_ref().unwrap().commits[index],
                                        cx,
                                    )),
                            )
                        }),
                )
            })
    }
}

fn graph_width(lanes: usize) -> f32 {
    (lanes.max(3) as f32 + 1.) * LANE_WIDTH
}

fn paint_graph(row: graph::Row, lanes: usize) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let position = |lane, y| {
                point(
                    bounds.left() + px((lane as f32 + 1.) * LANE_WIDTH),
                    bounds.top() + px(y * ROW_HEIGHT),
                )
            };
            for edge in &row.edges {
                let mut line = PathBuilder::stroke(px(1.5));
                line.move_to(position(edge.from.0, edge.from.1));
                line.line_to(position(edge.to.0, edge.to.1));
                if let Ok(path) = line.build() {
                    window.paint_path(path, rgb(COLORS[edge.color % COLORS.len()]));
                }
            }
            let center = position(row.lane, 0.5);
            window.paint_quad(quad(
                Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))),
                px(4.),
                rgb(COLORS[row.color % COLORS.len()]),
                px(0.),
                transparent_black(),
                Default::default(),
            ));
        },
    )
    .w(px(graph_width(lanes)))
    .h(px(ROW_HEIGHT))
    .flex_shrink_0()
}

#[cfg(test)]
mod tests;
