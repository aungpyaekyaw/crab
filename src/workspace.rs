use gpui_kit::{
    component::{
        ActiveTheme, Sizable, WindowExt,
        h_flex,
        label::Label,
        notification::Notification,
        resizable::{h_resizable, resizable_panel, v_resizable},
        scroll::ScrollableElement,
        tab::{Tab, TabBar},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use crate::{
    claude::ClaudePanel,
    codex::{CodexPanel, PanelEvent},
    editor::{EditorArea, ReferencesFound},
    editor_log::{EditorLog, LogPanel},
    git::{
        CommitPatchRequested, GitAction, GitLog, RepositoryChanged,
        branch::BranchBar,
        changes::{
            CommitPanel, DiffRequested, EditFileRequested, OperationFinished, OperationRequested,
        },
    },
    menu::{
        FindInFile, FormatDocument, NewWindow, OpenDirectory, Quit, ReplaceInFile, SaveFile,
        SearchProject, ShowAbout, ShowClaude, ShowCodex, ShowCommitPanel, ShowEditorLog,
        ShowGitLog, ShowSettings,
    },
    project::{
        DirectoryOpened, FileSelected, ProjectOperationFinished, ProjectOperationRequested,
        ProjectPanel,
    },
    recent_projects::RecentProjects,
    search::{DoubleShift, OpenResult, ProjectSearch},
    terminal::TerminalDock,
};

mod welcome;

pub(crate) struct Workspace {
    focus_handle: FocusHandle,
    project_panel: Entity<ProjectPanel>,
    editor: Entity<EditorArea>,
    terminal: Entity<TerminalDock>,
    git_log: Entity<GitLog>,
    bottom_tab: usize,
    editor_log: Entity<LogPanel>,
    commit_panel: Entity<CommitPanel>,
    branch_bar: Entity<BranchBar>,
    commit_visible: bool,
    codex: Entity<CodexPanel>,
    codex_visible: bool,
    claude: Entity<ClaudePanel>,
    claude_visible: bool,
    project_root: Option<std::path::PathBuf>,
    double_shift: DoubleShift,
    references: Vec<lsp_types::Location>,
    references_scroll: ScrollHandle,
    _search_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.default_global::<RecentProjects>();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let project_panel = cx.new(|_| ProjectPanel::default());
        let editor = cx.new(|_| EditorArea::default());
        let terminal = cx.new(|_| TerminalDock::new());
        let git_log = cx.new(|cx| GitLog::new(window, cx));
        let editor_log = cx.new(LogPanel::new);
        let commit_panel = cx.new(|cx| CommitPanel::new(window, cx));
        let branch_bar = cx.new(|_| BranchBar::new());
        let codex = cx.new(|cx| CodexPanel::new(window, cx));
        let claude = cx.new(|cx| ClaudePanel::new(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&editor, window, |this, _, event: &ReferencesFound, _window, cx| {
                this.references = event.0.clone();
                this.references_scroll.set_offset(point(px(0.), px(0.)));
                this.bottom_tab = 3;
                cx.notify();
            }),
            cx.observe(&project_panel, |_, _, cx| cx.notify()),
            cx.observe_global::<EditorLog>(|this, cx| {
                if !cx.global::<EditorLog>().entries.is_empty() {
                    this.bottom_tab = 2;
                }
                cx.notify();
            }),
            cx.subscribe_in(&codex,window,|this,panel,event: &PanelEvent,window,cx|{
                match event {
                    PanelEvent::Send => {
                        if this.git_log.read(cx).merge_busy(cx) || this.commit_panel.read(cx).busy() || this.project_panel.read(cx).busy() { panel.update(cx,|panel,cx|panel.fail("Wait for the Git or file operation to finish.",cx)); }
                        else if this.claude.read(cx).busy() { panel.update(cx,|panel,cx|panel.fail("Wait for Claude to finish before asking Codex to work.",cx)); }
                        else if this.editor.update(cx,|editor,cx|editor.save_all(cx)) { panel.update(cx,|panel,cx|panel.send(window,cx)); }
                        else { panel.update(cx,|panel,cx|panel.fail("Save failed. Resolve unsaved files before asking Codex to work.",cx)); }
                    }
                    PanelEvent::Attach => { let context=this.editor.read(cx).codex_context(cx); panel.update(cx,|panel,cx|panel.attach(context,cx)); }
                    PanelEvent::Busy(busy) => this.lock_editors(*busy, cx),
                    PanelEvent::FilesChanged(root) => this.files_changed(root, window, cx),
                    PanelEvent::Review(patch) => this.editor.update(cx, |editor, cx| editor.open_patch("Codex · changes from this turn", patch, window, cx)),
                    PanelEvent::Close => this.set_codex_visible(false, cx),
                }
                cx.notify();
            }),
            cx.subscribe_in(&claude,window,|this,panel,event: &PanelEvent,window,cx|{
                match event {
                    PanelEvent::Send => {
                        if this.git_log.read(cx).merge_busy(cx) || this.commit_panel.read(cx).busy() || this.project_panel.read(cx).busy() { panel.update(cx,|panel,cx|panel.fail("Wait for the Git or file operation to finish.",cx)); }
                        else if this.codex.read(cx).busy() { panel.update(cx,|panel,cx|panel.fail("Wait for Codex to finish before asking Claude to work.",cx)); }
                        else if this.editor.update(cx,|editor,cx|editor.save_all(cx)) { panel.update(cx,|panel,cx|panel.send(window,cx)); }
                        else { panel.update(cx,|panel,cx|panel.fail("Save failed. Resolve unsaved files before asking Claude to work.",cx)); }
                    }
                    PanelEvent::Attach => { let context=this.editor.read(cx).codex_context(cx); panel.update(cx,|panel,cx|panel.attach(context,cx)); }
                    PanelEvent::Busy(busy) => this.lock_editors(*busy, cx),
                    PanelEvent::FilesChanged(root) => this.files_changed(root, window, cx),
                    PanelEvent::Review(_) => {}
                    PanelEvent::Close => this.claude_visible=false,
                }
                cx.notify();
            }),
            cx.subscribe_in(
                &commit_panel,
                window,
                |this, _, request: &DiffRequested, window, cx| {
                    this.editor.update(cx, |editor, cx| editor.open_diff(request.clone(), window, cx));
                },
            ),
            cx.subscribe_in(&commit_panel, window, |this, _, request: &EditFileRequested, window, cx| {
                this.editor.update(cx, |editor, cx| editor.open_file(&request.0, window, cx));
            }),
            cx.observe(&editor, |this, editor, cx| {
                let path = editor.read(cx).active_path(cx);
                this.branch_bar.update(cx, |bar, cx| bar.set_file_path(path, cx));
                let services = editor.read(cx).active_language_services(cx);
                this.branch_bar.update(cx, |bar, cx| bar.set_language_services(services, cx));
            }),
            cx.subscribe_in(&commit_panel, window, |this, panel, request: &OperationRequested, window, cx| {
                if this.agent_busy(cx) || this.git_log.read(cx).merge_busy(cx) || panel.read(cx).busy() || this.project_panel.read(cx).busy() {
                    panel.update(cx, |panel, cx| panel.fail("Wait for the current agent, Git, or file operation to finish.", cx));
                    return;
                }
                if !this.editor.update(cx, |editor, cx| editor.save_all(cx)) {
                    panel.update(cx, |panel, cx| panel.fail("Save failed. Resolve unsaved files before changing Git.", cx));
                    return;
                }
                this.editor.update(cx, |editor, cx| editor.set_agent_lock(Some(request.root.clone()), cx));
                panel.update(cx, |panel, cx| panel.run(request.clone(), window, cx));
            }),
            cx.subscribe_in(&commit_panel, window, |this, _, event: &OperationFinished, window, cx| {
                this.editor.update(cx, |editor, cx| {
                    if let Some(path) = &event.deleted { editor.forget_deleted_file(path, cx); }
                    editor.set_agent_lock(None, cx);
                    editor.reload_clean_files(&event.root, window, cx);
                });
                this.project_panel.update(cx, |panel, cx| panel.refresh_after_merge(&event.root, cx));
                if let Some(root) = this.project_root.clone() {
                    this.git_log.update(cx, |log, cx| log.refresh(cx));
                    this.branch_bar.update(cx, |bar, cx| bar.set_directory(root, cx));
                }
                this.editor.update(cx, |editor, cx| editor.refresh_diffs(cx));
                cx.notify();
            }),
            cx.subscribe_in(
                &git_log,
                window,
                |this, log, request: &GitAction, window, cx| {
                    if this.agent_busy(cx) || this.commit_panel.read(cx).busy() || this.project_panel.read(cx).busy() {
                        log.update(cx,|log,cx|log.merge_error("Wait for agent, Git, and file operations before merging or cherry-picking.",cx));
                        return;
                    }
                    if this.editor.update(cx, |editor, cx| editor.save_all(cx)) {
                        log.update(cx, |log, cx| {
                            log.begin_operation(request.clone(), window, cx)
                        });
                    } else {
                        log.update(cx, |log, cx| {
                            log.merge_error(
                                "Save failed. Resolve the editor's save error before changing Git.",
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
                    this.editor.update(cx, |editor, cx| editor.refresh_diffs(cx));
                },
            ),
            cx.subscribe_in(
                &git_log,
                window,
                |this, _, event: &EditFileRequested, window, cx| {
                    this.editor
                        .update(cx, |editor, cx| editor.open_file(&event.0, window, cx));
                },
            ),
            cx.subscribe_in(
                &git_log,
                window,
                |this, _, event: &CommitPatchRequested, window, cx| {
                    this.editor.update(cx, |editor, cx| {
                        editor.open_patch(&event.title, &event.patch, window, cx)
                    });
                },
            ),
            cx.subscribe_in(&project_panel, window, |this, panel, request: &ProjectOperationRequested, window, cx| {
                if this.agent_busy(cx) || this.git_log.read(cx).merge_busy(cx) || this.commit_panel.read(cx).busy() || panel.read(cx).busy() || panel.read(cx).loading() {
                    window.push_notification(Notification::error("Wait for the current agent or file operation to finish."), cx);
                    return;
                }
                if this.project_root.as_ref() != Some(&request.root) { return; }
                if !this.editor.update(cx, |editor, cx| editor.save_all(cx)) {
                    window.push_notification(Notification::error("Save failed. Resolve unsaved files before changing project files."), cx);
                    return;
                }
                this.editor.update(cx, |editor, cx| editor.set_agent_lock(Some(request.root.canonicalize().unwrap_or_else(|_| request.root.clone())), cx));
                panel.update(cx, |panel, cx| panel.run(request.clone(), window, cx));
            }),
            cx.subscribe_in(&project_panel, window, |this, _, event: &ProjectOperationFinished, window, cx| {
                this.editor.update(cx, |editor, cx| {
                    if let Some(path) = &event.deleted { editor.forget_deleted_file(path, cx); }
                    editor.set_agent_lock(None, cx);
                    editor.reload_clean_files(&event.root, window, cx);
                    editor.refresh_diffs(cx);
                    if let Some(path) = &event.created { editor.open_file(path, window, cx); }
                });
                this.commit_panel.update(cx, |panel, cx| panel.refresh(cx));
            }),
            cx.subscribe_in(&project_panel, window, |this, _, event: &DirectoryOpened, window, cx| {
                if let Err(error) = cx.global_mut::<RecentProjects>().remember(event.0.clone()) {
                    window.push_notification(Notification::error(format!("Could not save recent projects: {error}")), cx);
                }
                this.project_root=Some(event.0.clone());
                this.codex_visible = cx.global::<RecentProjects>().codex_open(&event.0);
                if this.codex_visible { this.claude_visible = false; }
                this.branch_bar.update(cx, |bar, cx| bar.set_directory(event.0.clone(), cx));
                this.codex.update(cx,|panel,cx|{
                    panel.set_directory(event.0.clone(),cx);
                    if this.codex_visible { panel.opened(window,cx); }
                });
                this.claude.update(cx,|panel,cx|{
                    panel.set_directory(event.0.clone(),cx);
                    if this.claude_visible { panel.opened(window,cx); }
                });
                this.commit_panel
                    .update(cx, |panel, cx| panel.set_directory(event.0.clone(), window, cx));
                this.terminal
                    .update(cx, |terminal, cx| terminal.set_directory(event.0.clone(), window, cx));
                cx.notify();
                this.git_log
                    .update(cx, |log, cx| log.set_directory(event.0.clone(), cx));
            }),
            cx.subscribe_in(
                &project_panel,
                window,
                |this, _, event: &FileSelected, window, cx| {
                    this.editor
                        .update(cx, |editor, cx| editor.open_file(&event.0, window, cx));
                    cx.notify();
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && this.commit_visible {
                    this.commit_panel.update(cx, |panel, cx| panel.refresh(cx));
                    this.editor.update(cx, |editor, cx| editor.refresh_diffs(cx));
                }
                if !window.is_window_active() {
                    this.double_shift.reset();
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
        let weak_commit = commit_panel.downgrade();
        let weak_project = project_panel.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            if weak_project
                .upgrade()
                .is_some_and(|panel| panel.read(cx).busy())
            {
                return false;
            }
            if weak_commit
                .upgrade()
                .is_some_and(|panel| panel.read(cx).busy())
            {
                return false;
            }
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
            bottom_tab: 0,
            editor_log,
            commit_panel,
            branch_bar,
            commit_visible: false,
            codex,
            codex_visible: false,
            claude,
            claude_visible: false,
            project_root: None,
            double_shift: DoubleShift::default(),
            references: Vec::new(),
            references_scroll: ScrollHandle::new(),
            _search_subscription: None,
            _subscriptions: subscriptions,
        }
    }

    fn search_project(&mut self, _: &SearchProject, window: &mut Window, cx: &mut Context<Self>) {
        self.double_shift.reset();
        if window.has_active_dialog(cx) {
            return;
        }
        let Some(root) = self
            .project_root
            .as_ref()
            .and_then(|root| root.canonicalize().ok())
        else {
            window.push_notification(
                Notification::info("Open a project directory to search."),
                cx,
            );
            return;
        };
        let search = cx.new(|cx| ProjectSearch::new(root, window, cx));
        self._search_subscription = Some(cx.subscribe_in(
            &search,
            window,
            |this, _, result: &OpenResult, window, cx| {
                if this
                    .project_root
                    .as_ref()
                    .and_then(|root| root.canonicalize().ok())
                    .as_ref()
                    == Some(&result.root)
                {
                    window.close_dialog(cx);
                    this.editor.update(cx, |editor, cx| {
                        editor.open_file_at(&result.path, result.line, window, cx)
                    });
                    cx.notify();
                }
            },
        ));
        ProjectSearch::open(&search, window, cx);
    }

    fn set_codex_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.codex_visible = visible;
        if let Some(root) = &self.project_root
            && let Err(error) = cx
                .global_mut::<RecentProjects>()
                .set_codex_open(root, visible)
        {
            self.codex.update(cx, |panel, cx| {
                panel.fail(format!("Could not save Codex panel state: {error}"), cx)
            });
        }
    }

    fn open_directory(&mut self, _: &OpenDirectory, _: &mut Window, cx: &mut Context<Self>) {
        self.open_project(None, cx);
    }

    fn open_project(&mut self, path: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        if self.project_panel.read(cx).busy() {
            return;
        }
        if self.commit_panel.read(cx).busy() {
            self.commit_panel.update(cx, |panel, cx| {
                panel.fail("Wait for the Git operation before changing projects.", cx)
            });
            return;
        }
        if self.codex.read(cx).busy() {
            self.set_codex_visible(true, cx);
            self.claude_visible = false;
            self.codex.update(cx, |panel, cx| {
                panel.fail("Stop Codex before changing projects.", cx)
            });
            cx.notify();
            return;
        }
        if self.claude.read(cx).busy() {
            self.claude_visible = true;
            self.set_codex_visible(false, cx);
            self.claude.update(cx, |panel, cx| {
                panel.fail("Stop Claude before changing projects.", cx)
            });
            cx.notify();
            return;
        }
        self.project_panel.update(cx, |panel, cx| match path {
            Some(path) => panel.open_path(path, cx),
            None => panel.open_directory(cx),
        });
    }

    fn save_file(&mut self, _: &SaveFile, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.save_active(cx));
    }

    fn quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        if !self.project_panel.read(cx).busy()
            && !self.git_log.read(cx).merge_busy(cx)
            && !self.commit_panel.read(cx).busy()
            && self.editor.update(cx, |editor, cx| editor.save_all(cx))
        {
            self.codex.update(cx, |panel, cx| panel.disconnect(cx));
            self.claude.update(cx, |panel, cx| panel.disconnect(cx));
            cx.quit();
        }
    }

    fn agent_busy(&self, cx: &App) -> bool {
        self.codex.read(cx).busy() || self.claude.read(cx).busy()
    }

    /// Project editors stay read-only while either agent works.
    fn lock_editors(&mut self, busy: bool, cx: &mut Context<Self>) {
        let root = if busy || self.agent_busy(cx) {
            self.project_root.clone()
        } else {
            None
        };
        self.editor
            .update(cx, |editor, cx| editor.set_agent_lock(root, cx));
    }

    fn files_changed(
        &mut self,
        root: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor
            .update(cx, |editor, cx| editor.reload_clean_files(root, window, cx));
        self.project_panel
            .update(cx, |panel, cx| panel.refresh_after_merge(root, cx));
        self.commit_panel.update(cx, |panel, cx| panel.refresh(cx));
    }

    fn show_commit_panel(&mut self, _: &ShowCommitPanel, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_visible = true;
        self.commit_panel
            .update(cx, |panel, cx| panel.show(true, cx));
        cx.notify();
    }

    fn show_git_log(&mut self, _: &ShowGitLog, window: &mut Window, cx: &mut Context<Self>) {
        self.bottom_tab = 1;
        self.git_log.update(cx, |log, cx| log.show(window, cx));
        cx.notify();
    }

    fn render_references(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locations = self.references.clone();
        let scroll = self.references_scroll.clone();
        v_flex()
            .id("references-panel")
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .p_2()
                    .child(format!("{} reference{}", locations.len(), if locations.len() == 1 { "" } else { "s" })),
            )
            .child(
                v_flex()
                    .id("references-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .p_2()
                    .gap_1()
                    .when(locations.is_empty(), |view| {
                        view.child(
                            Label::new("No references found.")
                                .text_color(cx.theme().muted_foreground),
                        )
                    })
                    .children(locations.into_iter().enumerate().map(|(index, location)| {
                        let path = url::Url::parse(location.uri.as_str())
                            .ok()
                            .and_then(|uri| uri.to_file_path().ok())
                            .unwrap_or_default();
                        let line = location.range.start.line + 1;
                        let display = format!("{}:{}", path.display(), line);
                        div()
                            .id(("reference", index))
                            .flex_shrink_0()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(cx.theme().accent.opacity(0.1)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.editor.update(cx, |editor, cx| {
                                    editor.open_file_at(&path, Some(line), window, cx);
                                });
                                cx.notify();
                            }))
                            .child(Label::new(display).text_sm())
                    }))
                    .vertical_scrollbar(&scroll),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = v_flex()
            .id("workspace")
            .test_support()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::search_project))
            .on_action(cx.listener(|this, _: &FindInFile, window, cx| {
                this.editor
                    .update(cx, |editor, cx| editor.find(false, window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ReplaceInFile, window, cx| {
                this.editor
                    .update(cx, |editor, cx| editor.find(true, window, cx));
                cx.notify();
            }))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, _| {
                if event.keystroke.key != "shift" {
                    this.double_shift.reset();
                }
            }))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    if this
                        .double_shift
                        .update(event.modifiers, std::time::Instant::now())
                    {
                        this.search_project(&SearchProject, window, cx);
                    }
                }),
            )
            .on_action(cx.listener(Self::open_directory))
            .on_action(cx.listener(|this, _: &NewWindow, window, cx| {
                if let Err(error) = crate::app::new_instance(this.project_root.as_deref()) {
                    window.push_notification(
                        Notification::error(format!("Could not open another window: {error}")),
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(Self::save_file))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::show_git_log))
            .on_action(cx.listener(|this, _: &ShowEditorLog, _, cx| {
                this.bottom_tab = 2;
                cx.notify();
            }))
            .on_action(cx.listener(Self::show_commit_panel))
            .on_action(cx.listener(|this, _: &ShowCodex, window, cx| {
                this.set_codex_visible(!this.codex_visible, cx);
                if this.codex_visible {
                    this.claude_visible = false;
                    this.codex.update(cx, |panel, cx| panel.opened(window, cx));
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowClaude, window, cx| {
                this.claude_visible = !this.claude_visible;
                if this.claude_visible {
                    this.set_codex_visible(false, cx);
                    this.claude.update(cx, |panel, cx| panel.opened(window, cx));
                }
                cx.notify();
            }))
            .on_action(
                cx.listener(|_, _: &ShowAbout, window, cx| crate::menu::show_about(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ShowSettings, window, cx| {
                crate::settings::open(this.project_root.clone(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &FormatDocument, window, cx| {
                this.editor
                    .update(cx, |editor, cx| editor.format_active(window, cx));
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        #[cfg(not(target_os = "macos"))]
        let workspace = workspace.child(crate::menu::menu_bar(cx));
        if self.project_root.is_none()
            && !self.commit_visible
            && !self.codex_visible
            && !self.claude_visible
            && self.bottom_tab == 0
        {
            return workspace.child(self.render_welcome(cx));
        }
        workspace.child(
            div().flex_1().min_h_0().child(
                h_resizable("codex-panes")
                    .child(
                        resizable_panel().size_range(px(100.)..Pixels::MAX).child(
                            v_resizable("workspace-panes")
                                .child(
                                    resizable_panel().size_range(px(132.)..Pixels::MAX).child(
                                        h_resizable("sidebar-panes")
                                            .child(
                                                resizable_panel()
                                                    .size(px(240.))
                                                    .flex_none()
                                                    .size_range(px(160.)..px(600.))
                                                    .visible(
                                                        !((self.codex_visible
                                                            || self.claude_visible)
                                                            && window.viewport_size().width
                                                                < px(900.)),
                                                    )
                                                    .child(
                                                        v_flex()
                                                            .id("left-sidebar")
                                                            .w_full()
                                                            .h_full()
                                                            .flex_shrink_0()
                                                            .child(
                                                                TabBar::new("sidebar-tabs")
                                                                    .small()
                                                                    .flex_shrink_0()
                                                                    .selected_index(usize::from(
                                                                        self.commit_visible,
                                                                    ))
                                                                    .child(
                                                                        Tab::new().label("Project"),
                                                                    )
                                                                    .child(
                                                                        Tab::new().label("Commit"),
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        |this, index, _, cx| {
                                                                            this.commit_visible =
                                                                                *index == 1;
                                                                            this.commit_panel
                                                                                .update(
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
                                                                    self.commit_panel
                                                                        .clone()
                                                                        .into_any_element()
                                                                } else {
                                                                    self.project_panel
                                                                        .clone()
                                                                        .into_any_element()
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                resizable_panel()
                                                    .size_range(px(100.)..Pixels::MAX)
                                                    .child(
                                                        div().flex_1().min_w_0().h_full().child(
                                                            self.editor.clone(),
                                                        ),
                                                    ),
                                            ),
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
                                                        .selected_index(self.bottom_tab)
                                                        .child(Tab::new().label("Terminal"))
                                                        .child(Tab::new().label("Git Log"))
                                                        .child(Tab::new().label("Editor Log"))
                                                        .child(Tab::new().label("References"))
                                                        .on_click(cx.listener(
                                                            |this, index, window, cx| {
                                                                this.bottom_tab = *index;
                                                                if this.bottom_tab == 1 {
                                                                    this.git_log.update(
                                                                        cx,
                                                                        |log, cx| {
                                                                            log.show(window, cx)
                                                                        },
                                                                    );
                                                                } else if this.bottom_tab == 0 {
                                                                    this.terminal.update(
                                                                        cx,
                                                                        |terminal, cx| {
                                                                            terminal
                                                                                .focus(window, cx)
                                                                        },
                                                                    );
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    div().flex_1().min_h_0().child(
                                                        match self.bottom_tab {
                                                            1 => self
                                                                .git_log
                                                                .clone()
                                                                .into_any_element(),
                                                            2 => self
                                                                .editor_log
                                                                .clone()
                                                                .into_any_element(),
                                                            3 => self.render_references(window, cx).into_any_element(),
                                                            _ => self
                                                                .terminal
                                                                .clone()
                                                                .into_any_element(),
                                                        },
                                                    ),
                                                ),
                                        ),
                                ),
                        ),
                    )
                    .child(
                        resizable_panel()
                            .size(px(380.))
                            .flex_none()
                            .size_range(px(260.)..window.viewport_size().width * 0.65)
                            .visible(self.codex_visible || self.claude_visible)
                            .child(
                                v_flex()
                                    .id("agent-sidebar")
                                    .test_support()
                                    .size_full()
                                    .min_h_0()
                                    .child(
                                        TabBar::new("agent-tabs")
                                            .small()
                                            .flex_shrink_0()
                                            .selected_index(usize::from(self.claude_visible))
                                            .child(Tab::new().label("Codex"))
                                            .child(Tab::new().label("Claude"))
                                            .on_click(cx.listener(|this, index, window, cx| {
                                                this.claude_visible = *index == 1;
                                                this.set_codex_visible(!this.claude_visible, cx);
                                                if this.claude_visible {
                                                    this.claude.update(cx, |panel, cx| panel.opened(window, cx));
                                                } else {
                                                    this.codex.update(cx, |panel, cx| panel.opened(window, cx));
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div().flex_1().min_h_0().child(
                                            if self.claude_visible {
                                                self.claude.clone().into_any_element()
                                            } else {
                                                self.codex.clone().into_any_element()
                                            },
                                        ),
                                    ),
                            ),
                    ),
            ),
        ).child(self.branch_bar.clone())
    }
}

#[cfg(test)]
mod tests;
