use std::{
    borrow::Cow,
    path::Path,
    sync::{Arc, Once},
};

use gpui_kit::{
    App,
    component::{
        Theme,
        highlighter::{HighlightTheme, LanguageRegistry},
    },
    rgb,
};

pub(crate) fn init(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!(
                "../../assets/fonts/JetBrainsMono-Regular.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../assets/fonts/JetBrainsMono-Italic.ttf"
            )),
            Cow::Borrowed(include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf")),
            Cow::Borrowed(include_bytes!(
                "../../assets/fonts/JetBrainsMono-BoldItalic.ttf"
            )),
        ])
        .expect("bundled JetBrains Mono fonts must be valid");
    let theme = Theme::global_mut(cx);
    theme.highlight_theme = Arc::new(
        serde_json::from_str::<HighlightTheme>(include_str!("webstorm-dark.json"))
            .expect("bundled WebStorm Dark palette must be valid"),
    );
    theme.caret = rgb(0xced0d6).into();
    theme.selection = rgb(0x214283).into();
    register_languages();
}

pub(super) fn language(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("js" | "mjs" | "cjs" | "jsx") => "javascript",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        _ => "plain",
    }
}

fn register_languages() {
    // shortcut: syntax colors only; semantic-token coloring can be layered on later.
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        let registry = LanguageRegistry::singleton();
        let typescript = registry.language("typescript").expect("enabled grammar");
        for name in ["javascript", "typescript", "tsx"] {
            let mut config = registry.language(name).expect("enabled grammar");
            // GPUI's TSX query only includes TypeScript-specific captures.
            let source = if name == "tsx" { &typescript } else { &config };
            let mut query = String::from(
                r#"
(escape_sequence) @string.escape
((comment) @comment.doc (#match? @comment.doc "^/\\*\\*"))
"#,
            );
            if name != "typescript" {
                query.push_str(include_str!("jsx-highlights.scm"));
            }
            query.push_str(
                &source
                    .highlights
                    .to_string()
                    .replace("@constant.builtin", "@keyword")
                    .replace("(this) @variable.builtin", "(this) @keyword")
                    .replace("(super) @variable.builtin", "(super) @keyword")
                    .replace(
                        "(predefined_type) @type.builtin",
                        "(predefined_type) @keyword",
                    )
                    .replace("(regex) @string.special", "(regex) @string.regex"),
            );
            config.highlights = query.into();
            registry.register(name, &config);
        }
    });
}
