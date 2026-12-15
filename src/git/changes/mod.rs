use super::repositories;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        dialog::DialogButtonProps,
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        label::Label,
        menu::{ContextMenuExt, DropdownMenu, PopupMenuItem},
        scroll::{Scrollbar, ScrollbarMode},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Duration,
};
mod data;
mod operations;
mod view;
use data::Change;
pub(crate) use data::{DiffRequested, Group};
pub(crate) use data::{Status, read_head_text, read_tree_status};
pub(crate) use operations::{Operation, OperationFinished, OperationRequested};
pub(crate) use view::{ChangeView, CloseDiff};

pub(crate) struct EditFileRequested(pub PathBuf);

pub(crate) struct CommitPanel {
    directory: Option<PathBuf>,
    repositories: Option<Vec<PathBuf>>,
    drafts: HashMap<PathBuf, String>,
    checked: HashSet<(Group, String)>,
    message: Entity<TextareaState>,
    busy: bool,
    notice: Option<String>,
    _operation: Option<Task<()>>,
    _message_subscription: Subscription,
    status: Option<Status>,
    loading: bool,
    error: Option<String>,
    selected: Option<Change>,
    _load: Option<Task<()>>,
    _poll: Option<Task<()>>,
    scroll: ScrollHandle,
}
impl EventEmitter<DiffRequested> for CommitPanel {}
impl EventEmitter<EditFileRequested> for CommitPanel {}
impl EventEmitter<OperationRequested> for CommitPanel {}
impl EventEmitter<OperationFinished> for CommitPanel {}

