use super::Workspace;
use crate::menu::{self, OpenDirectory};
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};

#[gpui_kit::test]
fn workspace_fills_the_window_after_resize(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });

    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let workspace = window.find("workspace");
            assert!(workspace.visible());
            assert_eq!(workspace.bounds().size, viewport);
            let panel = window.find("project-panel").bounds();
            let editor = window.find("editor-area").bounds();
            assert_eq!(panel.origin.x, workspace.bounds().origin.x);
            assert_eq!(panel.size.width, px(240.));
            assert_eq!(editor.origin.x, panel.right());
            assert_eq!(editor.right(), workspace.bounds().right());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn open_directory_action_reaches_project_panel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::init(cx);
    });
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_action(Box::new(OpenDirectory), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![env!("CARGO_MANIFEST_DIR").into()]));
    cx.run_until_parked();

    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Cargo.toml").visible());
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-o"
            } else {
                "ctrl-o"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
}
