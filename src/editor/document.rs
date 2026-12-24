use gpui_kit::{
    component::{
        input::{
            Copy, Cut, Editor, EditorState, FindReferences, GoToDefinition,
            GutterDecorationCollection, GutterStyle, InputEvent, OverviewRulerDecorationCollection,
            Paste, ToggleCodeActions,
        },
        native_menu::NativeMenu,
        v_flex,
    },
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
    pub(super) diagnostic_markers: OverviewRulerDecorationCollection,
    pub(super) change_markers: GutterDecorationCollection,
    pub(super) change_overview_markers: OverviewRulerDecorationCollection,
    pub(super) change_base: Option<String>,
    pub(super) change_previews:
        std::collections::HashMap<std::ops::Range<usize>, Rc<super::changes::ChangePreview>>,
    pub(super) change_preview_revision: usize,
    pub(super) _change_base_task: Option<Task<()>>,
    _subscription: Subscription,
    _settings: Subscription,
    services: Option<Arc<DocumentServices>>,
    _service_poll: Option<Task<()>>,
    _format: Option<Task<()>>,
}

impl Document {
    pub(super) fn service_statuses(&self) -> Vec<language_services::indicator::ServiceStatus> {
        self.services
            .as_ref()
            .map(|services| services.statuses())
            .unwrap_or_default()
    }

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
                .searchable(true)
                .language(super::appearance::language(&file.path))
                .default_value(file.text.clone())
                .line_number(true)
        });
        let diagnostic_markers = input.update(cx, |input, cx| {
            input.create_overview_ruler_decorations_collection(Vec::new(), cx)
        });
        let change_markers = input.update(cx, |input, cx| {
            input.create_gutter_decorations_collection(Vec::new(), cx)
        });
        let change_overview_markers = input.update(cx, |input, cx| {
            input.create_overview_ruler_decorations_collection(Vec::new(), cx)
        });
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.diagnostic_markers.clear(cx);
                this.update_change_markers(cx);
                this.dirty = this.input.read(cx).value().as_ref() != this.file.text;
                if let Some(services) = &this.services {
                    services.update(&this.input.read(cx).value(), false);
                }
                cx.notify();
            }
            InputEvent::Focus => this.refresh_change_base(cx),
            InputEvent::Blur => {
                this.save(cx);
            }
            _ => {}
        });
        let settings = cx.observe_global_in::<Settings>(window, |this, window, cx| {
            this.connect_services(window, cx)
        });
        input.update(cx, |input, _| {
            input.on_context_menu(Rc::new(|_menu, capabilities, position, window, cx| {
                let mut menu = NativeMenu::new();
                if capabilities.is_editable() && capabilities.has_selection() {
                    menu = menu.menu("Cut", Box::new(Cut));
                }
                if capabilities.is_copyable() {
                    menu = menu.menu("Copy", Box::new(Copy));
                }
                if capabilities.is_editable() {
                    menu = menu.menu("Paste", Box::new(Paste));
                }
                if capabilities.has_definition() || capabilities.has_find_references() {
                    menu = menu.separator();
                }
                if capabilities.has_definition() {
                    menu = menu.menu("Go to Definition", Box::new(GoToDefinition));
                }
                if capabilities.has_find_references() {
                    menu = menu.menu("Find References", Box::new(FindReferences));
                }
                if capabilities.has_code_actions() {
                    menu = menu.separator();
                    menu = menu.menu("Code Actions…", Box::new(ToggleCodeActions));
                }
                menu.show(position, window, cx);
            }));
        });
        let mut document = Self {
            file,
            input,
            dirty: false,
            error: None,
            diagnostic_markers,
            change_markers,
            change_overview_markers,
            change_base: None,
            change_previews: Default::default(),
            change_preview_revision: 0,
            _change_base_task: None,
            _subscription: subscription,
            _settings: settings,
            services: None,
            _service_poll: None,
            _format: None,
        };
        document.connect_services(window, cx);
        document.refresh_change_base(cx);
        document
    }

    fn connect_services(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._service_poll = None;
        self._format = None;
        self.services = None;
        self.diagnostic_markers.clear(cx);
        self.input.update(cx, |input, cx| {
            let show_document = input.lsp_mut().show_document.take();
            *input.lsp_mut() = Default::default();
            input.lsp_mut().show_document = show_document;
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
            input.lsp_mut().code_action_providers = vec![provider.clone()];
            input.lsp_mut().definition_provider = Some(provider.clone());
            input.lsp_mut().references_provider = Some(provider.clone());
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
                let (text, diagnostics, errors) = cx
                    .background_executor()
                    .spawn(async move { poll.poll().await })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        for error in errors {
                            crate::editor_log::record(error, cx);
                        }
                        if this.input.read(cx).value().as_ref() == text {
                            this.apply_diagnostics(&text, diagnostics, cx);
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
                self.log_error(
                    "Prettier",
                    "The document changed while formatting. Run Format Document again.".into(),
                    cx,
                );
            }
            Err(error) => self.log_error("Prettier", format!("{error:#}"), cx),
        }
        cx.notify();
    }

    pub(super) fn log_error(&self, source: &'static str, message: String, cx: &mut App) {
        crate::editor_log::record(
            crate::editor_log::Entry {
                source,
                path: self.file.path.clone(),
                message,
            },
            cx,
        );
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
                self.update_change_markers(cx);
                self.refresh_change_base(cx);
            }
            Err(error) => {
                self.dirty = true;
                let message = format!("Could not save {}: {error}", self.file.path.display());
                self.log_error("Save", message.clone(), cx);
                self.error = Some(message);
            }
        }
        cx.notify();
        self.error.is_none()
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .relative()
            .size_full()
            .min_h_0()
            .child(
                Editor::new(&self.input)
                    .readonly(self.input.read(cx).is_readonly())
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
            .child(super::diagnostics::empty_squiggles(self.input.clone()))
            .child(super::changes::hover_targets(self))
    }
}
