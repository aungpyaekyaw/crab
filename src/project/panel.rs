use std::path::PathBuf;

use gpui_kit::{
    component::{
        ActiveTheme, IconName,
        label::Label,
        sidebar::{Sidebar, SidebarMenuItem},
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::directory::{ProjectEntry, read_directory};

pub(crate) struct FileSelected(pub PathBuf);

#[derive(Default)]
pub(crate) struct ProjectPanel {
    directory: Option<PathBuf>,
    entries: Vec<ProjectEntry>,
    error: Option<String>,
    loading: bool,
}

impl EventEmitter<FileSelected> for ProjectPanel {}

impl ProjectPanel {
    pub(crate) fn open_directory(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Directory".into()),
        });
        self.loading = true;
        self.error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = async {
                let paths = picker
                    .await
                    .map_err(|err| err.to_string())?
                    .map_err(|err| err.to_string())?;
                let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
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
                        this.directory = Some(directory);
                        this.entries = entries;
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
        div()
            .id("project-panel")
            .test_support()
            .h_full()
            .w(px(240.))
            .flex_shrink_0()
            .child(
                Sidebar::new("project-sidebar")
                    .w_full()
                    .collapsible(false)
                    .header(header)
                    // shortcut: list immediate entries only; add a tree when folder navigation is needed.
                    .children(self.entries.iter().map(|entry| {
                        SidebarMenuItem::new(entry.name.to_string_lossy().into_owned())
                            .icon(if entry.is_directory {
                                IconName::Folder
                            } else {
                                IconName::File
                            })
                            .when_some(
                                self.directory.as_ref().filter(|_| !entry.is_directory),
                                |item, directory| {
                                    let path = directory.join(&entry.name);
                                    item.on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(FileSelected(path.clone()))
                                    }))
                                },
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests;
