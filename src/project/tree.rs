mod menu;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use gpui_kit::{
    component::{
        Icon, IconName, h_flex,
        label::Label,
        list::ListItem,
        scroll::{ScrollableElement, Scrollbar, ScrollbarMode},
        tree::{TreeEvent, TreeItem, TreeState, tree},
    },
    prelude::FluentBuilder,
    *,
};

use super::{
    FileSelected,
    colors::TreeColors,
    directory::{ProjectEntry, read_directory},
};

struct Node {
    path: PathBuf,
    item: TreeItem,
    children: Option<Vec<usize>>,
    loading: bool,
    error: Option<String>,
}

pub(super) struct ProjectTree {
    pub(super) directory: PathBuf,
    colors: TreeColors,
    _colors_task: Task<()>,
    state: Entity<TreeState>,
    roots: Vec<usize>,
    nodes: Vec<Node>,
    _subscription: Subscription,
    horizontal_scroll: ScrollHandle,
    pending_expansion: HashSet<PathBuf>,
}

impl EventEmitter<FileSelected> for ProjectTree {}

impl ProjectTree {
    pub(super) fn new(directory: &Path, entries: &[ProjectEntry], cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| TreeState::new(cx));
        let subscription = cx.subscribe(&state, |this, _, event: &TreeEvent, cx| {
            if let TreeEvent::Expanded(id) = event
                && let Ok(index) = id.parse::<usize>()
            {
                this.load_children(index, cx);
            }
        });
        let mut this = Self {
            directory: directory.to_owned(),
            colors: TreeColors::default(),
            _colors_task: cx.spawn({
                let directory = directory.to_owned();
                async move |this, cx| {
                    loop {
                        let directory = directory.clone();
                        let colors = cx
                            .background_executor()
                            .spawn(async move { TreeColors::read(&directory) })
                            .await;
                        if this
                            .update(cx, |this, cx| {
                                if this.colors != colors {
                                    this.colors = colors;
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(2))
                            .await;
                    }
                }
            }),
            state,
            roots: Vec::new(),
            nodes: Vec::new(),
            _subscription: subscription,
            horizontal_scroll: ScrollHandle::new(),
            pending_expansion: HashSet::new(),
        };
        this.roots = this.add_entries(directory, entries);
        this.refresh(cx);
        this
    }

    pub(super) fn expanded_paths(&self) -> HashSet<PathBuf> {
        self.nodes
            .iter()
            .filter(|node| node.item.is_expanded())
            .map(|node| node.path.clone())
            .collect()
    }

    pub(super) fn restore_expanded(&mut self, paths: HashSet<PathBuf>, cx: &mut Context<Self>) {
        self.pending_expansion = paths;
        self.expand_pending(cx);
    }

    fn expand_pending(&mut self, cx: &mut Context<Self>) {
        let indices: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.item.is_folder() && self.pending_expansion.remove(&node.path))
            .map(|(index, _)| index)
            .collect();
        for index in indices {
            self.nodes[index].item = self.nodes[index].item.clone().expanded(true);
            self.load_children(index, cx);
        }
    }

    fn add_entries(&mut self, directory: &Path, entries: &[ProjectEntry]) -> Vec<usize> {
        entries
            .iter()
            .map(|entry| {
                let index = self.nodes.len();
                let mut item =
                    TreeItem::new(index.to_string(), entry.name.to_string_lossy().into_owned());
                if entry.is_directory {
                    // A placeholder keeps unloaded and empty directories expandable.
                    item.children
                        .push(TreeItem::new(format!("{index}-status"), "Loading…").disabled(true));
                }
                self.nodes.push(Node {
                    path: directory.join(&entry.name),
                    item,
                    children: None,
                    loading: false,
                    error: None,
                });
                index
            })
            .collect()
    }

    fn item(&self, index: usize) -> TreeItem {
        let node = &self.nodes[index];
        let mut item = node.item.clone();
        if item.is_folder() {
            item.children = match node
                .children
                .as_ref()
                .filter(|children| !children.is_empty())
            {
                Some(children) => children.iter().map(|&child| self.item(child)).collect(),
                None => vec![
                    TreeItem::new(
                        format!("{index}-status"),
                        node.error.clone().unwrap_or_else(|| {
                            if node.children.is_some() {
                                "Empty folder"
                            } else {
                                "Loading…"
                            }
                            .into()
                        }),
                    )
                    .disabled(true),
                ],
            };
        }
        item
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        let items: Vec<_> = self.roots.iter().map(|&index| self.item(index)).collect();
        self.state.update(cx, |state, cx| {
            let selected = state.selected_item().map(|item| item.id.clone());
            state.set_items(items, cx);
            let index = selected.and_then(|id| state.index_of(&id));
            state.set_selected_index(index, cx);
        });
    }

