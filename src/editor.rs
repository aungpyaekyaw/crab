use gpui_kit::{
    component::{label::Label, v_flex},
    *,
};

#[derive(IntoElement)]
pub(crate) struct EditorArea;

impl RenderOnce for EditorArea {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        v_flex()
            .id("editor-area")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Label::new("Tiny Editor").text_2xl())
            .child(Label::new("A small place to write code."))
    }
}
