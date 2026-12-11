use super::{Provider, Service, editor_range, providers::server_position};
use anyhow::Result;
use gpui_kit::{
    App, Task, Window,
    component::input::{DefinitionProvider, Rope},
};
use lsp_types::{GotoDefinitionResponse, Location, LocationLink};
use serde_json::json;

impl DefinitionProvider for Provider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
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
                    "textDocument/definition",
                    json!({
                        "textDocument": {"uri": document.uri}, "position": position
                    }),
                )
                .await?;
            if document.snapshot.lock().unwrap().version != snapshot.version {
                return Ok(vec![]);
            }
            definition_links(value, &text)
        });
        cx.spawn(async move |cx| {
            let result = response.await;
            if let Err(error) = &result {
                let path = url::Url::parse(&uri)
                    .ok()
                    .and_then(|uri| uri.to_file_path().ok())
                    .unwrap_or_default();
                let message = format!("Could not find definition: {error:#}");
                cx.update(|cx| {
                    crate::editor_log::record(
                        crate::editor_log::Entry {
                            source: "Go to Definition",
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

fn definition_links(value: serde_json::Value, text: &str) -> Result<Vec<LocationLink>> {
    let response: Option<GotoDefinitionResponse> = serde_json::from_value(value)?;
    let mut links = match response {
        None => vec![],
        Some(GotoDefinitionResponse::Scalar(location)) => vec![location_link(location)],
        Some(GotoDefinitionResponse::Array(locations)) => {
            locations.into_iter().map(location_link).collect()
        }
        Some(GotoDefinitionResponse::Link(links)) => links,
    };
    for link in &mut links {
        link.origin_selection_range = link
            .origin_selection_range
            .map(|range| editor_range(text, range))
            .transpose()?;
        // The host converts target UTF-16 positions using the destination's live buffer.
        // Only the origin is rendered by GPUI in the source editor.
    }
    Ok(links)
}

fn location_link(location: Location) -> LocationLink {
    LocationLink {
        origin_selection_range: None,
        target_uri: location.uri,
        target_range: location.range,
        target_selection_range: location.range,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{Position, Range};

    #[test]
    fn definition_responses_accept_all_lsp_shapes_and_convert_only_the_origin() {
        let range = Range::new(Position::new(0, 2), Position::new(0, 5));
        let location = json!({"uri":"file:///component.tsx", "range":range});
        for response in [location.clone(), json!([location])] {
            let links = definition_links(response, "😀abc").unwrap();
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].target_selection_range, range);
            assert!(links[0].origin_selection_range.is_none());
        }
        let links = definition_links(
            json!([{
                "originSelectionRange":range, "targetUri":"file:///component.tsx",
                "targetRange":range, "targetSelectionRange":range
            }]),
            "😀abc",
        )
        .unwrap();
        assert_eq!(
            links[0].origin_selection_range,
            Some(Range::new(Position::new(0, 1), Position::new(0, 4)))
        );
        assert_eq!(links[0].target_selection_range, range);
        assert!(definition_links(json!(null), "").unwrap().is_empty());
        assert!(definition_links(json!([]), "").unwrap().is_empty());
        assert!(definition_links(json!({"invalid": true}), "").is_err());
    }
}
