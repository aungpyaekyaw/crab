use std::path::{Path, PathBuf};

use gpui_kit::{
    component::{
        IconName, Sizable,
        button::{Button, ButtonVariants},
        tab::{Tab, TabBar},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

mod appearance;
mod diagnostics;
mod document;
pub(crate) mod file;

pub(crate) use appearance::init;

use document::Document;
use file::TextFile;

struct OpenTab {
    document: Entity<Document>,
    _subscription: Subscription,
}

#[derive(Default)]
pub(crate) struct EditorArea {
    tabs: Vec<OpenTab>,
    active: Option<usize>,
    locked_root: Option<PathBuf>,
}

impl EditorArea {
    pub(crate) fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.tabs[index].document.update(cx, |document, cx| {
                document.focus(window, cx);
                document
                    .input
                    .update(cx, |input, cx| input.open_search(replace, cx));
            });
        }
    }

    pub(crate) fn open_file_at(
        &mut self,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_file(path, window, cx)
            && let (Some(index), Some(line)) = (self.active, line)
        {
            let input = self.tabs[index].document.read(cx).input.clone();
            input.update(cx, |input, cx| {
                let last_line = input.value().bytes().filter(|byte| *byte == b'\n').count() as u32;
                input.set_cursor_position(
                    lsp_types::Position::new(line.saturating_sub(1).min(last_line), 0),
                    window,
                    cx,
                );
            });
        }
    }
    pub(crate) fn set_agent_lock(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.locked_root = root;
        for tab in &self.tabs {
            let locked = self
                .locked_root
                .as_ref()
                .is_some_and(|root| tab.document.read(cx).file.path.starts_with(root));
            tab.document
                .update(cx, |document, cx| document.set_agent_readonly(locked, cx));
        }
        cx.notify();
    }
    pub(crate) fn codex_context(&self, cx: &App) -> Result<String, String> {
        let document = self
            .tabs
            .get(self.active.ok_or("Open a file to attach context.")?)
            .ok_or("No active file")?
            .document
            .read(cx);
        let input = document.input.read(cx);
        let selected = input.selected_text().to_string();
        let (kind, text) = if selected.is_empty() {
            ("File", input.value().to_string())
        } else {
            ("Selection", selected)
        };
        if text.len() > 64_000 {
            return Err("Select a smaller section; attachments are limited to 64 KB.".into());
        }
        Ok(format!("{kind}: {}\n{text}", document.file.path.display()))
    }
    pub(crate) fn format_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            if self.locked_root.as_ref().is_some_and(|root| {
                self.tabs[index]
                    .document
                    .read(cx)
                    .file
                    .path
                    .starts_with(root)
            }) {
                return;
            }
            self.tabs[index]
                .document
                .update(cx, |document, cx| document.format(window, cx));
        }
    }
    pub(crate) fn open_file(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let result = path.canonicalize().and_then(|path| {
            if let Some(index) = self
                .tabs
                .iter()
                .position(|tab| tab.document.read(cx).file.path == path)
            {
                return Ok(index);
            }
            let file = TextFile::open(&path)?;
            let document = cx.new(|cx| Document::new(file, window, cx));
            let subscription = cx.observe(&document, |_, _, cx| cx.notify());
            self.tabs.push(OpenTab {
                document,
                _subscription: subscription,
            });
            Ok(self.tabs.len() - 1)
        });
        let opened = result.is_ok();
        match result {
            Ok(index) => {
                let locked = self.locked_root.as_ref().is_some_and(|root| {
                    self.tabs[index]
                        .document
                        .read(cx)
                        .file
                        .path
                        .starts_with(root)
                });
                self.tabs[index]
                    .document
                    .read(cx)
                    .input
                    .clone()
                    .update(cx, |input, cx| input.set_readonly(locked, cx));
                self.select(index, window, cx);
            }
            Err(error) => crate::editor_log::record(
                crate::editor_log::Entry {
                    source: "Open file",
                    path: path.to_path_buf(),
                    message: format!("Could not open {}: {error}", path.display()),
                },
                cx,
            ),
        }
        cx.notify();
        opened
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.active != Some(index) {
            self.save_active(cx);
        }
        self.active = Some(index);
        self.tabs[index]
            .document
            .update(cx, |document, cx| document.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.tabs[index].document.update(cx, |document, cx| {
                document.save(cx);
            });
        }
    }

    pub(crate) fn save_all(&mut self, cx: &mut Context<Self>) -> bool {
        let mut failed = None;
        for (index, tab) in self.tabs.iter().enumerate() {
            if !tab.document.update(cx, |document, cx| document.save(cx)) {
                failed.get_or_insert(index);
            }
        }
        if let Some(index) = failed {
            self.active = Some(index);
            cx.notify();
        }
        failed.is_none()
    }

    pub(crate) fn reload_clean_files(
        &mut self,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for tab in &self.tabs {
            tab.document.update(cx, |document, cx| {
                if document.dirty || !document.file.path.starts_with(root) {
                    return;
                }
                match TextFile::open(&document.file.path) {
                    Ok(file) => {
                        if file.text != document.file.text {
                            document.diagnostic_markers.clear(cx);
                            document.input.update(cx, |input, cx| {
                                input.set_value(file.text.clone(), window, cx)
                            });
                        }
                        document.file = file;
                        document.error = None;
                    }
                    Err(error) => {
                        let message = format!("Could not reload changed file: {error}");
                        document.log_error("Reload", message.clone(), cx);
                        document.error = Some(message);
                    }
                }
                cx.notify();
            });
        }
    }

    pub(crate) fn forget_deleted_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let active = self
            .active
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.document.entity_id());
        self.tabs
            .retain(|tab| tab.document.read(cx).file.path != path);
        self.active = active
            .and_then(|id| {
                self.tabs
                    .iter()
                    .position(|tab| tab.document.entity_id() == id)
            })
            .or_else(|| (!self.tabs.is_empty()).then_some(0));
        cx.notify();
    }

    fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs[index]
            .document
            .update(cx, |document, cx| document.save(cx))
        {
            self.active = Some(index);
            cx.notify();
            return;
        }
        self.tabs.remove(index);
        self.active = self.active.and_then(|active| {
            if self.tabs.is_empty() {
                None
            } else {
                Some(if active > index {
                    active - 1
                } else {
                    active.min(self.tabs.len() - 1)
                })
            }
        });
        if let Some(active) = self.active {
            self.tabs[active]
                .document
                .update(cx, |document, cx| document.focus(window, cx));
        }
        cx.notify();
    }
}

impl Render for EditorArea {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("editor-area")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(!self.tabs.is_empty(), |area| {
                area.child(
                    TabBar::new("file-tabs")
                        .selected_index(self.active.unwrap_or(0))
                        .max_width(px(220.))
                        .menu(true)
                        .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                            let document = tab.document.read(cx);
                            let name = document
                                .file
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy();
                            Tab::new()
                                .label(format!("{name}{}", if document.dirty { " •" } else { "" }))
                                .aria_label(document.file.path.display().to_string())
                                .suffix(
                                    Button::new(("close-tab", index))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .tooltip(format!("Close {name}"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.close(index, window, cx);
                                        })),
                                )
                        }))
                        .on_click(
                            cx.listener(|this, index, window, cx| this.select(*index, window, cx)),
                        ),
                )
            })
            .when_some(self.active, |area, index| {
                area.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.tabs[index].document.clone()),
                )
            })
    }
}

#[cfg(test)]
mod tests;
