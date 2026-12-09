use gpui_kit::component::{ActiveTheme, label::Label};
use gpui_kit::*;

struct TinyEditor;

impl Render for TinyEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("workspace")
            .test_support()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("Tiny Editor").text_2xl())
            .child(Label::new("A small place to write code."))
    }
}

fn main() {
    application()
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            init(cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(700.)),
                    cx,
                ))),
                window_min_size: Some(size(px(480.), px(320.))),
                ..Default::default()
            };

            let opening = open_window(options, cx, |window, cx| {
                window.set_window_title("Tiny Editor");
                cx.new(|_| TinyEditor)
            });
            cx.spawn(async move |_| {
                opening.await.expect("failed to open Tiny Editor window");
            })
            .detach();
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::TinyEditor;
    use gpui_kit::{AppContext, TestAppContext, base::Root, px, size, test::TestWindowExt};

    #[gpui_kit::test]
    fn workspace_fills_the_window_after_resize(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|_| TinyEditor);
            Root::new(view, window, cx)
        });

        for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
            cx.simulate_window_resize(handle.into(), viewport);
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let workspace = window.find("workspace");
                assert!(workspace.visible());
                assert_eq!(workspace.bounds().size, viewport);
            })
            .unwrap();
        }
    }
}
