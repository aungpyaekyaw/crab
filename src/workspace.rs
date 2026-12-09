use gpui_kit::{
    component::{
        ActiveTheme, h_flex,
        resizable::{resizable_panel, v_resizable},
        v_flex,
    },
    *,
};

use crate::{
    editor::EditorArea,
    menu::{OpenDirectory, Quit, SaveFile},
    project::{DirectoryOpened, FileSelected, ProjectPanel},
    terminal::TerminalDock,
};

pub(crate) struct Workspace {
    focus_handle: FocusHandle,
    project_panel: Entity<ProjectPanel>,
    editor: Entity<EditorArea>,
    terminal: Entity<TerminalDock>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let project_panel = cx.new(|_| ProjectPanel::default());
        let editor = cx.new(|_| EditorArea::default());
        let terminal = cx.new(|cx| TerminalDock::new(window, cx));
        let subscriptions = vec![
            cx.subscribe(&project_panel, |this, _, event: &DirectoryOpened, cx| {
                this.terminal
                    .update(cx, |terminal, _| terminal.set_directory(event.0.clone()));
            }),
            cx.subscribe_in(
                &project_panel,
                window,
                |this, _, event: &FileSelected, window, cx| {
                    this.editor
                        .update(cx, |editor, cx| editor.open_file(&event.0, window, cx));
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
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
        window.on_window_should_close(cx, move |_, cx| {
            weak_editor
                .update(cx, |editor, cx| editor.save_all(cx))
                .unwrap_or(true)
        });
        Self {
            focus_handle,
            project_panel,
            editor,
            terminal,
            _subscriptions: subscriptions,
        }
    }

    fn open_directory(&mut self, _: &OpenDirectory, _: &mut Window, cx: &mut Context<Self>) {
        self.project_panel
            .update(cx, |panel, cx| panel.open_directory(cx));
    }

    fn save_file(&mut self, _: &SaveFile, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.save_active(cx));
    }

    fn quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        if self.editor.update(cx, |editor, cx| editor.save_all(cx)) {
            cx.quit();
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = v_flex()
            .id("workspace")
            .test_support()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_directory))
            .on_action(cx.listener(Self::save_file))
            .on_action(cx.listener(Self::quit))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        #[cfg(not(target_os = "macos"))]
        let workspace = workspace.child(crate::menu::menu_bar(cx));
        workspace.child(
            div().flex_1().min_h_0().child(
                v_resizable("workspace-panes")
                    .child(
                        resizable_panel().size_range(px(100.)..Pixels::MAX).child(
                            h_flex()
                                .size_full()
                                .min_h_0()
                                .child(self.project_panel.clone())
                                .child(self.editor.clone()),
                        ),
                    )
                    .child(
                        resizable_panel()
                            .size(px(240.))
                            .size_range(px(120.)..Pixels::MAX)
                            .child(self.terminal.clone()),
                    ),
            ),
        )
    }
}

#[cfg(test)]
mod tests;
