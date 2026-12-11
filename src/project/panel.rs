use std::path::{Path, PathBuf};

use gpui_kit::{
    component::{
        ActiveTheme, WindowExt, label::Label, menu::ContextMenuExt, notification::Notification,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::directory::{ProjectEntry, read_directory};
use super::tree::ProjectTree;
use super::{ProjectOperation, ProjectOperationFinished, ProjectOperationRequested};

pub(crate) struct FileSelected(pub PathBuf);
pub(crate) struct DirectoryOpened(pub PathBuf);

#[derive(Default)]
pub(crate) struct ProjectPanel {
    directory: Option<PathBuf>,
    entries: Vec<ProjectEntry>,
    error: Option<String>,
    loading: bool,
    tree: Option<Entity<ProjectTree>>,
    _tree_subscriptions: Vec<Subscription>,
    busy: bool,
}

impl EventEmitter<FileSelected> for ProjectPanel {}
impl EventEmitter<DirectoryOpened> for ProjectPanel {}
impl EventEmitter<ProjectOperationRequested> for ProjectPanel {}
impl EventEmitter<ProjectOperationFinished> for ProjectPanel {}

impl ProjectPanel {
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn run(
        &mut self,
        request: ProjectOperationRequested,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.loading || self.directory.as_ref() != Some(&request.root) {
            return;
        }
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let work = request.clone();
            let (result, entries) = cx
                .background_executor()
                .spawn(async move { (work.run(), read_directory(&work.root)) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let deleted = match &request.operation {
                    ProjectOperation::Delete(path) if result.is_ok() => path
                        .parent()
                        .and_then(|parent| parent.canonicalize().ok())
                        .zip(path.file_name())
                        .map(|(parent, name)| parent.join(name)),
                    _ => None,
                };
                let created = match result {
                    Ok(created) => created,
                    Err(error) => {
                        window.push_notification(Notification::error(error.to_string()), cx);
                        None
                    }
                };
                match entries {
                    Ok(entries) => {
                        this.set_entries(request.root.clone(), entries, cx);
                        this.error = None;
                    }
                    Err(error) => this.error = Some(format!("Could not refresh project: {error}")),
                }
                cx.emit(ProjectOperationFinished {
                    root: request.root.canonicalize().unwrap_or(request.root),
                    deleted,
                    created,
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn set_entries(
        &mut self,
        directory: PathBuf,
        entries: Vec<ProjectEntry>,
        cx: &mut Context<Self>,
    ) {
        let expanded = self
            .tree
            .as_ref()
            .filter(|_| self.directory.as_ref() == Some(&directory))
            .map(|tree| tree.read(cx).expanded_paths())
            .unwrap_or_default();
        let tree = cx.new(|cx| {
            let mut tree = ProjectTree::new(&directory, &entries, cx);
            tree.restore_expanded(expanded, cx);
            tree
        });
        self._tree_subscriptions = vec![
            cx.subscribe(&tree, |_, _, event: &FileSelected, cx| {
                cx.emit(FileSelected(event.0.clone()))
            }),
            cx.subscribe(&tree, |_, _, event: &ProjectOperationRequested, cx| {
                cx.emit(event.clone())
            }),
        ];
        self.tree = Some(tree);
        self.directory = Some(directory);
        self.entries = entries;
    }

    pub(crate) fn refresh_after_merge(&mut self, root: &Path, cx: &mut Context<Self>) {
        let Some(directory) = self.directory.clone() else {
            return;
        };
        if !directory
            .canonicalize()
            .is_ok_and(|path| path.starts_with(root))
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            let path = directory.clone();
            let result = cx
                .background_executor()
                .spawn(async move { read_directory(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.directory.as_ref() != Some(&directory) {
                    return;
                }
                match result {
                    Ok(entries) => {
                        this.set_entries(directory, entries, cx);
                        this.error = None;
                    }
                    Err(error) => this.error = Some(format!("Could not refresh project: {error}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_directory(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Directory".into()),
        });
        self.load_directory(
            async move {
                picker
                    .await
                    .map_err(|err| err.to_string())?
                    .map(|paths| paths.and_then(|paths| paths.into_iter().next()))
                    .map_err(|err| err.to_string())
            },
            cx,
        );
    }

    pub(crate) fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.loading && !self.busy {
            self.load_directory(async move { Ok(Some(path)) }, cx);
        }
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn load_directory(
        &mut self,
        selection: impl Future<Output = Result<Option<PathBuf>, String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.loading = true;
        self.error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = async {
                let Some(path) = selection.await? else {
                    return Ok(None);
                };
                cx.background_executor()
                    .spawn(async move {
                        read_directory(&path)
                            .map(|entries| Some((path.clone(), entries)))
                            .map_err(|err| format!("Could not open {}: {err}", path.display()))
                    })
                    .await
            }
            .await;

            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(Some((directory, entries))) => {
                        cx.emit(DirectoryOpened(directory.clone()));
                        this.set_entries(directory, entries, cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ProjectPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = v_flex()
            .min_w_0()
            .gap_2()
            .child(Label::new("Project"))
            .when_some(self.directory.as_ref(), |header, path| {
                header.child(Label::new(path.display().to_string()).truncate())
            })
            .when(self.busy, |header| {
                header.child(Label::new("Updating project files…"))
            })
            .when(self.loading, |header| {
                header.child(Label::new("Opening directory…"))
            })
            .when_some(self.error.as_ref(), |header, error| {
                header.child(Label::new(error.clone()).text_color(cx.theme().danger))
            })
            .when(self.directory.is_none() && !self.loading, |header| {
                header.child(Label::new("Use File → Open Directory…").text_sm())
            })
            .when(
                self.directory.is_some() && self.entries.is_empty(),
                |header| header.child(Label::new("This directory is empty.").text_sm()),
            );
        v_flex()
            .id("project-panel")
            .test_support()
            .h_full()
            .w_full()
            .flex_shrink_0()
            .bg(cx.theme().tokens.sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .id("project-header")
                    .test_support()
                    .child(header.p_3())
                    .context_menu({
                        let tree = self.tree.clone();
                        move |menu, _, cx| {
                            if let Some(tree) = &tree {
                                tree.update(cx, |tree, cx| {
                                    tree.context_menu(tree.directory.clone(), true, menu, cx)
                                })
                            } else {
                                menu
                            }
                        }
                    }),
            )
            .when_some(self.tree.as_ref(), |panel, tree| {
                panel.child(div().flex_1().min_h_0().child(tree.clone()))
            })
    }
}

#[cfg(test)]
mod tests;
