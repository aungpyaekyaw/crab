use super::{Document, EditorArea};
use gpui_kit::{component::input::RopeExt, *};
use lsp_types::ShowDocumentParams;
use std::rc::Rc;

impl EditorArea {
    pub(super) fn connect_navigation(&self, document: &Entity<Document>, cx: &mut Context<Self>) {
        let editor = cx.weak_entity();
        let editor_for_refs = editor.clone();
        let source = document.downgrade();
        document.read(cx).input.clone().update(cx, |input, _| {
            input.lsp_mut().show_references = Some(Rc::new(move |locations, _, cx| {
                let _ = editor_for_refs.update(cx, |editor, cx| {
                    editor.show_references(locations, cx);
                });
            }));
            input.lsp_mut().show_document = Some(Rc::new(move |params, window, cx| {
                let params = params.clone();
                let editor = editor.clone();
                let source = source.clone();
                // The source input is borrowed by GPUI's definition action. Defer to
                // allow same-file jumps and save-on-blur without reentrant updates.
                window.defer(cx, move |window, cx| {
                    let _ = editor.update(cx, |editor, cx| {
                        if editor
                            .active_document()
                            .is_some_and(|document| document.downgrade() == source)
                        {
                            editor.show_definition(&params, window, cx);
                        }
                    });
                });
                // Never fall back to interpreting another file's range in this input.
                true
            }));
        });
    }

    fn show_definition(
        &mut self,
        params: &ShowDocumentParams,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> anyhow::Result<()> {
            let uri = url::Url::parse(params.uri.as_str())?;
            let path = uri.to_file_path().map_err(|_| {
                anyhow::anyhow!("Unsupported definition URI: {}", params.uri.as_str())
            })?;
            if !self.open_file(&path, window, cx) {
                return Ok(()); // open_file has already reported the error.
            }
            if let Some(range) = params.selection {
                let input = self.active_document().unwrap().read(cx).input.clone();
                input.update(cx, |input, cx| -> anyhow::Result<()> {
                    let range = crate::language_services::editor_range(&input.value(), range)?;
                    let start = input.text().position_to_offset(&range.start);
                    let end = input.text().position_to_offset(&range.end);
                    input.set_cursor_position(range.start, window, cx);
                    input.set_selected_range(start..end, cx);
                    Ok(())
                })?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            crate::editor_log::record(
                crate::editor_log::Entry {
                    source: "Go to Definition",
                    path: self.active_path(cx).unwrap_or_default(),
                    message: format!("Could not open definition: {error:#}"),
                },
                cx,
            );
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