    fn load_children(&mut self, index: usize, cx: &mut Context<Self>) {
        let node = &mut self.nodes[index];
        if node.loading || node.children.is_some() {
            return;
        }
        node.loading = true;
        node.error = None;
        let path = node.path.clone();
        self.refresh(cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { read_directory(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.nodes[index].loading = false;
                match result {
                    Ok(entries) => {
                        let path = this.nodes[index].path.clone();
                        let children = this.add_entries(&path, &entries);
                        this.nodes[index].children = Some(children);
                    }
                    Err(error) => {
                        this.nodes[index].error = Some(format!(
                            "Cannot read folder: {error}. Collapse and expand to retry."
                        ))
                    }
                }
                this.expand_pending(cx);
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn open_file(&self, id: &str, cx: &mut Context<Self>) -> bool {
        if let Ok(index) = id.parse::<usize>()
            && let Some(node) = self.nodes.get(index)
            && !node.item.is_folder()
        {
            cx.emit(FileSelected(node.path.clone()));
            return true;
        }
        false
    }

    fn confirm(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" || event.keystroke.modifiers.modified() {
            return;
        }
        let selected = self
            .state
            .read(cx)
            .selected_item()
            .map(|item| item.id.clone());
        if selected.is_some_and(|id| self.open_file(&id, cx)) {
            cx.stop_propagation();
        }
    }
}

impl Render for ProjectTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let menu_view = view.clone();
        let decorations: Vec<_> = self
            .nodes
            .iter()
            .map(|node| {
                self.colors.decoration(
                    node.path
                        .strip_prefix(&self.directory)
                        .unwrap_or(&node.path),
                    node.item.is_folder(),
                )
            })
            .collect();
        let style = window.text_style();
        let state = self.state.read(cx);
        let mut width = px(0.);
        let mut index = 0;
        while let Some(entry) = state.entry(index) {
            let label = &entry.item().label;
            let text = window.text_system().layout_line(
                label.clone(),
                style.font_size.to_pixels(window.rem_size()),
                &[style.to_run(label.len())],
                None,
            );
            width = width.max(text.width + px(64. + entry.depth() as f32 * 16.));
            index += 1;
        }
        div()
            .id("project-tree")
            .test_support()
            .relative()
            .size_full()
            .overflow_x_scroll()
            .track_scroll(&self.horizontal_scroll)
            .capture_key_down(cx.listener(Self::confirm))
            .child(
                div().h_full().min_w_full().w(width).flex_shrink_0().child(
                    tree(&self.state, move |index, entry, _, _, _| {
                        let id = entry.item().id.clone();
                        let (icon_color, label_color) = id
                            .parse::<usize>()
                            .ok()
                            .and_then(|index| decorations.get(index))
                            .copied()
                            .unwrap_or_default();
                        let view = view.clone();
                        ListItem::new(index)
                            .h(px(28.))
                            .gap_1()
                            .pr_2()
                            .pl(px(8. + entry.depth() as f32 * 16.))
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(("tree-arrow", index))
                                            .test_support()
                                            .size_4()
                                            .flex_shrink_0()
                                            .child(if entry.is_folder() {
                                                Icon::new(if entry.is_expanded() {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                })
                                                .size_4()
                                                .into_any_element()
                                            } else {
                                                div().into_any_element()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id(("tree-icon", index))
                                            .test_support()
                                            .size_4()
                                            .flex_shrink_0()
                                            .child(
                                                Icon::new(if entry.is_folder() {
                                                    if entry.is_expanded() {
                                                        IconName::FolderOpen
                                                    } else {
                                                        IconName::Folder
                                                    }
                                                } else {
                                                    IconName::File
                                                })
                                                .when_some(icon_color, |icon, color| {
                                                    icon.text_color(color)
                                                })
                                                .size_4(),
                                            ),
                                    )
                                    .child(
                                        Label::new(entry.item().label.clone())
                                            .id(("tree-name", index))
                                            .when_some(label_color, |label, color| {
                                                label.text_color(color)
                                            })
                                            .whitespace_nowrap(),
                                    ),
                            )
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.state.focus_handle(cx).focus(window, cx);
                                    this.open_file(&id, cx);
                                });
                            })
                    })
                    .context_menu(move |_, entry, menu, _, cx| {
                        let Some(tree) = menu_view.upgrade() else {
                            return menu;
                        };
                        tree.update(cx, |this, cx| {
                            let Some(node) = entry
                                .item()
                                .id
                                .parse::<usize>()
                                .ok()
                                .and_then(|index| this.nodes.get(index))
                            else {
                                return menu;
                            };
                            this.context_menu(node.path.clone(), node.item.is_folder(), menu, cx)
                        })
                    }),
                ),
            )
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::horizontal(&self.horizontal_scroll)
                        .id("project-horizontal-scrollbar")
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
            .vertical_scrollbar(self.state.read(cx).scroll_handle())
    }
}

#[cfg(test)]
mod tests;