impl CommitPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Commit message")
                .rows(3)
        });
        let subscription = cx.subscribe(&message, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            directory: None,
            repositories: None,
            drafts: HashMap::new(),
            checked: HashSet::new(),
            message,
            busy: false,
            notice: None,
            _operation: None,
            _message_subscription: subscription,
            status: None,
            loading: false,
            error: None,
            selected: None,
            _load: None,
            _poll: None,
            scroll: ScrollHandle::new(),
        }
    }
    pub(crate) fn set_directory(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories = None;
        self.drafts.clear();
        self.checked.clear();
        self.notice = None;
        self.error = None;
        self.message
            .update(cx, |input, cx| input.set_value("", window, cx));
        self._load = None;
        self.loading = false;
        self.directory = Some(directory);
        self.status = None;
        self.selected = None;
        self.refresh(cx);
    }
    fn select_repository(
        &mut self,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self.directory.as_ref() == Some(&directory)
            || !self
                .repositories
                .as_ref()
                .is_some_and(|roots| roots.contains(&directory))
        {
            return;
        }
        if let Some(previous) = &self.directory {
            self.drafts
                .insert(previous.clone(), self.message.read(cx).value().to_string());
        }
        let draft = self.drafts.get(&directory).cloned().unwrap_or_default();
        self.message
            .update(cx, |input, cx| input.set_value(draft, window, cx));
        self.directory = Some(directory);
        self.checked.clear();
        self.selected = None;
        self.status = None;
        self.notice = None;
        self.error = None;
        self._load = None;
        self.loading = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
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
        if self.loading || self.busy {
            return;
        }
        let Some(directory) = self.directory.clone() else {
            return;
        };
        self.loading = true;
        let discover = self.repositories.is_none();
        self._load = Some(cx.spawn(async move |this, cx| {
            let (roots, directory, result) = cx
                .background_executor()
                .spawn(async move {
                    let roots = discover.then(|| repositories::discover(&directory));
                    let directory = roots
                        .as_ref()
                        .and_then(|roots| roots.first())
                        .cloned()
                        .unwrap_or(directory);
                    let result = data::read_status(&directory);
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
                    Ok(status) => {
                        this.checked.retain(|(group, path)| {
                            status
                                .changes
                                .iter()
                                .any(|change| change.group == *group && change.path == *path)
                        });
                        this.status = Some(status);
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
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn fail(&mut self, message: &str, cx: &mut Context<Self>) {
        self.error = Some(message.into());
        cx.notify();
    }

    fn can_commit(&self, cx: &App) -> bool {
        !self.busy
            && !self.message.read(cx).value().trim().is_empty()
            && self.status.as_ref().is_some_and(|status| {
                status
                    .changes
                    .iter()
                    .any(|change| change.group == Group::Staged)
                    && !status.changes.iter().any(|change| change.conflict)
            })
    }

    fn request_commit(&mut self, push: bool, cx: &mut Context<Self>) {
        if self.can_commit(cx) {
            self.request(
                Operation::Commit {
                    message: self.message.read(cx).value().to_string(),
                    push,
                },
                cx,
            );
        }
    }

    fn request(&mut self, operation: Operation, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(status) = &self.status
        {
            cx.emit(OperationRequested {
                root: status.root.clone(),
                operation,
            });
        }
    }

    fn confirm_delete(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let panel = cx.entity().downgrade();
        let root = self.status.as_ref().map(|status| status.root.clone());
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let panel = panel.clone();
            let change = change.clone();
            let root = root.clone();
            dialog
                .title("Delete file?")
                .description(format!(
                    "Delete {} from disk? Uncommitted contents will be lost.",
                    change.path
                ))
                .confirm()
                .button_props(DialogButtonProps::default().ok_text("Delete"))
                .on_ok(move |_, _, cx| {
                    let _ = panel.update(cx, |this, cx| {
                        if this.status.as_ref().map(|status| &status.root) == root.as_ref() {
                            this.request(Operation::Delete(change.clone()), cx);
                        }
                    });
                    true
                })
        });
    }

    pub(crate) fn run(
        &mut self,
        request: OperationRequested,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self._load = None;
        self.loading = false;
        self.busy = true;
        self.error = None;
        self.notice = Some("Working…".into());
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let root = request.root.clone();
            let result = cx
                .background_executor()
                .spawn(async move { operations::run(&request.root, request.operation) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.notice = None;
                let mut deleted = None;
                match result {
                    Ok(outcome) => {
                        if outcome.committed {
                            this.message
                                .update(cx, |input, cx| input.set_value("", window, cx));
                        }
                        this.notice = Some(outcome.message);
                        this.error = outcome.push_error;
                        deleted = outcome.deleted;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.emit(OperationFinished { root, deleted });
                this.refresh(cx);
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
        let checked: Vec<_> = changes
            .iter()
            .filter(|change| self.checked.contains(&(group, change.path.clone())))
            .map(|change| (*change).clone())
            .collect();
        let all_checked = !changes.is_empty() && checked.len() == changes.len();
        let some_checked = !checked.is_empty();
        let group_changes: Vec<_> = changes.iter().map(|change| (*change).clone()).collect();
        let panel = cx.entity().downgrade();
        let busy = self.busy;
        v_flex()
            .id(group.name())
            .gap_1()
            .child(
                h_flex()
                    .id("change-group-header")
                    .test_support()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .child(
                        Checkbox::new("check-group")
                            .aria_label(format!("Select all {} files", group.name()))
                            .checked(all_checked)
                            .indeterminate(some_checked && !all_checked)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, checked, _, cx| {
                                for change in &group_changes {
                                    let key = (group, change.path.clone());
                                    if *checked {
                                        this.checked.insert(key);
                                    } else {
                                        this.checked.remove(&key);
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(Label::new(format!("{} ({})", group.name(), changes.len())).text_sm())
                    .context_menu(move |menu, _, _| {
                        let panel = panel.clone();
                        let checked = checked.clone();
                        menu.item(
                            PopupMenuItem::new(if group == Group::Unstaged {
                                "Add to stage"
                            } else {
                                "Unstage"
                            })
                            .disabled(busy || checked.is_empty())
                            .on_click(move |_, _, cx| {
                                let _ = panel.update(cx, |this, cx| {
                                    this.request(
                                        if group == Group::Unstaged {
                                            Operation::Stage(checked.clone())
                                        } else {
                                            Operation::Unstage(checked.clone())
                                        },
                                        cx,
                                    )
                                });
                            }),
                        )
                    }),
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
                let color = match change.status {
                    'A' | '?' => rgb(0x5ec9a5),
                    'D' => rgb(0x6b7280),
                    _ => rgb(0x6ea8fe),
                };
                let edit_path = request.root.join(&change.path);
                let check_path = change.path.clone();
                let menu_change = change.clone();
                let panel = cx.entity().downgrade();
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
                        Checkbox::new(("check-file", index))
                            .aria_label(format!("Select {}: {}", group.name(), change.path))
                            .checked(self.checked.contains(&(group, change.path.clone())))
                            .disabled(busy)
                            .on_click(cx.listener(move |this, checked, _, cx| {
                                cx.stop_propagation();
                                let key = (group, check_path.clone());
                                if *checked {
                                    this.checked.insert(key);
                                } else {
                                    this.checked.remove(&key);
                                }
                                cx.notify();
                            })),
                    )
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
                            .whitespace_nowrap(),
                    )
                    .context_menu(move |menu, _, _| {
                        let stage_panel = panel.clone();
                        let change = menu_change.clone();
                        let menu = menu.item(
                            PopupMenuItem::new(if group == Group::Unstaged {
                                "Add to stage"
                            } else {
                                "Unstage"
                            })
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let _ = stage_panel.update(cx, |this, cx| {
                                    this.request(
                                        if group == Group::Unstaged {
                                            Operation::Stage(vec![change.clone()])
                                        } else {
                                            Operation::Unstage(vec![change.clone()])
                                        },
                                        cx,
                                    )
                                });
                            }),
                        );
                        let edit_panel = panel.clone();
                        let edit_path = edit_path.clone();
                        let menu = menu.item(
                            PopupMenuItem::new("Edit file")
                                .disabled(busy || !edit_path.is_file())
                                .on_click(move |_, _, cx| {
                                    let _ = edit_panel.update(cx, |_, cx| {
                                        cx.emit(EditFileRequested(edit_path.clone()))
                                    });
                                }),
                        );
                        if group == Group::Staged {
                            return menu;
                        }
                        let panel = panel.clone();
                        let change = menu_change.clone();
                        menu.item(
                            PopupMenuItem::new("Delete")
                                .disabled(busy || change.status == 'D')
                                .on_click(move |_, window, cx| {
                                    let _ = panel.update(cx, |this, cx| {
                                        this.confirm_delete(change.clone(), window, cx)
                                    });
                                }),
                        )
                    })
            }))
    }
}
impl Render for CommitPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = window.text_style();
        let width = self
            .status
            .iter()
            .flat_map(|s| &s.changes)
            .map(|change| {
                window
                    .text_system()
                    .layout_line(
                        change.path.clone(),
                        rems(0.875).to_pixels(window.rem_size()),
                        &[style.to_run(change.path.len())],
                        None,
                    )
                    .width
                    + px(88.)
            })
            .fold(px(0.), Pixels::max);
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
                            .icon(IconName::RefreshCw)
                            .accessibility_label("Refresh")
                            .tooltip("Refresh")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .when(
                self.repositories
                    .as_ref()
                    .is_some_and(|roots| roots.len() > 1),
                |view| {
                    let roots = self.repositories.clone().unwrap();
                    let selected = self.directory.clone();
                    let panel = cx.entity().downgrade();
                    view.child(
                        div().px_2().pb_2().min_w_0().child(
                            Button::new("commit-repository")
                                .small()
                                .w_full()
                                .overflow_hidden()
                                .label(
                                    selected
                                        .as_deref()
                                        .map(repositories::folder_name)
                                        .unwrap_or_default(),
                                )
                                .icon(IconName::ChevronDown)
                                .accessibility_label("Commit repository")
                                .tooltip(
                                    selected
                                        .as_ref()
                                        .map(|path| path.display().to_string())
                                        .unwrap_or_default(),
                                )
                                .disabled(self.busy)
                                .dropdown_menu(move |mut menu, _, _| {
                                    for root in &roots {
                                        let panel = panel.clone();
                                        let root = root.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(repositories::folder_name(&root))
                                                .checked(selected.as_ref() == Some(&root))
                                                .on_click(move |_, window, cx| {
                                                    let _ = panel.update(cx, |panel, cx| {
                                                        panel.select_repository(
                                                            root.clone(),
                                                            window,
                                                            cx,
                                                        )
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                }),
                        ),
                    )
                },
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
            .when_some(self.notice.as_ref(), |view, notice| {
                view.child(
                    Label::new(notice.clone())
                        .id("commit-notice")
                        .p_2()
                        .text_xs(),
                )
            })
            .when(self.loading && self.status.is_none(), |view| {
                view.child(Label::new("Loading changes…").p_2().text_sm())
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(
                        v_flex()
                            .id("changed-files")
                            .test_support()
                            .size_full()
                            .overflow_scroll()
                            .track_scroll(&self.scroll)
                            .child(
                                v_flex()
                                    .min_w_full()
                                    .w(width)
                                    .flex_shrink_0()
                                    .gap_3()
                                    .child(self.group(Group::Staged, cx))
                                    .child(self.group(Group::Unstaged, cx)),
                            ),
                    )
                    // Keep the scrollbar viewport outside the translated scroll content.
                    .child(
                        div()
                            .id("commit-scrollbars")
                            .test_support()
                            .absolute()
                            .inset_0()
                            .child(
                                Scrollbar::vertical(&self.scroll)
                                    .id("commit-vertical-scrollbar")
                                    .viewport_from_layout(),
                            )
                            .child(
                                Scrollbar::horizontal(&self.scroll)
                                    .id("commit-horizontal-scrollbar")
                                    .mode(ScrollbarMode::Always)
                                    .viewport_from_layout(),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .p_2()
                    .gap_2()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Textarea::new(&self.message)
                            .aria_label("Commit message")
                            .disabled(self.busy),
                    )
                    .child(
                        Label::new("Commits all staged changes")
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("commit-changes")
                                    .small()
                                    .label("Commit")
                                    .disabled(!self.can_commit(cx))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.request_commit(false, cx)
                                        }),
                                    ),
                            )
                            .child(
                                Button::new("commit-push")
                                    .small()
                                    .label("Commit & Push")
                                    .disabled(!self.can_commit(cx))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.request_commit(true, cx)),
                                    ),
                            ),
                    ),
            )
    }
}
#[cfg(test)]
mod tests;
