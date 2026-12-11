use super::{DocumentServices, Provider, Service, editor_range, providers::server_position};
use anyhow::{Result, ensure};
use gpui_kit::{
    App, AppContext, Entity, SharedString, Task, Window,
    component::input::{CodeActionProvider, EditorState},
};
use lsp_types::{CodeAction, CodeActionOrCommand, DocumentChanges, TextEdit, WorkspaceEdit};
use serde_json::json;
use std::{ops::Range, sync::Arc};

impl CodeActionProvider for Provider {
    fn id(&self) -> SharedString {
        "typescript-imports".into()
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<CodeAction>>> {
        if !state.read(cx).is_editable() {
            return Task::ready(Ok(vec![]));
        }
        let text = state.read(cx).value().to_string();
        self.0.update(&text, false);
        let document = self.0.clone();
        cx.background_executor().spawn(async move {
            let (snapshot, clients) = document.sync().await;
            if snapshot.text != text {
                return Ok(vec![]);
            }
            let Some((_, client)) = clients
                .into_iter()
                .find(|(kind, _)| *kind == Service::TypeScript)
            else {
                return Ok(vec![]);
            };
            let _ = client
                .pull_diagnostics(&document.uri, snapshot.version)
                .await;
            let requested_range = lsp_types::Range::new(
                server_position(&text, range.start),
                server_position(&text, range.end),
            );
            let diagnostics = client
                .diagnostics(&document.uri)
                .filter(|value| {
                    value["version"]
                        .as_i64()
                        .is_none_or(|version| version == i64::from(snapshot.version))
                })
                .and_then(|value| {
                    serde_json::from_value::<Vec<lsp_types::Diagnostic>>(
                        value["diagnostics"].clone(),
                    )
                    .ok()
                })
                .unwrap_or_default()
                .into_iter()
                .filter(|diagnostic| {
                    diagnostic.range.start <= requested_range.end
                        && diagnostic.range.end >= requested_range.start
                })
                .collect::<Vec<_>>();
            let response = client
                .request(
                    "textDocument/codeAction",
                    json!({
                        "textDocument":{"uri":document.uri},
                        "range":requested_range,
                        "context":{"diagnostics":diagnostics,"only":["quickfix"],"triggerKind":1}
                    }),
                )
                .await?;
            if response.is_null() {
                return Ok(vec![]);
            }
            let actions: Vec<CodeActionOrCommand> = serde_json::from_value(response)?;
            Ok(actions
                .into_iter()
                .filter_map(|action| {
                    let CodeActionOrCommand::CodeAction(mut action) = action else {
                        return None;
                    };
                    // Limit this menu to import fixes that can be applied entirely in this buffer.
                    if action.disabled.is_some()
                        || !text_only_command(action.command.as_ref())
                        || !action.title.to_lowercase().contains("import")
                    {
                        return None;
                    }
                    current_file_edits(action.edit.as_ref()?, &document.uri, snapshot.version)
                        .ok()?;
                    action.command = None;
                    action.data = Some(json!({"tinyEditorImportVersion":snapshot.version}));
                    Some(action)
                })
                .collect())
        })
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: CodeAction,
        _: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        let document = self.0.clone();
        let window = window.window_handle();
        cx.spawn(async move |cx| {
            cx.update_window(window, |_, window, cx| {
                state.update(cx, |state, cx| {
                    ensure!(state.is_editable(), "The editor is read-only");
                    let text = state.value().to_string();
                    let edits = import_edits(&document, &text, &action)?;
                    state.apply_lsp_edits(&edits, window, cx);
                    state.dismiss_lsp_overlays(cx);
                    Ok(())
                })
            })?
        })
    }
}

fn import_edits(
    document: &Arc<DocumentServices>,
    text: &str,
    action: &CodeAction,
) -> Result<Vec<TextEdit>> {
    let snapshot = document.snapshot.lock().unwrap();
    ensure!(
        snapshot.text == text
            && action
                .data
                .as_ref()
                .and_then(|data| data["tinyEditorImportVersion"].as_i64())
                == Some(i64::from(snapshot.version)),
        "Import suggestion is out of date; request it again"
    );
    let mut edits = current_file_edits(
        action
            .edit
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Missing import edit"))?,
        &document.uri,
        snapshot.version,
    )?;
    for edit in &mut edits {
        edit.range = editor_range(text, edit.range)?;
    }
    edits.sort_by_key(|edit| edit.range.start);
    ensure!(
        edits
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start),
        "Overlapping import edits"
    );
    Ok(edits)
}

