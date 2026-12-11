use super::{Conflict, MergeDialog, Operation, Resolver};
use gpui_kit::{
    AppContext, Focusable, Modifiers, TestAppContext, VisualTestContext,
    base::Root,
    component::input::{EditorState, GutterColumn, InputEvent, InputHitArea, Position},
    point, px, size,
    test::TestWindowExt,
};
use std::path::PathBuf;

#[gpui_kit::test]
fn gutter_clicks_select_conflicts_in_every_pane_and_accept_the_selected_block(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let mut dialog = None;
    let between = "between\n".repeat(40);
    let handle = cx.add_window(|window, cx| {
        window.resize(size(px(1100.), px(800.)));
        let view = cx.new(|cx| {
            let block = "<<<<<<< HEAD\nold\n=======\nnew\n>>>>>>> incoming\n";
            let conflict = Conflict {
                path: "test.txt".into(),
                ours: Some(format!("start\nold\n{between}old\nend\n")),
                theirs: Some(format!("start\nnew\n{between}new\nend\n")),
                working: Some(format!("start\n{block}{between}{block}end\n")),
                stages: vec![],
                marker_size: 7,
            };
            let mut input = |text| {
                cx.new(|cx| {
                    EditorState::new(window, cx)
                        .default_value(text)
                        .line_number(true)
                })
            };
            let ours = input(conflict.ours.clone().unwrap());
            let result = input(conflict.working.clone().unwrap());
            let theirs = input(conflict.theirs.clone().unwrap());
            let highlights = super::super::highlight::Highlights::new(&ours, &result, &theirs, cx);
            let subscription = cx.subscribe(
                &result,
                |this: &mut MergeDialog, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.update_highlights(cx);
                        cx.notify();
                    }
                },
            );
            let mut view = MergeDialog::new(PathBuf::new(), "incoming".into(), Operation::Merge);
            view.resolver = Some(Resolver {
                conflict,
                ours,
                result,
                theirs,
                highlights,
                block: 0,
                locations: vec![],
                delete: false,
                _subscription: subscription,
            });
            view.update_highlights(cx);
            view
        });
        dialog = Some(view.clone());
        Root::new(view, window, cx)
    });
    let dialog = dialog.unwrap();
    cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), cx);
    for pane in 0..3 {
        // Reset selection so each physical click must select the second block.
        cx.update(|window, cx| {
            dialog.update(cx, |view, cx| view.jump_to_conflict(0, pane, window, cx));
            window.render_frame(cx);
            let resolver = dialog.read(cx).resolver.as_ref().unwrap();
            let row = resolver.locations[1][pane];
            let input = [&resolver.ours, &resolver.result, &resolver.theirs][pane].clone();
            input.update(cx, |input, cx| {
                input.set_cursor_position(Position::new(row as u32, 0), window, cx)
            });
            window.render_frame(cx);
        });
        let position = cx.update(|_, cx| {
            let resolver = dialog.read(cx).resolver.as_ref().unwrap();
            let input = [&resolver.ours, &resolver.result, &resolver.theirs][pane].read(cx);
            let row = resolver.locations[1][pane];
            let bounds = input.row_bounds(row).unwrap();
            // Use the editor's actual gutter geometry, including its padding.
            (0..100)
                .map(|x| point(bounds.left() + px(x as f32), bounds.center().y))
                .find(|&point| {
                    input.hit_test(point).is_some_and(|hit| {
                        hit.row == Some(row)
                            && matches!(
                                hit.area,
                                InputHitArea::Gutter {
                                    column: Some(GutterColumn::Icons),
                                    ..
                                }
                            )
                    })
                })
                .expect("visible conflict icon column")
        });
        cx.simulate_click(position, Modifiers::default());
        cx.update(|window, cx| {
            window.render_frame(cx);
            let resolver = dialog.read(cx).resolver.as_ref().unwrap();
            assert_eq!(resolver.block, 1);
            for (index, input) in [&resolver.ours, &resolver.result, &resolver.theirs]
                .into_iter()
                .enumerate()
            {
                assert!(
                    input
                        .read(cx)
                        .row_bounds(resolver.locations[1][index])
                        .is_some(),
                    "the corresponding conflict must scroll into view"
                );
                assert_eq!(
                    input.read(cx).cursor_position(),
                    Position::new(resolver.locations[1][index] as u32, 0)
                );
            }
            let input = [&resolver.ours, &resolver.result, &resolver.theirs][pane].read(cx);
            assert!(input.focus_handle(cx).is_focused(window));
        });
    }
    cx.update(|window, cx| window.click("use-theirs-block", cx));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let resolver = dialog.read(cx).resolver.as_ref().unwrap();
        assert_eq!(resolver.locations, [[1, 1, 1]]);
        assert!(
            resolver
                .result
                .read(cx)
                .value()
                .ends_with("between\nnew\nend\n")
        );
        window.click("use-ours-block", cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let resolver = dialog.read(cx).resolver.as_ref().unwrap();
        assert!(resolver.locations.is_empty());
        assert_eq!(
            resolver.result.read(cx).value().as_str(),
            format!("start\nold\n{between}new\nend\n")
        );
    });
}
