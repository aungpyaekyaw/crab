use gpui_kit::{
    component::{
        ActiveTheme,
        input::{Editor, EditorState, GutterStyle, InputEvent},
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::file::TextFile;
use crate::{
    language_services::{self, DocumentServices, Provider},
    settings::Settings,
};
use std::{rc::Rc, sync::Arc, time::Duration};

pub(super) struct Document {
    pub(super) file: TextFile,
    pub(super) input: Entity<EditorState>,
    pub(super) dirty: bool,
    pub(super) error: Option<String>,
    _subscription: Subscription,
    _settings: Subscription,
    services: Option<Arc<DocumentServices>>,
    service_status: String,
    _service_poll: Option<Task<()>>,
    _format: Option<Task<()>>,
    format_error: Option<String>,
}

impl Document {
    pub(super) fn set_agent_readonly(&mut self, locked: bool, cx: &mut Context<Self>) {
        if locked {
            self._format = None;
        }
        self.input.update(cx, |input, cx| {
            input.set_readonly(locked, cx);
            if locked {
                input.dismiss_lsp_overlays(cx);
            }
        });
    }

    pub(super) fn new(file: TextFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(super::appearance::language(&file.path))
                .default_value(file.text.clone())
                .line_number(true)
        });
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.dirty = this.input.read(cx).value().as_ref() != this.file.text;
                if let Some(services) = &this.services {
                    services.update(&this.input.read(cx).value(), false);
                }
                cx.notify();
            }
            InputEvent::Blur => {
                this.save(cx);
            }
            _ => {}
        });
        let settings = cx.observe_global_in::<Settings>(window, |this, window, cx| {
            this.connect_services(window, cx)
        });
        let mut document = Self {
            file,
            input,
            dirty: false,
            error: None,
            _subscription: subscription,
            _settings: settings,
            services: None,
            service_status: String::new(),
            _service_poll: None,
            _format: None,
            format_error: None,
        };
        document.connect_services(window, cx);
        document
    }

    fn connect_services(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._service_poll = None;
        self._format = None;
        self.services = None;
        self.service_status.clear();
        self.input.update(cx, |input, cx| {
            *input.lsp_mut() = Default::default();
            input.dismiss_lsp_overlays(cx);
            if let Some(diagnostics) = input.diagnostics_mut() {
                diagnostics.clear();
            }
        });
        let Some(services) =
            DocumentServices::new(&self.file.path, &self.input.read(cx).value(), cx)
        else {
            return;
        };
        let provider = Rc::new(Provider(services.clone()));
        self.input.update(cx, |input, _| {
            input.lsp_mut().completion_provider = Some(provider.clone());
            input.lsp_mut().hover_provider = Some(provider);
        });
        self.services = Some(services.clone());
        self._service_poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(text) = this.update(cx, |this, cx| this.input.read(cx).value().to_string())
                else {
                    break;
                };
                services.update(&text, false);
                let poll = services.clone();
                let (text, diagnostics, status) = cx
                    .background_executor()
                    .spawn(async move { poll.poll().await })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        this.service_status = status;
                        if this.input.read(cx).value().as_ref() == text {
                            this.input.update(cx, |input, cx| {
                                if let Some(set) = input.diagnostics_mut() {
                                    set.clear();
                                    for diagnostic in diagnostics {
                                        if let Ok(range) =
                                            language_services::editor_range(&text, diagnostic.range)
                                        {
                                            set.push(
                                                gpui_kit::component::highlighter::Diagnostic::new(
                                                    range.start..range.end,
                                                    diagnostic.message,
                                                )
                                                .with_source(diagnostic.source.unwrap_or_default())
                                                .with_severity(diagnostic.severity.unwrap_or(
                                                    lsp_types::DiagnosticSeverity::INFORMATION,
                                                )),
                                            );
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
            }
        }));
        cx.notify();
    }

    pub(super) fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = cx.try_global::<Settings>() else {
            return;
        };
        let config = settings.config.clone();
        let path = self.file.path.clone();
        let before = self.input.read(cx).value().to_string();
        let source = before.clone();
        self.format_error = None;
        self._format = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { language_services::format(path, source, config).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.apply_format(&before, result, window, cx);
            });
        }));
    }

    pub(super) fn apply_format(
        &mut self,
        before: &str,
        result: anyhow::Result<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(formatted) if self.input.read(cx).value().as_ref() == before => {
                self.input
                    .update(cx, |input, cx| input.replace_all(formatted, window, cx));
                self.dirty = self.input.read(cx).value().as_ref() != self.file.text;
            }
            Ok(_) => {
                self.format_error =
                    Some("The document changed while formatting. Run Format Document again.".into())
            }
            Err(error) => self.format_error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.input.read(cx).value();
        match self.file.save(&text) {
            Ok(()) => {
                if let Some(services) = &self.services {
                    services.update(&text, true);
                }
                self.dirty = false;
                self.error = None;
            }
            Err(error) => {
                self.dirty = true;
                self.error = Some(format!(
                    "Could not save {}: {error}",
                    self.file.path.display()
                ));
            }
        }
        cx.notify();
        self.error.is_none()
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .min_h_0()
            .when_some(self.format_error.as_ref(), |view, error| {
                view.child(
                    Label::new(error.clone())
                        .id("format-error")
                        .p_2()
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when_some(self.error.as_ref(), |view, error| {
                view.child(
                    Label::new(error.clone())
                        .id("save-error")
                        .p_2()
                        .text_color(cx.theme().danger),
                )
            })
            .child(
                Editor::new(&self.input)
                    .aria_label("File contents")
                    .font_family("JetBrains Mono")
                    .text_size(px(14.))
                    .line_height(relative(1.2))
                    .text_color(rgb(0xbcbec4))
                    .gutter_style(
                        GutterStyle::default()
                            .with_line_number_color(rgb(0x4b5059).into())
                            .with_active_line_number_color(rgb(0xa1a3ab).into()),
                    )
                    .bordered(false)
                    .flex_1()
                    .min_h_0(),
            )
            .when(!self.service_status.is_empty(), |view| {
                view.child(
                    Label::new(self.service_status.clone())
                        .id("language-service-status")
                        .p_1()
                        .text_xs()
                        .truncate()
                        .text_color(cx.theme().muted_foreground),
                )
            })
    }
}
