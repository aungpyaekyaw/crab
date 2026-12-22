use gpui_kit::{
    component::{
        ActiveTheme,
        input::{
            Editor, EditorState, GutterDecoration, OverviewRulerDecoration, OverviewRulerLane,
        },
        v_flex,
    },
    *,
};
use similar::{DiffTag, TextDiff};
use std::{collections::HashMap, ops::Range, rc::Rc, time::Duration};

use super::document::Document;

const ADDED: u32 = 0x5ec9a5;
const REMOVED: u32 = 0xef7d95;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChangePreview {
    title: &'static str,
    previous: SharedString,
}

struct ChangeMarkers {
    decorations: Vec<GutterDecoration>,
    overview_decorations: Vec<OverviewRulerDecoration>,
    previews: HashMap<Range<usize>, Rc<ChangePreview>>,
}

fn markers(before: &str, after: &str) -> ChangeMarkers {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(25))
        .diff_lines(before, after);
    let mut offsets = vec![0];
    for line in diff.new_slices() {
        offsets.push(offsets.last().unwrap() + line.len());
    }
    let mut decorations = Vec::new();
    let mut overview_decorations = Vec::new();
    let mut previews = HashMap::new();
    for op in diff.ops() {
        let range = op.new_range();
        let start = offsets[range.start];
        let title = match op.tag() {
            DiffTag::Equal => continue,
            DiffTag::Insert => "Added lines",
            DiffTag::Delete => "Deleted text",
            DiffTag::Replace => "Previous text",
        };
        let preview = Rc::new(ChangePreview {
            title,
            previous: diff.old_slices()[op.old_range()].concat().into(),
        });
        if matches!(op.tag(), DiffTag::Insert | DiffTag::Replace) {
            let end = offsets[range.end];
            previews.insert(start..end, preview.clone());
            decorations.push(GutterDecoration::new(start..end).with_color(rgb(ADDED).into()));
            overview_decorations.push(
                OverviewRulerDecoration::new(start..end)
                    .with_lane(OverviewRulerLane::Left)
                    .with_color(rgb(ADDED).into()),
            );
        }
        if matches!(op.tag(), DiffTag::Delete | DiffTag::Replace) {
            previews.insert(start..start, preview);
            decorations.push(GutterDecoration::new(start..start).with_color(rgb(REMOVED).into()));
            overview_decorations.push(
                OverviewRulerDecoration::new(start..start)
                    .with_lane(OverviewRulerLane::Left)
                    .with_color(rgb(REMOVED).into()),
            );
        }
    }
    ChangeMarkers {
        decorations,
        overview_decorations,
        previews,
    }
}

impl Document {
    pub(super) fn update_change_markers(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        let baseline = self.change_base.as_deref().unwrap_or(&self.file.text);
        let changes = markers(baseline, &text);
        self.change_markers.set(changes.decorations, cx);
        self.change_overview_markers
            .set(changes.overview_decorations, cx);
        if self.change_previews != changes.previews {
            self.change_previews = changes.previews;
            self.change_preview_revision = self.change_preview_revision.wrapping_add(1);
            cx.notify();
        }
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
                    if this.change_base.is_some() != baseline.is_some() {
                        this.change_preview_revision = this.change_preview_revision.wrapping_add(1);
                        cx.notify();
                    }
                    this.change_base = baseline;
                    this.update_change_markers(cx);
                }
                Err(error) => {
                    this.change_markers.clear(cx);
                    this.change_overview_markers.clear(cx);
                    this.change_previews.clear();
                    this.change_preview_revision = this.change_preview_revision.wrapping_add(1);
                    cx.notify();
                    this.log_error("Git", format!("Could not load line changes: {error}"), cx);
                }
            });
        }));
    }
}

// Prepaint after the editor so the hover targets use this frame's exact marker
// positions, including wrapping, folding, scrolling, and deletion boundaries.
pub(super) fn hover_targets(document: &Document) -> impl IntoElement {
    let input = document.input.clone();
    let previews = document.change_previews.clone();
    let revision = document.change_preview_revision;
    let baseline = if document.change_base.is_some() {
        "Git HEAD"
    } else {
        "Saved text"
    };
    let language = super::appearance::language(&document.file.path);
    canvas(
        move |bounds, window, cx| {
            let targets = input.read(cx).gutter_decoration_bounds();
            let mut elements = Vec::new();
            for (index, (range, marker)) in targets.into_iter().enumerate() {
                let Some(preview) = previews.get(&range).cloned() else {
                    continue;
                };
                // Include a small margin around the narrow bar without covering
                // line numbers or text. Clip targets to the editor viewport.
                let target = Bounds::from_corners(
                    point(marker.left() - px(2.), marker.top()),
                    point(marker.right() + px(2.), marker.bottom()),
                )
                .intersect(&bounds);
                if target.is_empty() {
                    continue;
                }
                let mut element = div()
                    .id(SharedString::from(format!(
                        "change-marker-{revision}-{}-{}-{index}",
                        range.start, range.end
                    )))
                    .test_support()
                    .w(target.size.width)
                    .h(target.size.height)
                    .hoverable_tooltip(move |window, cx| {
                        let input = (!preview.previous.is_empty()).then(|| {
                            cx.new(|cx| {
                                EditorState::new(window, cx)
                                    .language(language)
                                    .default_value(preview.previous.clone())
                            })
                        });
                        let height =
                            px((preview.previous.lines().count().clamp(3, 16) as f32) * 18. + 16.);
                        cx.new(|_| PreviewPopup {
                            title: format!("{} · {baseline}", preview.title).into(),
                            input,
                            height,
                        })
                        .into()
                    })
                    .tooltip_show_delay(Duration::from_millis(300))
                    .into_any_element();
                element.layout_as_root(
                    size(
                        AvailableSpace::Definite(target.size.width),
                        AvailableSpace::Definite(target.size.height),
                    ),
                    window,
                    cx,
                );
                element.prepaint_at(target.origin, window, cx);
                elements.push(element);
            }
            elements
        },
        |_, mut elements, window, cx| {
            for element in &mut elements {
                element.paint(window, cx);
            }
        },
    )
    .absolute()
    .size_full()
}

struct PreviewPopup {
    title: SharedString,
    input: Option<Entity<EditorState>>,
    height: Pixels,
}

impl Render for PreviewPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = px(560.).min((window.viewport_size().width - px(24.)).max(px(1.)));
        let content = if let Some(input) = &self.input {
            div()
                .h(self
                    .height
                    .min((window.viewport_size().height - px(80.)).max(px(18.))))
                .child(
                    Editor::new(input)
                        .aria_label("Previous file text")
                        .readonly(true)
                        .bordered(false)
                        .font_family("JetBrains Mono")
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .size_full(),
                )
                .into_any_element()
        } else {
            div()
                .p_3()
                .text_sm()
                .child("These lines were added; there is no previous text.")
                .into_any_element()
        };
        v_flex()
            .id("change-preview")
            .test_support()
            .role(Role::Tooltip)
            .aria_label(self.title.clone())
            .w(width)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_1()
            .border_color(cx.theme().border)
            .rounded_md()
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.title.clone()),
            )
            .child(content)
    }
}

#[cfg(test)]
mod tests;
