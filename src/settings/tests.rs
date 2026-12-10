use super::{Config, Settings};
#[test]
fn saves_settings_and_preserves_external_or_invalid_changes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let mut settings = Settings::load(path.clone());
    let mut config = Config::default();
    config.tailwind.enabled = false;
    config.prettier.command = "/a path/prettier.cjs".into();
    settings.save(config).unwrap();
    let loaded = Settings::load(path.clone());
    assert!(!loaded.config.tailwind.enabled);
    assert_eq!(loaded.config.prettier.command, "/a path/prettier.cjs");
    std::fs::write(&path, "{ invalid json").unwrap();
    assert!(settings.save(Config::default()).is_err());
    let mut broken = Settings::load(path.clone());
    assert!(broken.error.is_some());
    assert!(broken.save(Config::default()).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{ invalid json");
}

#[gpui_kit::test]
fn settings_navigation_cancel_and_save(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{AppContext, base::Root, px, size, test::TestWindowExt};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::load(path.clone()));
        crate::language_services::init(cx);
    });
    let handle = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let workspace = cx.new(|cx| crate::workspace::Workspace::new(window, cx));
        Root::new(workspace, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(crate::menu::ShowSettings), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("service-settings-title").value(),
            Some("TypeScript")
        );
        window.click(("service-setting", 0usize), cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("service-settings-title").value(),
            Some("Prettier")
        );
        window.click("language-services-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find(("service-setting", 0usize)).is_none());
        window.click("language-services-toggle", cx);
        window.render_frame(cx);
        window.click(("service-setting", 3usize), cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("service-settings-title").value(),
            Some("Tailwind CSS")
        );
        window.click("service-enabled", cx);
        window.click("cancel-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!path.exists());
    cx.update(|cx| assert!(cx.global::<Settings>().config.tailwind.enabled));
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_action(Box::new(crate::menu::ShowSettings), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("service-setting", 3usize), cx);
        window.render_frame(cx);
        window.click("service-enabled", cx);
        window.click("codex-setting", cx);
        window.render_frame(cx);
        assert_eq!(window.find("service-settings-title").value(), Some("Codex"));
        window.click("codex-read-only", cx);
        window.click("claude-setting", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("service-settings-title").value(),
            Some("Claude")
        );
        window.click("claude-read-only", cx);
        window.click("save-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!cx.global::<Settings>().config.tailwind.enabled));
    let saved = Settings::load(path);
    assert!(!saved.config.tailwind.enabled);
    assert!(saved.config.codex.read_only);
    assert!(saved.config.claude.read_only);
    assert_eq!(saved.config.claude.executable, "claude");
}

#[gpui_kit::test]
fn native_path_picker_resolves_directories_and_cancel_keeps_selection(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{AppContext, ScrollDelta, base::Root, point, px, size, test::TestWindowExt};
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("settings.json");
    let bin = directory.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let node = bin.join(if cfg!(windows) { "node.exe" } else { "node" });
    std::fs::write(&node, "test runtime").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::load(config_path.clone()));
        crate::language_services::init(cx);
    });
    let handle = cx.open_window(size(px(1000.), px(900.)), |window, cx| {
        let view = cx.new(|cx| crate::workspace::Workspace::new(window, cx));
        Root::new(view, window, cx)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        super::open(Some(directory.path().into()), window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    for selection in [Some(directory.path().to_path_buf()), None] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click(("service-setting", 0usize), cx);
            window.scroll(
                "service-settings-content",
                ScrollDelta::Pixels(point(px(0.), px(-800.))),
                cx,
            );
            window.click(("node-path", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && options.directories && !options.multiple);
            selection.clone().map(|path| vec![path])
        });
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("save-settings", cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        Settings::load(config_path).config.node,
        node.display().to_string()
    );
}
