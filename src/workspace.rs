use gpui_kit::{
    component::{
        ActiveTheme, Sizable, h_flex,
        resizable::{resizable_panel, v_resizable},
        tab::{Tab, TabBar},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use crate::{
    codex::{CodexPanel, PanelEvent},
    editor::EditorArea,
    git::{
        GitLog, MergeRequest, RepositoryChanged,
        changes::{ChangeView, CloseDiff, CommitPanel, DiffRequested},
    },
    menu::{
        FormatDocument, OpenDirectory, Quit, SaveFile, ShowCodex, ShowCommitPanel, ShowGitLog,
        ShowSettings,
    },
    project::{DirectoryOpened, FileSelected, ProjectPanel},
    terminal::TerminalDock,
};

pub(crate) struct Workspace {
    focus_handle: FocusHandle,
    project_panel: Entity<ProjectPanel>,
    editor: Entity<EditorArea>,
    terminal: Entity<TerminalDock>,
    git_log: Entity<GitLog>,
    git_visible: bool,
    commit_panel: Entity<CommitPanel>,
    change_view: Entity<ChangeView>,
    commit_visible: bool,
    diff_visible: bool,
    codex: Entity<CodexPanel>,
    codex_visible: bool,
    project_root: Option<std::path::PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let project_panel = cx.new(|_| ProjectPanel::default());
        let editor = cx.new(|_| EditorArea::default());
        let terminal = cx.new(|cx| TerminalDock::new(window, cx));
        let git_log = cx.new(GitLog::new);
        let commit_panel = cx.new(|_| CommitPanel::new());
        let change_view = cx.new(ChangeView::new);
        let codex = cx.new(|cx| CodexPanel::new(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&codex,window,|this,panel,event: &PanelEvent,window,cx|{
                match event {
                    PanelEvent::Send => {
                        if this.git_log.read(cx).merge_busy(cx) { panel.update(cx,|panel,cx|panel.fail("Wait for the Git operation to finish.",cx)); }
                        else if this.editor.update(cx,|editor,cx|editor.save_all(cx)) { panel.update(cx,|panel,cx|panel.send(window,cx)); }
                        else { panel.update(cx,|panel,cx|panel.fail("Save failed. Resolve unsaved files before asking Codex to work.",cx)); }
                    }
                    PanelEvent::Attach => { let context=this.editor.read(cx).codex_context(cx); panel.update(cx,|panel,cx|panel.attach(context,cx)); }
                    PanelEvent::Busy(busy) => { let root=if *busy {this.project_root.clone()}else{None}; this.editor.update(cx,|editor,cx|editor.set_agent_lock(root,cx)); }
                    PanelEvent::FilesChanged(root) => {
                        this.editor.update(cx,|editor,cx|editor.reload_clean_files(root,window,cx));
                        this.project_panel.update(cx,|panel,cx|panel.refresh_after_merge(root,cx));
                        this.commit_panel.update(cx,|panel,cx|panel.refresh(cx));
                    }
                    PanelEvent::Review(patch) => {this.change_view.update(cx,|view,cx|view.open_patch("Codex · changes from this turn",patch,cx));this.diff_visible=true;}
                    PanelEvent::Close => this.codex_visible=false,
                }
                cx.notify();
            }),
            cx.subscribe_in(
                &commit_panel,
                window,
                |this, _, request: &DiffRequested, _, cx| {
                    if this.editor.update(cx, |editor, cx| editor.save_all(cx)) {
                        this.change_view
                            .update(cx, |view, cx| view.open(request.clone(), cx));
                        this.diff_visible = true;
                    } else {
                        this.diff_visible = false;
                    }
                    cx.notify();
                },
            ),
            cx.subscribe(&change_view, |this, _, _: &CloseDiff, cx| {
                this.diff_visible = false;
                cx.notify();
            }),
            cx.subscribe_in(
                &git_log,
                window,
                |this, log, request: &MergeRequest, window, cx| {
                    if this.codex.read(cx).busy() {
                        log.update(cx,|log,cx|log.merge_error("Stop Codex before merging branches.",cx));
                        return;
                    }
                    if this.editor.update(cx, |editor, cx| editor.save_all(cx)) {
                        log.update(cx, |log, cx| {
                            log.begin_merge(Some(request.clone()), window, cx)
                        });
                    } else {
                        log.update(cx, |log, cx| {
                            log.merge_error(
                                "Save failed. Resolve the editor's save error before merging.",
                                cx,
                            )
                        });
                    }
                },
            ),
            cx.subscribe_in(
                &git_log,
                window,
                |this, _, event: &RepositoryChanged, window, cx| {
                    this.editor.update(cx, |editor, cx| {
                        editor.reload_clean_files(&event.0, window, cx)
                    });
                    this.project_panel
                        .update(cx, |panel, cx| panel.refresh_after_merge(&event.0, cx));
                    this.commit_panel.update(cx, |panel, cx| panel.refresh(cx));
                    if this.diff_visible {
                        this.change_view.update(cx, |view, cx| view.refresh(cx));
                    }
                },
            ),
            cx.subscribe(&project_panel, |this, _, event: &DirectoryOpened, cx| {
                this.diff_visible = false;
                this.project_root=Some(event.0.clone());
                this.codex.update(cx,|panel,cx|panel.set_directory(event.0.clone(),cx));
                this.commit_panel
                    .update(cx, |panel, cx| panel.set_directory(event.0.clone(), cx));
                this.terminal
                    .update(cx, |terminal, _| terminal.set_directory(event.0.clone()));
                cx.notify();
                this.git_log
                    .update(cx, |log, cx| log.set_directory(event.0.clone(), cx));
            }),
            cx.subscribe_in(
                &project_panel,
                window,
                |this, _, event: &FileSelected, window, cx| {
                    this.diff_visible = false;
                    this.editor
                        .update(cx, |editor, cx| editor.open_file(&event.0, window, cx));
                    cx.notify();
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && this.commit_visible {
                    this.commit_panel.update(cx, |panel, cx| panel.refresh(cx));
                    if this.diff_visible {
                        this.change_view.update(cx, |view, cx| view.refresh(cx));
                    }
                }
                if !window.is_window_active() {
                    this.editor.update(cx, |editor, cx| {
                        editor.save_all(cx);
                    });
                }
            }),
            cx.on_focus_lost(window, |this, window, cx| {
                this.focus_handle.focus(window, cx);
            }),
        ];
        let weak_editor = editor.downgrade();
        let weak_log = git_log.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            if weak_log
                .upgrade()
                .is_some_and(|log| log.read(cx).merge_busy(cx))
            {
                return false;
            }
            weak_editor
                .update(cx, |editor, cx| editor.save_all(cx))
                .unwrap_or(true)
        });
        Self {
            focus_handle,
            project_panel,
            editor,
            terminal,
            git_log,
            git_visible: false,
            commit_panel,
            change_view,
            commit_visible: false,
            diff_visible: false,
            codex,
            codex_visible: false,
            project_root: None,
            _subscriptions: subscriptions,
        }
    }

    fn open_directory(&mut self, _: &OpenDirectory, _: &mut Window, cx: &mut Context<Self>) {
        if self.codex.read(cx).busy() {
            self.codex_visible = true;
            self.codex.update(cx, |panel, cx| {
                panel.fail("Stop Codex before changing projects.", cx)
            });
            cx.notify();
            return;
        }
        self.project_panel
            .update(cx, |panel, cx| panel.open_directory(cx));
    }

    fn save_file(&mut self, _: &SaveFile, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.save_active(cx));
    }

    fn quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        if !self.git_log.read(cx).merge_busy(cx)
            && self.editor.update(cx, |editor, cx| editor.save_all(cx))
        {
            self.codex.update(cx, |panel, cx| panel.disconnect(cx));
            cx.quit();
        }
    }

    fn show_commit_panel(&mut self, _: &ShowCommitPanel, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_visible = true;
        self.commit_panel
            .update(cx, |panel, cx| panel.show(true, cx));
        cx.notify();
    }

    fn show_git_log(&mut self, _: &ShowGitLog, window: &mut Window, cx: &mut Context<Self>) {
        self.git_visible = true;
        self.git_log.update(cx, |log, cx| log.show(window, cx));
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = v_flex()
            .id("workspace")
            .test_support()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_directory))
            .on_action(cx.listener(Self::save_file))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::show_git_log))
            .on_action(cx.listener(Self::show_commit_panel))
            .on_action(cx.listener(|this, _: &ShowCodex, _, cx| {
                this.codex_visible = !this.codex_visible;
                cx.notify();
            }))
            .on_action(
                cx.listener(|_, _: &ShowSettings, window, cx| crate::settings::open(window, cx)),
            )
            .on_action(cx.listener(|this, _: &FormatDocument, window, cx| {
                if !this.diff_visible {
                    this.editor
                        .update(cx, |editor, cx| editor.format_active(window, cx));
                }
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        #[cfg(not(target_os = "macos"))]
        let workspace = workspace.child(crate::menu::menu_bar(cx));
        workspace.child(
            h_flex()
                .flex_1()
                .min_h_0()
                .child(
                    div().flex_1().h_full().min_w_0().min_h_0().child(
                        v_resizable("workspace-panes")
                            .child(
                                resizable_panel().size_range(px(132.)..Pixels::MAX).child(
                                    h_flex()
                                        .size_full()
                                        .min_h_0()
                                        .child(
                                            v_flex()
                                                .id("left-sidebar")
                                                .when(
                                                    self.codex_visible
                                                        && window.viewport_size().width < px(900.),
                                                    |view| view.hidden(),
                                                )
                                                .w(px(240.))
                                                .h_full()
                                                .flex_shrink_0()
                                                .child(
                                                    TabBar::new("sidebar-tabs")
                                                        .small()
                                                        .flex_shrink_0()
                                                        .selected_index(usize::from(
                                                            self.commit_visible,
                                                        ))
                                                        .child(Tab::new().label("Project"))
                                                        .child(Tab::new().label("Commit"))
                                                        .on_click(cx.listener(
                                                            |this, index, _, cx| {
                                                                this.commit_visible = *index == 1;
                                                                this.commit_panel.update(
                                                                    cx,
                                                                    |panel, cx| {
                                                                        panel.show(
                                                                            this.commit_visible,
                                                                            cx,
                                                                        )
                                                                    },
                                                                );
                                                                cx.notify();
                                                            },
                                                        )),
                                                )
                                                .child(div().flex_1().min_h_0().child(
                                                    if self.commit_visible {
                                                        self.commit_panel.clone().into_any_element()
                                                    } else {
                                                        self.project_panel
                                                            .clone()
                                                            .into_any_element()
                                                    },
                                                )),
                                        )
                                        .child(div().flex_1().min_w_0().h_full().child(
                                            if self.diff_visible {
                                                self.change_view.clone().into_any_element()
                                            } else {
                                                self.editor.clone().into_any_element()
                                            },
                                        )),
                                ),
                            )
                            .child(
                                resizable_panel()
                                    .size(px(240.))
                                    .size_range(px(152.)..Pixels::MAX)
                                    .child(
                                        v_flex()
                                            .size_full()
                                            .min_h_0()
                                            .child(
                                                TabBar::new("tool-tabs")
                                                    .small()
                                                    .flex_shrink_0()
                                                    .selected_index(usize::from(self.git_visible))
                                                    .child(Tab::new().label("Terminal"))
                                                    .child(Tab::new().label("Git Log"))
                                                    .on_click(cx.listener(
                                                        |this, index, window, cx| {
                                                            this.git_visible = *index == 1;
                                                            if this.git_visible {
                                                                this.git_log
                                                                    .update(cx, |log, cx| {
                                                                        log.show(window, cx)
                                                                    });
                                                            } else {
                                                                this.terminal.update(
                                                                    cx,
                                                                    |terminal, cx| {
                                                                        terminal.focus(window, cx)
                                                                    },
                                                                );
                                                            }
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(div().flex_1().min_h_0().child(
                                                if self.git_visible {
                                                    self.git_log.clone().into_any_element()
                                                } else {
                                                    self.terminal.clone().into_any_element()
                                                },
                                            )),
                                    ),
                            ),
                    ),
                )
                .when(self.codex_visible, |view| {
                    view.child(
                        div()
                            .w(px(380.))
                            .max_w(relative(0.65))
                            .flex_shrink_0()
                            .h_full()
                            .border_l_1()
                            .border_color(cx.theme().border)
                            .child(self.codex.clone()),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests;
