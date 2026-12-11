use std::path::{Path, PathBuf};

use gpui_kit::{
    base::Popover,
    component::{
        ActiveTheme, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use crate::settings::{self, Service};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceState {
    Starting,
    Running,
    Failed(String),
}

impl ServiceState {
    fn label(&self) -> &'static str {
        match self {
            Self::Starting => "Starting…",
            Self::Running => "Running",
            Self::Failed(_) => "Failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServiceStatus {
    pub service: Service,
    pub root: PathBuf,
    pub state: ServiceState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileServices {
    pub path: PathBuf,
    pub services: Vec<ServiceStatus>,
}

fn language(path: &Path) -> (&'static str, &'static str, u32) {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "ts" | "mts" | "cts" => ("TS", "TypeScript", 0x6ea8fe),
        "tsx" => ("TSX", "TypeScript JSX", 0x6ea8fe),
        "js" | "mjs" | "cjs" => ("JS", "JavaScript", 0xf0d66f),
        "jsx" => ("JSX", "JavaScript JSX", 0xf0d66f),
        "rs" => ("RS", "Rust", 0xe99a74),
        "json" => ("JSON", "JSON", 0xf0d66f),
        "html" | "htm" => ("HTML", "HTML", 0xe99a74),
        "css" => ("CSS", "CSS", 0x6ea8fe),
        "md" => ("MD", "Markdown", 0xb7b9c2),
        "py" => ("PY", "Python", 0xf0d66f),
        "toml" => ("TOML", "TOML", 0xb7b9c2),
        _ => ("TXT", "Plain text", 0xb7b9c2),
    }
}

pub(crate) fn badge(file: &FileServices) -> impl IntoElement + use<> {
    let (short, name, color) = language(&file.path);
    let running = file
        .services
        .iter()
        .filter(|s| s.state == ServiceState::Running)
        .count();
    let state_color = if file
        .services
        .iter()
        .any(|s| matches!(s.state, ServiceState::Failed(_)))
    {
        0xef7d95
    } else if file
        .services
        .iter()
        .any(|s| s.state == ServiceState::Starting)
    {
        0xf0b56b
    } else if running > 0 {
        0x5ec9a5
    } else {
        0x777b87
    };
    let file = file.clone();
    // A different file gets fresh popup state, so a popup cannot retain a previous file's servers.
    Popover::new(SharedString::from(format!(
        "file-language-services:{}",
        file.path.display()
    )))
    .anchor(Anchor::BottomRight)
    .offset(px(4.))
    .flex_shrink_0()
    .trigger(
        Button::new("language-service-badge")
            .ghost()
            .xsmall()
            .h(px(20.))
            .accessibility_label(format!("{name} language services"))
            .tooltip(format!("{name} · {running} language servers running"))
            .child(
                h_flex()
                    .gap_1()
                    .child(Label::new(short).text_xs().text_color(rgb(color)))
                    .child(div().size(px(6.)).rounded_full().bg(rgb(state_color))),
            ),
    )
    .content(move |_, window, cx| {
        v_flex()
            .id("file-language-services")
            .test_support()
            .w(px(320.).min(window.viewport_size().width - px(24.)))
            .max_h((window.viewport_size().height - px(48.)).max(px(100.)))
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .shadow_lg()
            .child(Label::new(format!("{name} language services")).text_sm())
            .child(
                Label::new(
                    file.path
                        .file_name()
                        .unwrap_or(file.path.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                )
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .truncate(),
            )
            .when(file.services.is_empty(), |view| {
                view.child(
                    Label::new("No language servers running for this file.")
                        .id("no-file-language-services")
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .children(
                file.services
                    .into_iter()
                    .enumerate()
                    .map(|(index, status)| {
                        let service = status.service;
                        let root = status.root;
                        v_flex()
                            .id(("file-language-service", index))
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(Label::new(service.name()).text_sm().flex_1())
                                    .child(
                                        Label::new(status.state.label())
                                            .id(("file-service-state", index))
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground),
                                    )
                                    .child(
                                        Button::new(("file-service-settings", index))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Settings)
                                            .accessibility_label(format!(
                                                "{} settings",
                                                service.name()
                                            ))
                                            .tooltip(format!("{} settings", service.name()))
                                            .on_click(cx.listener(
                                                move |popover, _, window, cx| {
                                                    popover.dismiss(window, cx);
                                                    settings::open_service(
                                                        service,
                                                        Some(root.clone()),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    ),
                            )
                            .when_some(
                                match status.state {
                                    ServiceState::Failed(error) => Some(error),
                                    _ => None,
                                },
                                |row, error| {
                                    row.child(
                                        Label::new(error).text_xs().text_color(cx.theme().danger),
                                    )
                                },
                            )
                    }),
            )
    })
}

#[cfg(test)]
mod tests {
    use super::{FileServices, ServiceState, ServiceStatus, badge};
    use crate::settings::Service;
    use gpui_kit::{
        AppContext, Context, IntoElement, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, Window,
        base::Root,
        component::{h_flex, v_flex},
        px, size,
        test::TestWindowExt,
    };

    struct IndicatorView(Option<FileServices>);
    impl Render for IndicatorView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            v_flex().size_full().justify_end().child(
                h_flex()
                    .h(px(24.))
                    .justify_end()
                    .children(self.0.as_ref().map(badge)),
            )
        }
    }

    #[gpui_kit::test]
    fn language_badge_updates_states_and_opens_each_services_settings(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let file = FileServices {
            path: root.path().join("main.ts"),
            services: vec![
                ServiceStatus {
                    service: Service::TypeScript,
                    root: root.path().into(),
                    state: ServiceState::Running,
                },
                ServiceStatus {
                    service: Service::Eslint,
                    root: root.path().into(),
                    state: ServiceState::Failed("Server exited unexpectedly".into()),
                },
                ServiceStatus {
                    service: Service::Tailwind,
                    root: root.path().into(),
                    state: ServiceState::Starting,
                },
            ],
        };
        let mut view = None;
        let handle = cx.open_window(size(px(480.), px(480.)), |window, cx| {
            let indicator = cx.new(|_| IndicatorView(Some(file)));
            view = Some(indicator.clone());
            Root::new(indicator, window, cx)
        });
        VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
        let view = view.unwrap();
        for (index, service) in [Service::TypeScript, Service::Eslint, Service::Tailwind]
            .into_iter()
            .enumerate()
        {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(
                    window.find("language-service-badge").label(),
                    Some("TypeScript language services")
                );
                window.click("language-service-badge", cx);
                window.render_frame(cx);
                let popup = window.find("file-language-services").bounds();
                assert!(popup.top() >= px(0.));
                assert!(popup.bottom() <= window.find("language-service-badge").bounds().top());
                assert!(popup.right() <= px(480.));
                assert_eq!(
                    window.find(("file-service-state", 0usize)).value(),
                    Some("Running")
                );
                assert_eq!(
                    window.find(("file-service-state", 1usize)).value(),
                    Some("Failed")
                );
                assert_eq!(
                    window.find(("file-service-state", 2usize)).value(),
                    Some("Starting…")
                );
                window.click(("file-service-settings", index), cx);
                window.render_frame(cx);
                assert!(window.try_find("file-language-services").is_none());
                assert_eq!(
                    window.find("service-settings-title").value(),
                    Some(service.name())
                );
                window.click("cancel-settings", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(handle.into(), |_, window, cx| {
            window.click("language-service-badge", cx);
            window.render_frame(cx);
            view.update(cx, |view, cx| {
                view.0.as_mut().unwrap().services[2].state = ServiceState::Running;
                cx.notify();
            });
            window.render_frame(cx);
            assert_eq!(
                window.find(("file-service-state", 2usize)).value(),
                Some("Running")
            );
            view.update(cx, |view, cx| {
                view.0 = Some(FileServices {
                    path: root.path().join("lib.rs"),
                    services: vec![],
                });
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("file-language-services").is_none());
            assert_eq!(
                window.find("language-service-badge").label(),
                Some("Rust language services")
            );
            window.click("language-service-badge", cx);
            window.render_frame(cx);
            assert!(window.find("no-file-language-services").visible());
            assert!(window.try_find(("file-service-settings", 0usize)).is_none());
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-language-services").is_none());
            view.update(cx, |view, cx| {
                view.0 = None;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("language-service-badge").is_none());
        })
        .unwrap();
    }
}
