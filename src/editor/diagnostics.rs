use gpui_kit::{
    component::{
        ActiveTheme,
        highlighter::{Diagnostic, DiagnosticSeverity},
        input::{EditorState, OverviewRulerDecoration, OverviewRulerLane},
    },
    *,
};

use super::document::Document;

fn color(severity: DiagnosticSeverity, cx: &App) -> Hsla {
    let status = &cx.theme().highlight_theme.style.status;
    match severity {
        DiagnosticSeverity::Error => status.error(cx),
        DiagnosticSeverity::Warning => status.warning(cx),
        DiagnosticSeverity::Info => status.info(cx),
        DiagnosticSeverity::Hint => status.hint(cx),
    }
}

impl Document {
    pub(super) fn apply_diagnostics(
        &mut self,
        text: &str,
        diagnostics: Vec<lsp_types::Diagnostic>,
        cx: &mut Context<Self>,
    ) {
        let mut diagnostics: Vec<_> = diagnostics
            .into_iter()
            .filter_map(|mut diagnostic| {
                diagnostic.range =
                    crate::language_services::editor_range(text, diagnostic.range).ok()?;
                Some(Diagnostic::from(diagnostic))
            })
            .collect();
        // DiagnosticSet's range lookup expects positions in document order.
        diagnostics.sort_by_key(|diagnostic| (diagnostic.range.start, diagnostic.range.end));
        let markers = self.input.update(cx, |input, cx| {
            let Some(set) = input.diagnostics_mut() else {
                return Vec::new();
            };
            set.clear();
            set.extend(diagnostics);
            let markers = set
                .iter()
                .map(|entry| {
                    OverviewRulerDecoration::new(entry.range.clone())
                        .with_lane(OverviewRulerLane::Right)
                        .with_color(color(entry.severity, cx))
                })
                .collect();
            cx.notify();
            markers
        });
        self.diagnostic_markers.set(markers, cx);
    }
}

pub(super) fn empty_squiggles(input: Entity<EditorState>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            let input = input.read(cx);
            let (Some(diagnostics), Some(mut text_bounds)) =
                (input.diagnostics(), input.text_bounds())
            else {
                return;
            };
            let gutter_width = input.line_number_width();
            text_bounds.origin.x += gutter_width;
            text_bounds.size.width -= gutter_width;
            window.with_content_mask(
                Some(ContentMask {
                    bounds: text_bounds,
                }),
                |window| {
                    // Text underlines cannot paint insertion-point errors, including EOF.
                    for entry in diagnostics.iter().filter(|entry| entry.range.is_empty()) {
                        if let Some(bounds) = input.range_to_bounds(&entry.range) {
                            window.paint_underline(
                                point(bounds.left(), bounds.bottom() - px(2.)),
                                px(7.),
                                &UnderlineStyle {
                                    thickness: px(1.),
                                    color: Some(color(entry.severity, cx)),
                                    wavy: true,
                                },
                            );
                        }
                    }
                },
            );
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::Document;
    use crate::{editor::file::TextFile, test_support::TestDirectory};
    use gpui_kit::{AppContext, TestAppContext, base::Root, rgb, test::TestWindowExt};
    use lsp_types::{DiagnosticSeverity as Severity, Position, Range};

    #[gpui_kit::test]
    fn diagnostics_paint_squiggles_and_track_marker_lifecycle(cx: &mut TestAppContext) {
        let directory = TestDirectory::new();
        let path = directory.0.join("errors.ts");
        let source = "😀x\n";
        std::fs::write(&path, source).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::editor::init(cx);
        });
        let mut document = None;
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|cx| Document::new(TextFile::open(&path).unwrap(), window, cx));
            document = Some(view.clone());
            Root::new(view, window, cx)
        });
        let document = document.unwrap();
        let diagnostic = |start, end| lsp_types::Diagnostic {
            range: Range::new(start, end),
            severity: Some(Severity::ERROR),
            message: "Expected '}'".into(),
            source: Some("typescript".into()),
            code: Some(lsp_types::NumberOrString::Number(1005)),
            ..Default::default()
        };
        cx.update_window(handle.into(), |_, window, cx| {
            document.update(cx, |document, cx| {
                document.apply_diagnostics(
                    source,
                    vec![
                        diagnostic(Position::new(1, 0), Position::new(1, 0)),
                        diagnostic(Position::new(0, 3), Position::new(0, 3)),
                        diagnostic(Position::new(0, 0), Position::new(0, 2)),
                        diagnostic(Position::new(99, 0), Position::new(99, 0)),
                    ],
                    cx,
                );
                assert_eq!(
                    document.diagnostic_markers.get_ranges(cx),
                    [0..4, 5..5, 6..6]
                );
                let input = document.input.read(cx);
                let entry = input.diagnostics().unwrap().for_offset(0).unwrap();
                assert_eq!(entry.code.as_deref(), Some("1005"));
                assert_eq!(entry.source.as_deref(), Some("typescript"));
            });
            window.render_frame(cx);
            let underlines: Vec<_> = window
                .painted_underlines()
                .into_iter()
                .filter(|underline| underline.color == rgb(0xf75464).into())
                .collect();
            assert_eq!(
                underlines.len(),
                3,
                "token, end-of-line and blank EOF errors must all paint"
            );
            for underline in &underlines {
                assert!(underline.wavy.as_bool());
                assert!(underline.bounds.size.width.0 > 0.);
                assert!(
                    !underline
                        .bounds
                        .intersect(&underline.content_mask.bounds)
                        .is_empty()
                );
            }
            document.update(cx, |document, cx| {
                document.apply_diagnostics(source, vec![], cx)
            });
            window.render_frame(cx);
            assert!(
                document
                    .read(cx)
                    .diagnostic_markers
                    .get_ranges(cx)
                    .is_empty()
            );
            assert!(window.painted_underlines().is_empty());

            // EOF also needs a visible mark without a trailing newline or any text.
            for text in ["x", ""] {
                let input = document.read(cx).input.clone();
                input.update(cx, |input, cx| input.set_value(text, window, cx));
                let position = Position::new(0, text.len() as u32);
                document.update(cx, |document, cx| {
                    document.apply_diagnostics(text, vec![diagnostic(position, position)], cx)
                });
                window.render_frame(cx);
                assert_eq!(window.painted_underlines().len(), 1);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            let input = document.read(cx).input.clone();
            window.activate_window();
            input.update(cx, |input, cx| input.focus(window, cx));
            window.render_frame(cx);
            window.input("fixed", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(
                document
                    .read(cx)
                    .diagnostic_markers
                    .get_ranges(cx)
                    .is_empty()
            );
            assert!(window.painted_underlines().is_empty());
        })
        .unwrap();
    }
}
