use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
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
use merge::{DeleteBranchRequest, MergeRequest, Operation};
pub(crate) struct RepositoryChanged(pub PathBuf);
pub(crate) struct CommitPatchRequested {
    pub title: String,
    pub patch: String,
}
impl EventEmitter<GitAction> for GitLog {}
impl EventEmitter<RepositoryChanged> for GitLog {}
impl EventEmitter<changes::EditFileRequested> for GitLog {}
impl EventEmitter<CommitPatchRequested> for GitLog {}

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
    containing_branches: Result<Vec<String>, String>,
    long_edges: bool,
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
    _ff_task: Option<Task<()>>,
    _patch_task: Option<Task<()>>,
    _fetch_task: Option<Task<()>>,
    fetching: bool,
    branch_filter: Option<String>,
    author_filter: Option<String>,
    search_query: String,
    search_input: Entity<InputState>,
    _search_subscription: Subscription,
    filtered_rows: Vec<usize>,
}

impl GitLog {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search commits…")
        });
        let search_subscription = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input.read(cx).value().to_string();
                this.apply_filters();
                this.selected = this.filtered_rows.first().copied();
                cx.notify();
            }
        });
        Self {
            directory: std::env::current_dir().ok(),
            repositories: None,
            history: None,
            rows: Vec::new(),
            lanes: 1,
            selected: None,
            files: Vec::new(),
            containing_branches: Ok(Vec::new()),
            long_edges: false,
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
            _ff_task: None,
            _patch_task: None,
            _fetch_task: None,
            fetching: false,
            branch_filter: None,
            author_filter: None,
            search_query: String::new(),
            search_input,
            _search_subscription: search_subscription,
            filtered_rows: Vec::new(),
        }
    }

    pub(crate) fn set_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.directory = Some(directory);
        self.repositories = None;
        self.merge_error = None;
        self.history = None;
        self.branch_filter = None;
        self.author_filter = None;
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
            GitAction::MergeFastForward(request) => Some(&request.directory),
            GitAction::CherryPick(request) => Some(&request.directory),
            GitAction::DeleteBranch(request) => Some(&request.directory),
            GitAction::Resume => None,
        };
        if requested_directory.is_some_and(|requested| requested != &directory) {
            self.merge_error(
                "The project changed. Reopen the commit menu and try again.",
                cx,
            );
            return;
        }
        if let GitAction::MergeFastForward(request) = request {
            self.merge_error = None;
            cx.notify();
            self._ff_task = Some(cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { merge::start_fast_forward(&request) })
                    .await;
                let _ = this.update(cx, |this, cx| match result {
                    Ok(root) => {
                        cx.emit(RepositoryChanged(root));
                        this.refresh(cx);
                    }
                    Err(error) => this.merge_error(&error, cx),
                });
            }));
            return;
        }
        if let GitAction::DeleteBranch(request) = request {
            self.merge_error = None;
            cx.notify();
            self._ff_task = Some(cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        history::git(&request.directory, &["branch", "-d", &request.branch])
                            .map(|_| request.directory.clone())
                    })
                    .await;
                let _ = this.update(cx, |this, cx| match result {
                    Ok(root) => {
                        cx.emit(RepositoryChanged(root));
                        this.refresh(cx);
                    }
                    Err(error) => this.merge_error(&error, cx),
                });
            }));
            return;
        }
        let (operation, label) = match &request {
            GitAction::Merge(request) => (Operation::Merge, request.branch.clone()),
            GitAction::MergeFastForward(_) | GitAction::DeleteBranch(_) => unreachable!(),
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
        self.branch_filter = None;
        self.author_filter = None;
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
        self.filtered_rows.clear();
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
                        let prev_selected = history
                            .commits
                            .iter()
                            .position(|commit| Some(&commit.id) == selected_id.as_ref())
                            .unwrap_or(0);
                        let empty = history.commits.is_empty();
                        this.history = Some(history);
                        this.apply_filters();
                        if !empty {
                            // Find the filtered row at or after the previously selected actual index
                            let actual = this
                                .filtered_rows
                                .iter()
                                .copied()
                                .find(|&i| i >= prev_selected)
                                .or_else(|| this.filtered_rows.first().copied())
                                .unwrap_or(prev_selected);
                            this.select(actual, cx);
                        }
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = self.directory.clone() else {
            return;
        };
        self.fetching = true;
        self.merge_error = None;
        cx.notify();
        self._fetch_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { history::git(&directory, &["fetch", "--all"]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.fetching = false;
                match result {
                    Ok(_) => this.refresh(cx),
                    Err(error) => {
                        this.merge_error = Some(error);
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn show_commit_patch(
        &mut self,
        path: String,
        commit_id: String,
        parent_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.directory.clone() else {
            return;
        };
        let title = format!("{path} · changes in commit");
        self._patch_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    history::commit_file_patch(&root, &path, &commit_id, parent_id.as_deref())
                })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(patch) => cx.emit(CommitPatchRequested { title, patch }),
                Err(error) => this.merge_error(&error, cx),
            });
        }));
    }

    fn show_local_diff_patch(&mut self, path: String, commit_id: String, cx: &mut Context<Self>) {
        let Some(root) = self.directory.clone() else {
            return;
        };
        let title = format!("{path} · diff with local");
        self._patch_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { history::local_diff_patch(&root, &path, &commit_id) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(patch) => cx.emit(CommitPatchRequested { title, patch }),
                Err(error) => this.merge_error(&error, cx),
            });
        }));
    }

    fn apply_filters(&mut self) {
        let Some(history) = self.history.as_ref() else {
            self.filtered_rows = Vec::new();
            return;
        };
        if self.branch_filter.as_ref().is_some_and(|reference| {
            !history
                .branches
                .iter()
                .any(|branch| &branch.reference == reference)
        }) {
            self.branch_filter = None;
        }
        let commits = &history.commits;
        let branch_set: Option<HashSet<usize>> =
            self.branch_filter.as_ref().and_then(|branch_ref| {
                history
                    .branches
                    .iter()
                    .find(|b| &b.reference == branch_ref)
                    .map(|branch| ancestor_indices(commits, &branch.tip))
            });
        let search = self.search_query.to_lowercase();
        self.filtered_rows = (0..commits.len())
            .filter(|&i| {
                if let Some(ref set) = branch_set
                    && !set.contains(&i)
                {
                    return false;
                }
                if let Some(ref author) = self.author_filter {
                    let commit_author = commits[i]
                        .author
                        .split(" <")
                        .next()
                        .unwrap_or(&commits[i].author);
                    if commit_author != author {
                        return false;
                    }
                }
                if !search.is_empty() {
                    let commit = &commits[i];
                    let matches = commit.message.to_lowercase().contains(&search)
                        || commit.author.to_lowercase().contains(&search)
                        || commit.id.starts_with(&search);
                    if !matches {
                        return false;
                    }
                }
                true
            })
            .collect();
        let visible: Vec<_> = self
            .filtered_rows
            .iter()
            .map(|&index| commits[index].clone())
            .collect();
        (self.rows, self.lanes) = graph::layout(&visible);
        if !self.long_edges {
            self.lanes = graph::cut_long_edges(&mut self.rows);
        }
    }

    fn set_branch_filter(&mut self, branch_ref: Option<String>, cx: &mut Context<Self>) {
        self.branch_filter = branch_ref;
        self.apply_filters();
        if let Some(selected) = self.selected
            && !self.filtered_rows.contains(&selected)
        {
            self.selected = self.filtered_rows.first().copied();
        }
        cx.notify();
    }

    fn set_author_filter(&mut self, author: Option<String>, cx: &mut Context<Self>) {
        self.author_filter = author;
        self.apply_filters();
        if let Some(selected) = self.selected
            && !self.filtered_rows.contains(&selected)
        {
            self.selected = self.filtered_rows.first().copied();
        }
        cx.notify();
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
        if let Some(filtered_pos) = self.filtered_rows.iter().position(|&i| i == index) {
            self.scroll
                .scroll_to_item(filtered_pos, ScrollStrategy::Nearest);
        }
        self.files.clear();
        self.files_error = None;
        self.files_loading = true;
        self.containing_branches = Ok(Vec::new());
        self._files_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    (
                        history::read_files(&directory, &commit),
                        history::containing_branches(&directory, &commit.id),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.files_loading = false;
                this.containing_branches = result.1;
                match result.0 {
                    Ok(files) => this.files = files,
                    Err(error) => this.files_error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.filtered_rows.len();
        if count == 0 {
            return;
        }
        let current = self
            .selected
            .and_then(|sel| self.filtered_rows.iter().position(|&i| i == sel))
            .unwrap_or(0);
        let next = match event.keystroke.key.as_str() {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(count - 1),
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        self.select(self.filtered_rows[next], cx);
        cx.stop_propagation();
    }

    fn commit_row(&self, filtered_index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let index = self.filtered_rows[filtered_index];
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
            .id(("commit", filtered_index))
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
            .child(paint_graph(self.rows[filtered_index].clone(), self.lanes))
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
                        let ff_request = request.clone();
                        let ff_log = log.clone();
                        let is_local = request.reference.starts_with("refs/heads/");
                        let delete_branch = request.branch.clone();
                        let delete_directory = request.directory.clone();
                        let delete_log = log.clone();
                        let menu = menu.item(
                            PopupMenuItem::new(format!(
                                "Merge '{}' into {}",
                                request.branch, request.current
                            ))
                            .on_click(move |_, _, cx| {
                                let _ = log
                                    .update(cx, |_, cx| cx.emit(GitAction::Merge(request.clone())));
                            }),
                        )
                        .item(
                            PopupMenuItem::new(format!(
                                "Merge (fast-forward only) '{}' into {}",
                                ff_request.branch, ff_request.current
                            ))
                            .on_click(move |_, _, cx| {
                                let _ = ff_log.update(cx, |_, cx| {
                                    cx.emit(GitAction::MergeFastForward(ff_request.clone()))
                                });
                            }),
                        );
                        if is_local {
                            let delete_request = DeleteBranchRequest {
                                directory: delete_directory,
                                branch: delete_branch.clone(),
                            };
                            menu.item(
                                PopupMenuItem::new(format!("Delete '{delete_branch}'"))
                                    .on_click(move |_, _, cx| {
                                        let _ = delete_log.update(cx, |_, cx| {
                                            cx.emit(GitAction::DeleteBranch(
                                                delete_request.clone(),
                                            ))
                                        });
                                    }),
                            )
                        } else {
                            menu
                        }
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
        let log = cx.entity().downgrade();
        let commit_id = commit.id.clone();
        let parent_id = commit.parents.first().cloned();
        let directory = self.directory.clone();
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
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Label::new(id[..8].to_owned())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        Button::new("copy-commit-hash")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Copy)
                            .accessibility_label("Copy commit hash")
                            .tooltip("Copy hash")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))
                            }),
                    ),
            )
            .when(!self.files_loading, |panel| {
                panel.child(
                    Label::new(match &self.containing_branches {
                        Ok(branches) => format!(
                            "In {} {}: {}",
                            branches.len(),
                            if branches.len() == 1 {
                                "branch"
                            } else {
                                "branches"
                            },
                            if branches.is_empty() {
                                "none".into()
                            } else {
                                branches.join(", ")
                            }
                        ),
                        Err(error) => format!("Could not load branches: {error}"),
                    })
                    .id("commit-branches")
                    .text_xs(),
                )
            })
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
                let log = log.clone();
                let commit_id = commit_id.clone();
                let parent_id = parent_id.clone();
                let path = file.path.clone();
                let edit_path = directory.as_ref().map(|d| d.join(&file.path));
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
                    .context_menu(move |menu, _, _| {
                        let edit_log = log.clone();
                        let edit = edit_path.clone();

                        let changes_log = log.clone();
                        let changes_path = path.clone();
                        let changes_id = commit_id.clone();
                        let changes_parent = parent_id.clone();

                        let local_log = log.clone();
                        let local_path = path.clone();
                        let local_id = commit_id.clone();

                        menu.item(
                            PopupMenuItem::new("Edit")
                                .disabled(!edit_path.as_ref().is_some_and(|p| p.is_file()))
                                .on_click(move |_, _, cx| {
                                    if let Some(path) = edit.clone() {
                                        let _ = edit_log.update(cx, |_, cx| {
                                            cx.emit(changes::EditFileRequested(path))
                                        });
                                    }
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Show changes").on_click(move |_, _, cx| {
                                let _ = changes_log.update(cx, |log, cx| {
                                    log.show_commit_patch(
                                        changes_path.clone(),
                                        changes_id.clone(),
                                        changes_parent.clone(),
                                        cx,
                                    )
                                });
                            }),
                        )
                        .item(
                            PopupMenuItem::new("Show diff with local").on_click(move |_, _, cx| {
                                let _ = local_log.update(cx, |log, cx| {
                                    log.show_local_diff_patch(
                                        local_path.clone(),
                                        local_id.clone(),
                                        cx,
                                    )
                                });
                            }),
                        )
                    })
            }))
    }
}

