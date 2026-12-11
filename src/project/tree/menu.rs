use super::*;
use crate::project::operations::{ProjectOperation, ProjectOperationRequested, new_file_path};
use gpui_kit::component::{
    ActiveTheme, WindowExt,
    dialog::DialogButtonProps,
    input::{Input, InputState},
    menu::{PopupMenu, PopupMenuItem},
};
use std::{cell::RefCell, rc::Rc};

pub(super) const REVEAL_LABEL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(target_os = "windows") {
    "Reveal in Explorer"
} else {
    "Reveal in File Manager"
};

impl EventEmitter<ProjectOperationRequested> for ProjectTree {}

impl ProjectTree {
    pub(in crate::project) fn context_menu(
        &self,
        path: PathBuf,
        folder: bool,
        mut menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        let tree = cx.entity().downgrade();
        if folder {
            let new_tree = tree.clone();
            let directory = path.clone();
            menu = menu.item(
                PopupMenuItem::new("New File…").on_click(move |_, window, cx| {
                    let _ = new_tree
                        .update(cx, |this, cx| this.new_file(directory.clone(), window, cx));
                }),
            );
            let paste_tree = tree.clone();
            let directory = path.clone();
            let sources: Vec<_> = cx
                .read_from_clipboard()
                .into_iter()
                .flat_map(|item| item.entries)
                .filter_map(|entry| match entry {
                    ClipboardEntry::ExternalPaths(paths) => Some(paths.0),
                    _ => None,
                })
                .flatten()
                .collect();
            menu = menu.item(
                PopupMenuItem::new("Paste")
                    .disabled(sources.is_empty())
                    .on_click(move |_, _, cx| {
                        let _ = paste_tree.update(cx, |this, cx| {
                            this.request(
                                ProjectOperation::Paste {
                                    directory: directory.clone(),
                                    sources: sources.clone(),
                                },
                                cx,
                            );
                        });
                    }),
            );
        }
        let delete_path = path.clone();
        menu = menu.item(
            PopupMenuItem::new("Delete")
                .disabled(path == self.directory)
                .on_click(move |_, window, cx| {
                    let _ = tree.update(cx, |this, cx| {
                        this.confirm_delete(delete_path.clone(), window, cx)
                    });
                }),
        );
        menu.item(PopupMenuItem::new(REVEAL_LABEL).on_click(move |_, _, cx| cx.reveal_path(&path)))
    }

    fn request(&self, operation: ProjectOperation, cx: &mut Context<Self>) {
        cx.emit(ProjectOperationRequested {
            root: self.directory.clone(),
            operation,
        });
    }

    fn new_file(&self, directory: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filename"));
        let focus = input.clone();
        let tree = cx.entity().downgrade();
        let error = Rc::new(RefCell::new(None::<String>));
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let submit_input = input.clone();
            let directory = directory.clone();
            let tree = tree.clone();
            let submit_error = error.clone();
            dialog
                .title("New File")
                .confirm()
                .width(px(360.))
                .button_props(DialogButtonProps::default().ok_text("Create"))
                .child(Input::new(&input).aria_label("Filename"))
                .when_some(error.borrow().as_ref(), |dialog, error| {
                    dialog.child(
                        Label::new(error.clone())
                            .id("new-file-error")
                            .text_color(cx.theme().danger),
                    )
                })
                .on_ok(move |_, window, cx| {
                    let name = submit_input.read(cx).value().to_string();
                    if let Err(error) = new_file_path(&directory, &name) {
                        *submit_error.borrow_mut() = Some(error.to_string());
                        window.refresh();
                        return false;
                    }
                    let _ = tree.update(cx, |this, cx| {
                        this.request(
                            ProjectOperation::NewFile {
                                directory: directory.clone(),
                                name,
                            },
                            cx,
                        )
                    });
                    true
                })
        });
        window.defer(cx, move |window, cx| {
            focus.focus_handle(cx).focus(window, cx)
        });
    }

    fn confirm_delete(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let tree = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let tree = tree.clone();
            let path = path.clone();
            dialog
                .title("Delete from disk?")
                .description(format!(
                    "Permanently delete {} and all its contents? This cannot be undone.",
                    path.display()
                ))
                .confirm()
                .button_props(DialogButtonProps::default().ok_text("Delete"))
                .on_ok(move |_, _, cx| {
                    let _ = tree.update(cx, |this, cx| {
                        this.request(ProjectOperation::Delete(path.clone()), cx)
                    });
                    true
                })
        });
    }
}
