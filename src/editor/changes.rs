use gpui_kit::{component::input::GutterDecoration, *};
use similar::{DiffTag, TextDiff};
use std::time::Duration;

use super::document::Document;

const ADDED: u32 = 0x5ec9a5;
const REMOVED: u32 = 0xef7d95;

fn markers(before: &str, after: &str) -> Vec<GutterDecoration> {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(25))
        .diff_lines(before, after);
    let mut offsets = vec![0];
    for line in diff.new_slices() {
        offsets.push(offsets.last().unwrap() + line.len());
    }
    let mut markers = Vec::new();
    for op in diff.ops() {
        let range = op.new_range();
        let start = offsets[range.start];
        if matches!(op.tag(), DiffTag::Insert | DiffTag::Replace) {
            markers.push(
                GutterDecoration::new(start..offsets[range.end]).with_color(rgb(ADDED).into()),
            );
        }
        if matches!(op.tag(), DiffTag::Delete | DiffTag::Replace) {
            markers.push(GutterDecoration::new(start..start).with_color(rgb(REMOVED).into()));
        }
    }
    markers
}

impl Document {
    pub(super) fn update_change_markers(&self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        let baseline = self.change_base.as_deref().unwrap_or(&self.file.text);
        self.change_markers.set(markers(baseline, &text), cx);
    }

    pub(super) fn refresh_change_base(&mut self, cx: &mut Context<Self>) {
        let path = self.file.path.clone();
        // shortcut: refresh on open, focus, save, and reload; add Git watching for idle external commits.
        self._change_base_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::git::changes::read_head_text(&path) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(baseline) => {
                    this.change_base = baseline;
                    this.update_change_markers(cx);
                }
                Err(error) => {
                    this.change_markers.clear(cx);
                    this.log_error("Git", format!("Could not load line changes: {error}"), cx);
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests;