impl Render for GitLog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.filtered_rows.len();
        let total_count = self
            .history
            .as_ref()
            .map_or(0, |history| history.commits.len());
        let filtered = count < total_count;
        let status = if self.loading {
            "Loading history…".to_owned()
        } else if self
            .history
            .as_ref()
            .is_some_and(|history| history.truncated)
        {
            if filtered {
                format!("{count} of {total_count}+ commits")
            } else {
                format!("Last {total_count} commits")
            }
        } else if filtered {
            format!("{count} of {total_count} commits")
        } else {
            format!("{total_count} commits")
        };
        let branches: Vec<(String, String)> = self.history.as_ref().map_or_else(Vec::new, |h| {
            h.branches
                .iter()
                .map(|b| (b.name.clone(), b.reference.clone()))
                .collect()
        });
        let authors: Vec<String> = self.history.as_ref().map_or_else(Vec::new, |h| {
            let mut seen = HashSet::new();
            h.commits
                .iter()
                .filter_map(|c| {
                    let name = c.author.split(" <").next().unwrap_or(&c.author).to_owned();
                    seen.insert(name.clone()).then_some(name)
                })
                .collect()
        });
        let branch_label = self
            .branch_filter
            .as_ref()
            .and_then(|branch_ref| {
                self.history
                    .as_ref()?
                    .branches
                    .iter()
                    .find(|b| &b.reference == branch_ref)
                    .map(|b| b.name.clone())
            })
            .unwrap_or_else(|| "All branches".to_owned());
        let author_label = self
            .author_filter
            .clone()
            .unwrap_or_else(|| "All authors".to_owned());
        let current_branch_filter = self.branch_filter.clone();
        let current_author_filter = self.author_filter.clone();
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
                    .px_1()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child({
                        let log = cx.entity().downgrade();
                        let branch_filter_ref = current_branch_filter.clone();
                        Button::new("git-log-branch-filter")
                            .small()
                            .label(branch_label)
                            .icon(IconName::ChevronDown)
                            .accessibility_label("Branch filter")
                            .min_w_0()
                            .flex_shrink_1()
                            .max_w(px(180.))
                            .overflow_hidden()
                            .dropdown_menu(move |mut menu, _, _| {
                                let log = log.clone();
                                let filter = branch_filter_ref.clone();
                                menu = menu.item(
                                    PopupMenuItem::new("All branches")
                                        .checked(filter.is_none())
                                        .on_click({
                                            let log = log.clone();
                                            move |_, _, cx| {
                                                let _ = log.update(cx, |log, cx| {
                                                    log.set_branch_filter(None, cx)
                                                });
                                            }
                                        }),
                                );
                                for (name, reference) in &branches {
                                    let log = log.clone();
                                    let reference = reference.clone();
                                    let name = name.clone();
                                    let checked = filter.as_deref() == Some(reference.as_str());
                                    menu = menu.item(
                                        PopupMenuItem::new(name).checked(checked).on_click(
                                            move |_, _, cx| {
                                                let _ = log.update(cx, |log, cx| {
                                                    log.set_branch_filter(
                                                        Some(reference.clone()),
                                                        cx,
                                                    )
                                                });
                                            },
                                        ),
                                    );
                                }
                                menu.scrollable(true).max_h(px(300.))
                            })
                    })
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
                                    .min_w_0()
                                    .flex_shrink_1()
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
                    .child({
                        let log = cx.entity().downgrade();
                        let author_filter_val = current_author_filter.clone();
                        Button::new("git-log-author-filter")
                            .small()
                            .label(author_label)
                            .icon(IconName::ChevronDown)
                            .accessibility_label("Author filter")
                            .min_w_0()
                            .flex_shrink_1()
                            .max_w(px(160.))
                            .overflow_hidden()
                            .dropdown_menu(move |mut menu, _, _| {
                                let log = log.clone();
                                let filter = author_filter_val.clone();
                                menu = menu.item(
                                    PopupMenuItem::new("All authors")
                                        .checked(filter.is_none())
                                        .on_click({
                                            let log = log.clone();
                                            move |_, _, cx| {
                                                let _ = log.update(cx, |log, cx| {
                                                    log.set_author_filter(None, cx)
                                                });
                                            }
                                        }),
                                );
                                for author in &authors {
                                    let log = log.clone();
                                    let author = author.clone();
                                    let checked = filter.as_deref() == Some(author.as_str());
                                    menu = menu.item(
                                        PopupMenuItem::new(author.clone())
                                            .checked(checked)
                                            .on_click(move |_, _, cx| {
                                                let _ = log.update(cx, |log, cx| {
                                                    log.set_author_filter(Some(author.clone()), cx)
                                                });
                                            }),
                                    );
                                }
                                menu.scrollable(true).max_h(px(300.))
                            })
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(80.))
                            .max_w(px(220.))
                            .child(Input::new(&self.search_input).aria_label("Search commits")),
                    )
                    .child(div().flex_1())
                    .child({
                        let log = cx.entity().downgrade();
                        let long_edges = self.long_edges;
                        Button::new("git-log-settings")
                            .ghost()
                            .xsmall()
                            .label(status)
                            .icon(IconName::ChevronDown)
                            .accessibility_label("Git Log settings")
                            .min_w_0()
                            .flex_shrink_1()
                            .overflow_hidden()
                            .dropdown_menu(move |menu, _, _| {
                                let log = log.clone();
                                menu.item(
                                    PopupMenuItem::new("Long Edges")
                                        .checked(long_edges)
                                        .on_click(move |_, _, cx| {
                                            let _ = log.update(cx, |log, cx| {
                                                log.long_edges = !log.long_edges;
                                                log.apply_filters();
                                                cx.notify();
                                            });
                                        }),
                                )
                            })
                    })
                    .child(
                        Button::new("fetch-git-log")
                            .ghost()
                            .xsmall()
                            .icon(IconName::ArrowDown)
                            .accessibility_label("Fetch")
                            .tooltip("Fetch all remotes")
                            .disabled(self.fetching || self.merge_busy(cx))
                            .on_click(cx.listener(|this, _, _, cx| this.fetch(cx))),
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
            .when(self.history.is_some() && total_count == 0, |panel| {
                panel.child(
                    Label::new("No commits yet.")
                        .id("git-empty")
                        .p_3()
                        .text_sm(),
                )
            })
            .when(
                self.history.is_some() && total_count > 0 && count == 0,
                |panel| {
                    panel.child(
                        Label::new("No commits match the filter.")
                            .id("git-filtered-empty")
                            .p_3()
                            .text_sm(),
                    )
                },
            )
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

fn ancestor_indices(commits: &[history::Commit], tip_id: &str) -> HashSet<usize> {
    let id_to_index: HashMap<&str, usize> = commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.as_str(), i))
        .collect();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();
    if let Some(&start) = id_to_index.get(tip_id) {
        stack.push(start);
    }
    while let Some(idx) = stack.pop() {
        if !visited.insert(idx) {
            continue;
        }
        for parent_id in &commits[idx].parents {
            if let Some(&pi) = id_to_index.get(parent_id.as_str()) {
                stack.push(pi);
            }
        }
    }
    visited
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
                for endpoint in [edge.from, edge.to] {
                    if endpoint.1 == 0.35 || endpoint.1 == 0.65 {
                        let end = position(endpoint.0, endpoint.1);
                        line.move_to(end - point(px(3.), px(2.)));
                        line.line_to(end + point(px(3.), px(2.)));
                    }
                }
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
