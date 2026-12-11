use super::{DocumentServices, Service};
use anyhow::{Result, ensure};
use gpui_kit::{
    App, Task, Window,
    component::input::{CompletionProvider, HoverProvider, Rope},
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Hover, Position,
    Range,
};
use serde_json::json;
use std::sync::Arc;

pub(crate) struct Provider(pub Arc<DocumentServices>);
impl CompletionProvider for Provider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let text = text.to_string();
        let position = server_position(&text, offset);
        self.0.update(&text, false);
        let document = self.0.clone();
        cx.background_executor().spawn(async move {
            let (snapshot, mut clients) = document.sync().await;
            if snapshot.text != text { return Ok(CompletionResponse::Array(vec![])); }
            clients.sort_by_key(|(kind, _)| *kind != Service::Tailwind);
            let results = futures::future::join_all(clients.into_iter().filter(|(kind, _)| *kind != Service::Eslint).map(|(kind, client)| {
                // GPUI labels ordinary letters as trigger characters; request the full list.
                let params = json!({"textDocument":{"uri":document.uri},"position":position,"context":{"triggerKind":1}});
                async move { (kind, client.request("textDocument/completion", params).await) }
            })).await;
            let mut items = Vec::new();
            for (kind, result) in results {
                let Ok(value) = result else { continue; };
                let Ok(response) = serde_json::from_value::<CompletionResponse>(value) else { continue; };
                for original in match response { CompletionResponse::Array(items) => items, CompletionResponse::List(list) => list.items } {
                    let mut item = original.clone();
                    if convert_completion(&text, &mut item).is_ok() {
                        // Preserve the original server coordinates and opaque data for resolve.
                        item.data = Some(json!({"tinyEditorCompletion": {
                            "service":kind, "version":snapshot.version, "item":original
                        }}));
                        items.push(item);
                    }
                }
            }
            Ok(CompletionResponse::Array(items))
        })
    }
    fn resolve_completion(
        &self,
        item: &CompletionItem,
        cx: &mut App,
    ) -> Option<Task<Result<CompletionItem>>> {
        let metadata = item.data.as_ref()?.get("tinyEditorCompletion")?;
        let kind: Service = serde_json::from_value(metadata["service"].clone()).ok()?;
        let version = metadata["version"].as_i64()?;
        let original = metadata["item"].clone();
        let document = self.0.clone();
        Some(cx.background_executor().spawn(async move {
            let snapshot = document.snapshot.lock().unwrap().clone();
            ensure!(
                i64::from(snapshot.version) == version,
                "Completion is out of date"
            );
            let server = document
                .servers
                .iter()
                .find(|server| server.service == kind)
                .ok_or_else(|| anyhow::anyhow!("Completion service is no longer available"))?;
            let client = server.client().await?;
            let value = if client.resolves_completions() {
                client.request("completionItem/resolve", original).await?
            } else {
                original
            };
            ensure!(
                document.snapshot.lock().unwrap().version == snapshot.version,
                "Completion is out of date"
            );
            let mut item: CompletionItem = serde_json::from_value(value)?;
            convert_completion(&snapshot.text, &mut item)?;
            // Commands may modify other files. Only in-document text edits are supported.
            ensure!(
                item.command.is_none(),
                "Completion requires unsupported workspace changes"
            );
            Ok(item)
        }))
    }
    fn is_completion_trigger(&self, _: usize, text: &str, _: &mut App) -> bool {
        text.chars().count() == 1
            && text
                .chars()
                .all(|c| c.is_alphanumeric() || "_.$-/:\"' ".contains(c))
    }
}
impl HoverProvider for Provider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let text = text.to_string();
        let position = server_position(&text, offset);
        self.0.update(&text, false);
        let document = self.0.clone();
        cx.background_executor().spawn(async move {
            let (snapshot, mut clients) = document.sync().await;
            if snapshot.text != text {
                return Ok(None);
            }
            clients.sort_by_key(|(kind, _)| *kind != Service::Tailwind);
            let results = futures::future::join_all(
                clients
                    .into_iter()
                    .filter(|(kind, _)| *kind != Service::Eslint)
                    .map(|(_, client)| {
                        let params =
                            json!({"textDocument":{"uri":document.uri},"position":position});
                        async move { client.request("textDocument/hover", params).await }
                    }),
            )
            .await;
            for value in results.into_iter().flatten() {
                if let Ok(mut hover) = serde_json::from_value::<Hover>(value) {
                    if let Some(range) = hover.range {
                        hover.range = editor_range(&text, range).ok();
                    }
                    return Ok(Some(hover));
                }
            }
            Ok(None)
        })
    }
}
fn convert_completion(text: &str, item: &mut CompletionItem) -> Result<()> {
    if let Some(edit) = &mut item.text_edit {
        match edit {
            CompletionTextEdit::Edit(edit) => edit.range = editor_range(text, edit.range)?,
            CompletionTextEdit::InsertAndReplace(edit) => {
                edit.insert = editor_range(text, edit.insert)?;
                edit.replace = editor_range(text, edit.replace)?;
            }
        }
    }
    if let Some(edits) = &mut item.additional_text_edits {
        for edit in edits {
            edit.range = editor_range(text, edit.range)?;
        }
    }
    // GPUI's menu renders detail; expose the module description there as well.
    if item.detail.is_none() {
        item.detail = item
            .label_details
            .as_ref()
            .and_then(|details| details.description.clone());
    }
    Ok(())
}
pub(super) fn server_position(text: &str, offset: usize) -> Position {
    let prefix = &text[..text.floor_char_boundary(offset.min(text.len()))];
    Position::new(
        prefix.bytes().filter(|b| *b == b'\n').count() as u32,
        prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count() as u32,
    )
}
pub(crate) fn editor_range(text: &str, range: Range) -> Result<Range> {
    fn position(text: &str, pos: Position) -> Result<Position> {
        let line = text
            .split('\n')
            .nth(pos.line as usize)
            .ok_or_else(|| anyhow::anyhow!("Invalid diagnostic line"))?;
        let (mut units, mut chars) = (0, 0);
        for ch in line.chars() {
            if units >= pos.character {
                break;
            }
            units += ch.len_utf16() as u32;
            chars += 1;
        }
        ensure!(units == pos.character, "Invalid UTF-16 column");
        Ok(Position::new(pos.line, chars))
    }
    ensure!(range.start <= range.end, "Invalid text range");
    Ok(Range::new(
        position(text, range.start)?,
        position(text, range.end)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_utf16_and_rejects_split_surrogates() {
        let text = "a😀한.x\nhello";
        assert_eq!(server_position(text, "a😀한.".len()), Position::new(0, 5));
        assert_eq!(
            editor_range(text, Range::new(Position::new(0, 3), Position::new(0, 5))).unwrap(),
            Range::new(Position::new(0, 2), Position::new(0, 4))
        );
        assert!(editor_range(text, Range::new(Position::new(0, 2), Position::new(0, 5))).is_err());
    }
}
