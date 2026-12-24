#[cfg(not(target_os = "macos"))]
use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    menu::DropdownMenu,
};
use gpui_kit::{
    component::{WindowExt, label::Label, v_flex},
    *,
};

actions!(
    crab,
    [
        OpenDirectory,
        NewWindow,
        SaveFile,
        Quit,
        ShowGitLog,
        ShowEditorLog,
        ShowCommitPanel,
        ShowSettings,
        ShowAbout,
        ShowCodex,
        ShowClaude,
        FormatDocument,
        FindInFile,
        ReplaceInFile,
        SearchProject
    ]
);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            },
            FindInFile,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-alt-f"
            } else {
                "ctrl-h"
            },
            ReplaceInFile,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-n"
            } else {
                "ctrl-shift-n"
            },
            NewWindow,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-i"
            } else {
                "ctrl-shift-i"
            },
            ShowCodex,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-j"
            } else {
                "ctrl-shift-j"
            },
            ShowClaude,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            ShowSettings,
            None,
        ),
        KeyBinding::new("alt-shift-f", FormatDocument, None),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-b"
            } else {
                "ctrl-b"
            },
            gpui_kit::component::input::GoToDefinition,
            Some("Input && mode == editor"),
        ),
        KeyBinding::new(
            "f12",
            gpui_kit::component::input::GoToDefinition,
            Some("Input && mode == editor"),
        ),
        KeyBinding::new(
            "shift-f12",
            gpui_kit::component::input::FindReferences,
            Some("Input && mode == editor"),
        ),
        KeyBinding::new(
            "alt-enter",
            gpui_kit::component::input::ToggleCodeActions,
            Some("Input && mode == editor"),
        ),
        KeyBinding::new(
            "ctrl-space",
            gpui_kit::component::input::ShowCompletions,
            Some("Input && mode == editor"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-0"
            } else {
                "alt-0"
            },
            ShowCommitPanel,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-9"
            } else {
                "alt-9"
            },
            ShowGitLog,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-o"
            } else {
                "ctrl-o"
            },
            OpenDirectory,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            SaveFile,
            None,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-q"
            },
            Quit,
            None,
        ),
    ]);
    cx.set_menus([
        Menu::new("Crab").items([
            MenuItem::action("Settings…", ShowSettings),
            MenuItem::action("About Crab", ShowAbout),
            MenuItem::separator(),
            MenuItem::action("Quit Crab", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Window", NewWindow),
            MenuItem::action("Open Project", OpenDirectory),
            MenuItem::action("Save", SaveFile),
            MenuItem::action("Format Document", FormatDocument),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Find…", FindInFile),
            MenuItem::action("Replace…", ReplaceInFile),
            MenuItem::action(
                "Go to Definition",
                gpui_kit::component::input::GoToDefinition,
            ),
            MenuItem::separator(),
            MenuItem::action("Search Everywhere…", SearchProject),
        ]),
        Menu::new("View").items([
            MenuItem::action("Git Log", ShowGitLog),
            MenuItem::action("Editor Log", ShowEditorLog),
            MenuItem::action("Commit", ShowCommitPanel),
            MenuItem::action("Codex", ShowCodex),
            MenuItem::action("Claude", ShowClaude),
        ]),
    ]);
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn menu_bar(cx: &App) -> impl IntoElement {
    div()
        .flex()
        .gap_1()
        .p_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            Button::new("app-menu")
                .ghost()
                .label("Crab")
                .dropdown_menu(|menu, _, _| {
                    menu.menu("Settings…", Box::new(ShowSettings))
                        .menu("About Crab", Box::new(ShowAbout))
                        .menu("Quit", Box::new(Quit))
                }),
        )
        .child(
            Button::new("file-menu")
                .ghost()
                .label("File")
                .dropdown_menu(|menu, _, _| {
                    menu.menu("New Window", Box::new(NewWindow))
                        .menu("Open Project", Box::new(OpenDirectory))
                        .menu("Save", Box::new(SaveFile))
                        .menu("Format Document", Box::new(FormatDocument))
                }),
        )
        .child(
            Button::new("edit-menu")
                .ghost()
                .label("Edit")
                .dropdown_menu(|menu, _, _| {
                    menu.menu("Find…", Box::new(FindInFile))
                        .menu("Replace…", Box::new(ReplaceInFile))
                        .menu(
                            "Go to Definition",
                            Box::new(gpui_kit::component::input::GoToDefinition),
                        )
                        .menu("Search Everywhere…", Box::new(SearchProject))
                }),
        )
        .child(
            Button::new("view-menu")
                .ghost()
                .label("View")
                .dropdown_menu(|menu, _, _| {
                    menu.menu("Git Log", Box::new(ShowGitLog))
                        .menu("Editor Log", Box::new(ShowEditorLog))
                        .menu("Commit", Box::new(ShowCommitPanel))
                        .menu("Codex", Box::new(ShowCodex))
                        .menu("Claude", Box::new(ShowClaude))
                }),
        )
}

pub(crate) fn show_about(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, window, _| {
        dialog
            .title("About Crab")
            .width((window.viewport_size().width - px(32.)).min(px(360.)))
            .child(
                v_flex()
                    .id("about-content")
                    .test_support()
                    .gap_2()
                    .p_2()
                    .child(Label::new("Crab").id("about-app-name").text_xl())
                    .child(
                        Label::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                            .id("about-version"),
                    ),
            )
    });
}
