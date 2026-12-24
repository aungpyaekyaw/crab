use std::path::{Path, PathBuf};

use gpui_kit::{
    component::{
        IconName, Sizable,
        button::{Button, ButtonVariants},
        menu::PopupMenuItem,
        resizable::{ResizablePanelGroup, resizable_panel},
        tab::{Tab, TabBar},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

mod appearance;
mod changes;
mod diagnostics;
mod document;
pub(crate) mod file;
mod layout;
mod navigation;

pub(crate) use appearance::init;

use crate::git::changes::{ChangeView, CloseDiff, DiffRequested};
use document::Document;
use file::TextFile;
use layout::{PaneLayout, SplitDirection};

pub(crate) struct ReferencesFound(pub Vec<lsp_types::Location>);
impl EventEmitter<ReferencesFound> for EditorArea {}

struct OpenTab {
    pane: usize,
    content: TabContent,
    _subscription: Subscription,
}

enum TabContent {
    File(Entity<Document>),
    Diff(Entity<ChangeView>),
}

impl OpenTab {
    fn document(&self) -> Option<&Entity<Document>> {
        match &self.content {
            TabContent::File(document) => Some(document),
            TabContent::Diff(_) => None,
        }
    }

    fn id(&self) -> EntityId {
        match &self.content {
            TabContent::File(document) => document.entity_id(),
            TabContent::Diff(view) => view.entity_id(),
        }
    }

    fn path(&self, cx: &App) -> Option<PathBuf> {
        match &self.content {
            TabContent::File(document) => Some(document.read(cx).file.path.clone()),
            TabContent::Diff(view) => view.read(cx).path(),
        }
    }
}

#[derive(Default)]
pub(crate) struct EditorArea {
    tabs: Vec<OpenTab>,
    active: Option<usize>,
    locked_root: Option<PathBuf>,
    layout: PaneLayout,
    active_pane: usize,
    next_pane: usize,
}

impl EditorArea {
    pub(crate) fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(document) = self.active_document() {
            document.update(cx, |document, cx| {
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
            let input = self.tabs[index].document().unwrap().read(cx).input.clone();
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
        for document in self.tabs.iter().filter_map(OpenTab::document) {
            let locked = self
                .locked_root
                .as_ref()
                .is_some_and(|root| document.read(cx).file.path.starts_with(root));
            document.update(cx, |document, cx| document.set_agent_readonly(locked, cx));
        }
        cx.notify();
    }
    pub(crate) fn codex_context(&self, cx: &App) -> Result<String, String> {
        let document = self
            .active_document()
            .ok_or("Open a file to attach context.")?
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
    pub(crate) fn show_references(
        &mut self,
        locations: Vec<lsp_types::Location>,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ReferencesFound(locations));
    }

    pub(crate) fn format_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(document) = self.active_document() {
            if self
                .locked_root
                .as_ref()
                .is_some_and(|root| document.read(cx).file.path.starts_with(root))
            {
                return;
            }
            document.update(cx, |document, cx| document.format(window, cx));
        }
    }

    fn active_document(&self) -> Option<&Entity<Document>> {
        self.active.and_then(|index| self.tabs[index].document())
    }

    pub(crate) fn active_path(&self, cx: &App) -> Option<PathBuf> {
        self.active.and_then(|index| self.tabs[index].path(cx))
    }

    pub(crate) fn active_language_services(
        &self,
        cx: &App,
    ) -> Option<crate::language_services::indicator::FileServices> {
        let document = self.active_document()?.read(cx);
        Some(crate::language_services::indicator::FileServices {
            path: document.file.path.clone(),
            services: document.service_statuses(),
        })
    }

    pub(crate) fn open_diff(
        &mut self,
        request: DiffRequested,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_all(cx) {
            return;
        }
        let index = self.tabs.iter().position(|tab| {
            matches!(&tab.content, TabContent::Diff(view) if view.read(cx).matches(&request))
        }).unwrap_or_else(|| self.add_diff(window, cx));
        if let TabContent::Diff(view) = &self.tabs[index].content {
            view.update(cx, |view, cx| view.open(request, cx));
        }
        self.select(index, window, cx);
    }

    pub(crate) fn open_patch(
        &mut self,
        title: &str,
        patch: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_all(cx) {
            return;
        }
        let index = self.tabs.iter().position(|tab| {
            matches!(&tab.content, TabContent::Diff(view) if view.read(cx).is_patch(title))
        }).unwrap_or_else(|| self.add_diff(window, cx));
        if let TabContent::Diff(view) = &self.tabs[index].content {
            view.update(cx, |view, cx| view.open_patch(title, patch, cx));
        }
        self.select(index, window, cx);
    }

    fn add_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let view = cx.new(ChangeView::new);
        let subscription =
            cx.subscribe_in(&view, window, |this, view, _: &CloseDiff, window, cx| {
                if let Some(index) = this
                    .tabs
                    .iter()
                    .position(|tab| tab.id() == view.entity_id())
                {
                    this.close(index, window, cx);
                }
            });
        self.tabs.push(OpenTab {
            pane: self.active_pane,
            content: TabContent::Diff(view),
            _subscription: subscription,
        });
        self.tabs.len() - 1
    }

    pub(crate) fn refresh_diffs(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let TabContent::Diff(view) = &tab.content {
                view.update(cx, |view, cx| view.refresh(cx));
            }
        }
    }

    pub(crate) fn open_file(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let result = path.canonicalize().and_then(|path| {
            if let Some(index) = self.tabs.iter().position(|tab| {
                tab.document()
                    .is_some_and(|document| document.read(cx).file.path == path)
            }) {
                return Ok(index);
            }
            let file = TextFile::open(&path)?;
            let document = cx.new(|cx| Document::new(file, window, cx));
            self.connect_navigation(&document, cx);
            let subscription = cx.observe(&document, |_, _, cx| cx.notify());
            self.tabs.push(OpenTab {
                pane: self.active_pane,
                content: TabContent::File(document),
                _subscription: subscription,
            });
            Ok(self.tabs.len() - 1)
        });
        let opened = result.is_ok();
        match result {
            Ok(index) => {
                let document = self.tabs[index].document().unwrap();
                let locked = self
                    .locked_root
                    .as_ref()
                    .is_some_and(|root| document.read(cx).file.path.starts_with(root));
                document.update(cx, |document, cx| document.set_agent_readonly(locked, cx));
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
        self.active_pane = self.tabs[index].pane;
        self.layout.select(self.active_pane, self.tabs[index].id());
        match &self.tabs[index].content {
            TabContent::File(document) => {
                document.update(cx, |document, cx| document.focus(window, cx))
            }
            TabContent::Diff(view) => {
                window.blur(cx);
                view.update(cx, |view, cx| view.refresh(cx));
            }
        }
        cx.notify();
    }

    pub(crate) fn save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(document) = self.active_document() {
            document.update(cx, |document, cx| {
                document.save(cx);
            });
        }
    }

    pub(crate) fn save_all(&mut self, cx: &mut Context<Self>) -> bool {
        let mut failed = None;
        for (index, tab) in self.tabs.iter().enumerate() {
            if let Some(document) = tab.document()
                && !document.update(cx, |document, cx| document.save(cx))
            {
                failed.get_or_insert(index);
            }
        }
        if let Some(index) = failed {
            self.active = Some(index);
            self.active_pane = self.tabs[index].pane;
            self.layout.select(self.active_pane, self.tabs[index].id());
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
        for document in self.tabs.iter().filter_map(OpenTab::document) {
            document.update(cx, |document, cx| {
                if !document.file.path.starts_with(root) {
                    return;
                }
                document.refresh_change_base(cx);
                if document.dirty {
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
                        document.update_change_markers(cx);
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
            .map(OpenTab::id);
        self.tabs.retain(|tab| {
            tab.document()
                .is_none_or(|document| !document.read(cx).file.path.starts_with(path))
        });
        self.reconcile_panes(active);
        cx.notify();
    }

    fn close_tabs(&mut self, tabs: &[EntityId], window: &mut Window, cx: &mut Context<Self>) {
        for id in tabs.iter().rev() {
            if let Some(index) = self.tabs.iter().position(|tab| tab.id() == *id) {
                let count = self.tabs.len();
                self.close(index, window, cx);
                if self.tabs.len() == count {
                    break;
                }
            }
        }
    }

    fn close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(document) = self.tabs[index].document()
            && !document.update(cx, |document, cx| document.save(cx))
        {
            self.active = Some(index);
            self.active_pane = self.tabs[index].pane;
            self.layout.select(self.active_pane, self.tabs[index].id());
            cx.notify();
            return;
        }
        let active = self.active.and_then(|active| {
            if active != index {
                return Some(self.tabs[active].id());
            }
            let pane = self.tabs[index].pane;
            self.tabs[index + 1..]
                .iter()
                .find(|tab| tab.pane == pane)
                .or_else(|| self.tabs[..index].iter().rev().find(|tab| tab.pane == pane))
                .map(OpenTab::id)
        });
        self.tabs.remove(index);
        self.reconcile_panes(active);
        if let Some(active) = self.active {
            self.select(active, window, cx);
        }
        cx.notify();
    }

    fn reconcile_panes(&mut self, active: Option<EntityId>) {
        self.layout = std::mem::take(&mut self.layout)
            .retain(&self.tabs)
            .unwrap_or_default();
        self.active = active
            .and_then(|id| self.tabs.iter().position(|tab| tab.id() == id))
            .or_else(|| {
                self.tabs
                    .iter()
                    .position(|tab| tab.pane == self.active_pane)
            })
            .or_else(|| (!self.tabs.is_empty()).then_some(0));
        self.active_pane = self.active.map_or(0, |index| self.tabs[index].pane);
        if let Some(index) = self.active {
            self.layout.select(self.active_pane, self.tabs[index].id());
        }
    }

    fn split_tab(
        &mut self,
        id: EntityId,
        direction: SplitDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) else {
            return;
        };
        let source = self.tabs[index].pane;
        self.next_pane += 1;
        let target = self.next_pane;
        self.tabs[index].pane = target;
        let remaining = self
            .tabs
            .iter()
            .find(|tab| tab.pane == source)
            .map(OpenTab::id);
        self.layout.split(source, target, id, remaining, direction);
        self.select(index, window, cx);
    }

    fn render_layout(&self, layout: &PaneLayout, cx: &mut Context<Self>) -> AnyElement {
        match layout {
            PaneLayout::Pane { id, active } => self.render_pane(*id, *active, cx),
            PaneLayout::Split { id, axis, children } => {
                ResizablePanelGroup::new(("editor-split", *id))
                    .axis(*axis)
                    .children(children.iter().map(|child| {
                        resizable_panel()
                            .size_range(px(100.)..Pixels::MAX)
                            .child(self.render_layout(child, cx))
                    }))
                    .into_any_element()
            }
        }
    }

    fn render_pane(
        &self,
        pane: usize,
        active: Option<EntityId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editor = cx.entity().downgrade();
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.pane == pane)
            .collect();
        let selected = tabs.iter().position(|(_, tab)| Some(tab.id()) == active);
        v_flex()
            .id(("editor-pane", pane))
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .capture_any_mouse_down(
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if event.button != MouseButton::Left || this.active_pane == pane {
                        return;
                    }
                    this.save_active(cx);
                    this.active_pane = pane;
                    this.active =
                        active.and_then(|id| this.tabs.iter().position(|tab| tab.id() == id));
                    if this.active.is_none() {
                        window.blur(cx);
                    }
                    cx.notify();
                }),
            )
            .when(!tabs.is_empty(), |area| {
                area.child(
                    TabBar::new("file-tabs")
                        .selected_index(selected.unwrap_or(0))
                        .max_width(px(220.))
                        .menu(true)
                        .context_menu(move |index, mut menu, _, cx| {
                            let Some(area) = editor.upgrade() else {
                                return menu;
                            };
                            let tabs: Vec<_> = area
                                .read(cx)
                                .tabs
                                .iter()
                                .filter(|tab| tab.pane == pane)
                                .map(OpenTab::id)
                                .collect();
                            let Some(&clicked) = tabs.get(index) else {
                                return menu;
                            };
                            for (label, targets) in [
                                ("Close All", tabs.clone()),
                                (
                                    "Close Other Tabs",
                                    tabs.iter()
                                        .enumerate()
                                        .filter(|(other, _)| *other != index)
                                        .map(|(_, id)| *id)
                                        .collect(),
                                ),
                                ("Close Tabs to the Left", tabs[..index].to_vec()),
                                ("Close Tabs to the Right", tabs[index + 1..].to_vec()),
                            ] {
                                let editor = editor.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .disabled(targets.is_empty())
                                        .on_click(move |_, window, cx| {
                                            let _ = editor.update(cx, |this, cx| {
                                                this.close_tabs(&targets, window, cx);
                                            });
                                        }),
                                );
                            }
                            menu = menu.separator();
                            for (label, direction) in [
                                ("Split Right", SplitDirection::Right),
                                ("Split Left", SplitDirection::Left),
                                ("Split Top", SplitDirection::Top),
                                ("Split Bottom", SplitDirection::Bottom),
                            ] {
                                let editor = editor.clone();
                                menu = menu.item(PopupMenuItem::new(label).on_click(
                                    move |_, window, cx| {
                                        let _ = editor.update(cx, |this, cx| {
                                            this.split_tab(clicked, direction, window, cx);
                                        });
                                    },
                                ));
                            }
                            menu
                        })
                        .children(tabs.iter().map(|(index, tab)| {
                            let index = *index;
                            let (name, label) = match &tab.content {
                                TabContent::File(document) => {
                                    let document = document.read(cx);
                                    let name = document
                                        .file
                                        .path
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy();
                                    (
                                        format!("{name}{}", if document.dirty { " •" } else { "" }),
                                        document.file.path.display().to_string(),
                                    )
                                }
                                TabContent::Diff(view) => {
                                    let view = view.read(cx);
                                    (view.tab_title(), view.title())
                                }
                            };
                            Tab::new().label(name.clone()).aria_label(label).suffix(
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
                        .on_click(cx.listener(move |this, index: &usize, window, cx| {
                            if let Some(index) = this
                                .tabs
                                .iter()
                                .enumerate()
                                .filter(|(_, tab)| tab.pane == pane)
                                .nth(*index)
                                .map(|(index, _)| index)
                            {
                                this.select(index, window, cx);
                            }
                        })),
                )
            })
            .when_some(selected, |area, selected| {
                area.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(match &tabs[selected].1.content {
                            TabContent::File(document) => document.clone().into_any_element(),
                            TabContent::Diff(view) => view.clone().into_any_element(),
                        }),
                )
            })
            .into_any_element()
    }
}

impl Render for EditorArea {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("editor-area")
            .test_support()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .child(self.render_layout(&self.layout, cx))
    }
}

#[cfg(test)]
mod tests;
