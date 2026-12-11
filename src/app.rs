use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};

use crate::{menu, workspace::Workspace};

pub(crate) fn new_instance(directory: Option<&std::path::Path>) -> anyhow::Result<()> {
    let mut command = smol::process::Command::new(std::env::current_exe()?);
    if let Some(directory) = directory {
        command.current_dir(directory);
    }
    // The new window owns its own workspace and outlives the launching instance.
    command.reap_on_drop(true).spawn()?;
    Ok(())
}

pub(crate) fn run() {
    application()
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            crate::editor::init(cx);
            crate::settings::init(cx);
            // Share the pre-rename storage location with settings.
            if let Some(root) = dirs::config_dir() {
                cx.set_global(crate::recent_projects::RecentProjects::load(
                    root.join("tiny-editor/recent-projects.json"),
                ));
            }
            cx.set_window_appearance(Some(WindowAppearance::Dark));
            menu::init(cx);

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
                window.set_window_title("Crab");
                cx.new(|cx| Workspace::new(window, cx))
            });
            cx.spawn(async move |_| {
                opening.await.expect("failed to open Crab window");
            })
            .detach();
            cx.activate(true);
        });
}
