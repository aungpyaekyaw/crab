use super::{ChangeView, CommitPanel, DiffRequested, Group, data};
use gpui_kit::component::h_flex;
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription,
    TestAppContext, VisualTestContext, Window, div, px, size,
};
use gpui_kit::{
    base::Root,
    test::{TestQueryExt, TestWindowExt},
};

struct Review {
    panel: Entity<CommitPanel>,
    diff: Entity<ChangeView>,
    _subscription: Subscription,
}
impl Render for Review {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .child(div().w(px(240.)).h_full().child(self.panel.clone()))
            .child(div().flex_1().min_w_0().h_full().child(self.diff.clone()))
    }
}
#[gpui_kit::test]
fn panel_opens_correct_split_diff_and_refreshes_files(cx: &mut TestAppContext) {
    let directory = data::tests::repository();
    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(1000.), px(500.)), |window, cx| {
        let review = cx.new(|cx| {
            let panel = cx.new(|_| CommitPanel::new());
            panel.update(cx, |panel, cx| panel.set_directory(directory.0.clone(), cx));
            let diff = cx.new(ChangeView::new);
            let subscription = cx.subscribe(
                &panel,
                |this: &mut Review, _, request: &DiffRequested, cx| {
                    this.diff
                        .update(cx, |view, cx| view.open(request.clone(), cx));
                },
            );
            Review {
                panel,
                diff,
                _subscription: subscription,
            }
        });
        Root::new(review, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    cx.run_until_parked();
    for group in [Group::Staged, Group::Unstaged] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("commit-panel").visible());
            window
                .within(group.name())
                .click(("change-file", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("diff-title").value(),
                Some(format!("file.txt · {}", group.name()).as_str())
            );
            assert!(window.find("diff-body").visible());
            assert!(window.try_find("diff-error").is_none());
            let left = window.within(("old", 1usize)).find("source").bounds();
            let right = window.within(("new", 1usize)).find("source").bounds();
            assert!(left.right() <= right.left());
            let tree = window.debug_a11y_tree_json().unwrap();
            assert!(tree.contains(if group == Group::Staged {
                "original"
            } else {
                "working"
            }));
        })
        .unwrap();
    }
    std::fs::write(directory.0.join("new.txt"), "untracked\n").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("refresh-changes", cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Unstaged: new.txt").visible());
    })
    .unwrap();
}
