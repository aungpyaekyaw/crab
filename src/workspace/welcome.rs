use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName,
        button::{Button, ButtonVariants},
        label::Label,
        separator::Separator,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::Workspace;
use crate::recent_projects::RecentProjects;

impl Workspace {
    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.project_panel.read(cx);
        let loading = panel.loading();
        let recent = cx.global::<RecentProjects>();
        v_flex()
            .id("welcome-screen")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .px_6()
            .pt_12()
            .pb_6()
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .max_w(px(560.))
                    .gap_8()
                    .child(
                        v_flex()
                            .gap_4()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(Label::new("Tiny Editor").text_3xl())
                                    .child(
                                        Label::new("Open a project to get started.")
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                            .child(
                                Button::new("welcome-open-project")
                                    .primary()
                                    .icon(IconName::FolderOpen)
                                    .label(if loading {
                                        "Opening project…"
                                    } else {
                                        "Open Project…"
                                    })
                                    .disabled(loading)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.open_project(None, cx)),
                                    ),
                            )
                            .when_some(panel.error(), |view, error| {
                                view.child(
                                    Label::new(error.to_owned())
                                        .id("welcome-error")
                                        .text_color(cx.theme().danger),
                                )
                            }),
                    )
                    .child(Separator::horizontal())
                    .child(
                        v_flex()
                            .gap_2()
                            .child(Label::new("Recent Projects").text_lg())
                            .when_some(recent.error.as_ref(), |view, error| {
                                view.child(
                                    Label::new(error.clone()).text_color(cx.theme().danger),
                                )
                            })
                            .when(recent.paths.is_empty(), |view| {
                                view.child(
                                    Label::new(
                                        "No recent projects yet. Projects you open will appear here.",
                                    )
                                    .id("welcome-empty")
                                    .text_color(cx.theme().muted_foreground),
                                )
                            })
                            .children(recent.paths.iter().enumerate().map(|(index, path)| {
                                let path = path.clone();
                                let full_path = path.display().to_string();
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| full_path.clone());
                                Button::new(("recent-project", index))
                                    .ghost()
                                    .w_full()
                                    .h_auto()
                                    .p_3()
                                    .justify_start()
                                    .disabled(loading)
                                    .accessibility_label(format!("Open {name}, {full_path}"))
                                    .tooltip(full_path.clone())
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .w_full()
                                            .gap_1()
                                            .child(Label::new(name).truncate())
                                            .child(
                                                Label::new(full_path)
                                                    .text_sm()
                                                    .truncate()
                                                    .text_color(cx.theme().muted_foreground),
                                            ),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_project(Some(path.clone()), cx);
                                    }))
                            })),
                    ),
            )
    }
}
