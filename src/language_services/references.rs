use super::{Provider, Service, providers::server_position};
use anyhow::Result;
use gpui_kit::{
    App, Task, Window,
    component::input::{ReferencesProvider, Rope},
};
use lsp_types::Location;
use serde_json::json;

impl ReferencesProvider for Provider {
    fn references(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<Location>>> {
        let text = text.to_string();
        let position = server_position(&text, offset);
        self.0.update(&text, false);
        let document = self.0.clone();
        let uri = document.uri.clone();
        let response = cx.background_executor().spawn(async move {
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
            let value = client
                .request(
                    "textDocument/references",
                    json!({
                        "textDocument": {"uri": document.uri},
                        "position": position,
                        "context": {"includeDeclaration": true}
                    }),
                )
                .await?;
            if document.snapshot.lock().unwrap().version != snapshot.version {
                return Ok(vec![]);
            }
            let locations: Option<Vec<Location>> = serde_json::from_value(value)?;
            Ok(locations.unwrap_or_default())
        });
        cx.spawn(async move |cx| {
            let result = response.await;
            if let Err(error) = &result {
                let path = url::Url::parse(&uri)
                    .ok()
                    .and_then(|uri| uri.to_file_path().ok())
                    .unwrap_or_default();
                let message = format!("Could not find references: {error:#}");
                cx.update(|cx| {
                    crate::editor_log::record(
                        crate::editor_log::Entry {
                            source: "Find References",
                            path,
                            message,
                        },
                        cx,
                    )
                });
            }
            result
        })
    }
}
