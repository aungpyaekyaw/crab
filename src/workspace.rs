use gpui_kit::{
    component::{ActiveTheme, h_flex, v_flex},
    *,
};

use crate::{editor::EditorArea, menu::OpenDirectory, project::ProjectPanel};

pub(crate) struct Workspace {
    focus_handle: FocusHandle,
    project_panel: Entity<ProjectPanel>,
}

impl Workspace {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            focus_handle,
            project_panel: cx.new(|_| ProjectPanel::default()),
        }
    }

    fn open_directory(&mut self, _: &OpenDirectory, _: &mut Window, cx: &mut Context<Self>) {
        self.project_panel
            .update(cx, |panel, cx| panel.open_directory(cx));
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = v_flex()
            .id("workspace")
            .test_support()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_directory))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        #[cfg(not(target_os = "macos"))]
        let workspace = workspace.child(crate::menu::menu_bar(cx));
        workspace.child(
            h_flex()
                .flex_1()
                .min_h_0()
                .child(self.project_panel.clone())
                .child(EditorArea),
        )
    }
}

#[cfg(test)]
mod tests;
