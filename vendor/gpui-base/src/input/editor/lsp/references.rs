use anyhow::Result;
use gpui::{App, Context, Task, Window};
use lsp_types::Location;
use ropey::Rope;
use std::rc::Rc;

use crate::input::{EditorMode, FindReferences, InputBaseState};

/// References provider
///
/// https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_references
pub trait ReferencesProvider {
    /// textDocument/references
    ///
    /// https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_references
    fn references(
        &self,
        text: &Rope,
        offset: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<Location>>>;
}

/// Host hook to display the list of reference locations found by
/// [`ReferencesProvider`]. Called with every result, including empty ones.
pub type ShowReferencesHandler = Rc<dyn Fn(Vec<Location>, &mut Window, &mut App)>;

impl InputBaseState<EditorMode> {
    pub(crate) fn on_action_find_references(
        &mut self,
        _: &FindReferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.cursor();
        let Some(provider) = self.extras.lsp.references_provider.clone() else {
            return;
        };
        let Some(handler) = self.extras.lsp.show_references.clone() else {
            return;
        };
        let text = self.text.clone();
        let response = provider.references(&text, offset, window, cx);
        self.extras.lsp._references_task = cx.spawn_in(window, async move |editor, cx| {
            let locations = response.await?;
            editor.update_in(cx, |editor, window, cx| {
                if editor.cursor() == offset && editor.text == text {
                    handler(locations, window, cx);
                }
            })?;
            Ok(())
        });
    }
}