fn current_file_edits(edit: &WorkspaceEdit, uri: &str, version: i32) -> Result<Vec<TextEdit>> {
    let mut edits = vec![];
    if let Some(changes) = &edit.changes {
        for (target, changes) in changes {
            ensure!(target.as_str() == uri, "Import would change another file");
            edits.extend(changes.clone());
        }
    }
    if let Some(changes) = &edit.document_changes {
        ensure!(edit.changes.is_none(), "Ambiguous workspace edit");
        let DocumentChanges::Edits(changes) = changes else {
            anyhow::bail!("File operations are unsupported");
        };
        for change in changes {
            ensure!(
                change.text_document.uri.as_str() == uri,
                "Import would change another file"
            );
            ensure!(
                change.text_document.version.is_none_or(|v| v == version),
                "Import suggestion is out of date"
            );
            for edit in &change.edits {
                let lsp_types::OneOf::Left(edit) = edit else {
                    anyhow::bail!("Annotated edits are unsupported");
                };
                edits.push(edit.clone());
            }
        }
    }
    ensure!(!edits.is_empty(), "No import edits");
    Ok(edits)
}

// typescript-language-server attaches this wrapper even when there are no commands.
// Skip only that known no-op; fixes requiring installations or other commands stay hidden.
fn text_only_command(command: Option<&lsp_types::Command>) -> bool {
    let Some(command) = command else {
        return true;
    };
    command.command == "_typescript.applyCodeActionCommand"
        && command.arguments.as_ref().is_some_and(|args| {
            args.len() == 1
                && args[0].get("action").is_some_and(|action| {
                    action.is_object()
                        && action
                            .get("commands")
                            .is_none_or(|commands| commands.as_array().is_some_and(Vec::is_empty))
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(uri: &str, edits: serde_json::Value) -> CodeAction {
        serde_json::from_value(json!({"title":"Add import", "edit":{"changes":{uri:edits}},
            "data":{"tinyEditorImportVersion":1}}))
        .unwrap()
    }

    #[test]
    fn import_edits_validate_versions_unicode_and_overlaps() {
        let root = tempfile::tempdir().unwrap();
        let document = Arc::new(crate::language_services::tests::document(
            root.path(),
            &root.path().join("main.ts"),
            Service::TypeScript,
            "😀foo",
        ));
        let edit = json!({"range":{"start":{"line":0,"character":2},"end":{"line":0,"character":5}},"newText":"bar"});
        let action = action(&document.uri, json!([edit]));
        let edits = import_edits(&document, "😀foo", &action).unwrap();
        assert_eq!(edits[0].range.start.character, 1);
        assert_eq!(edits[0].range.end.character, 4);
        assert!(import_edits(&document, "changed", &action).is_err());
        let mut overlap = action.clone();
        overlap.edit = Some(
            serde_json::from_value(json!({"changes":{document.uri.clone():[edit,edit]}})).unwrap(),
        );
        assert!(import_edits(&document, "😀foo", &overlap).is_err());
        document.update("changed", false);
        document.update("😀foo", false);
        assert!(import_edits(&document, "😀foo", &action).is_err());
    }

    #[test]
    fn import_edits_reject_other_files_resource_operations_and_stale_versions() {
        let uri = "file:///project/main.ts";
        let edit = json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"newText":"import x;"});
        for value in [
            json!({"changes":{"file:///project/other.ts":[edit]}}),
            json!({"documentChanges":[{"kind":"create","uri":uri}]}),
            json!({"documentChanges":[{"textDocument":{"uri":uri,"version":2},"edits":[edit]}]}),
        ] {
            let edit: WorkspaceEdit = serde_json::from_value(value).unwrap();
            assert!(current_file_edits(&edit, uri, 1).is_err());
        }
        let edit: WorkspaceEdit = serde_json::from_value(
            json!({"documentChanges":[{"textDocument":{"uri":uri,"version":1},"edits":[edit]}]}),
        )
        .unwrap();
        assert_eq!(current_file_edits(&edit, uri, 1).unwrap().len(), 1);
    }

    #[test]
    fn import_command_wrapper_must_be_a_known_noop() {
        for (name, action, allowed) in [
            (
                "_typescript.applyCodeActionCommand",
                json!({"fixName":"import"}),
                true,
            ),
            (
                "_typescript.applyCodeActionCommand",
                json!({"commands":[]}),
                true,
            ),
            (
                "_typescript.applyCodeActionCommand",
                json!({"commands":["install"]}),
                false,
            ),
            ("unknown", json!({}), false),
        ] {
            let command = lsp_types::Command {
                title: String::new(),
                command: name.into(),
                arguments: Some(vec![json!({"action":action})]),
            };
            assert_eq!(text_only_command(Some(&command)), allowed);
        }
    }
}
