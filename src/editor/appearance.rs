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
    let mut palette = serde_json::from_str::<HighlightTheme>(include_str!("webstorm-dark.json"))
        .expect("bundled WebStorm Dark palette must be valid");
    let rust_palette = serde_json::from_str::<serde_json::Value>(include_str!("vscode-rust.json"))
        .expect("bundled VS Code Rust palette must be valid");
    let mut syntax = serde_json::to_value(&palette.style.syntax).unwrap();
    for (capture, slot) in RUST_CAPTURE_SLOTS {
        syntax[slot] = rust_palette[capture].clone();
    }
    palette.style.syntax = serde_json::from_value(syntax).expect("valid combined syntax palette");
    theme.highlight_theme = Arc::new(palette);
    theme.caret = rgb(0xced0d6).into();
    theme.selection = rgb(0x214283).into();
    register_languages();
}

pub(super) fn language(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("js" | "mjs" | "cjs" | "jsx") => "javascript",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("rs") => "rust",
        _ => "plain",
    }
}

fn register_languages() {
    // shortcut: syntax colors only; semantic-token coloring can be layered on later.
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        let registry = LanguageRegistry::singleton();
        let mut rust = registry.language("rust").expect("enabled Rust grammar");
        rust.highlights = rust_highlights().into();
        registry.register("rust", &rust);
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

// GPUI Kit 0.13 has a single global palette with a fixed set of capture slots.
// Reserve slots unused by our JS/TS queries for Rust, so split panes can render
// both palettes simultaneously while retaining Kit's incremental/background parser.
// Keep the query and palette expressed in meaningful Rust capture names, and
// translate only at the registry boundary. Replace this bridge when Kit supports
// per-language themes or arbitrary capture styles.
const RUST_CAPTURE_SLOTS: [(&str, &str); 11] = [
    ("keyword", "hint"),
    ("control", "preproc"),
    ("type", "enum"),
    ("function", "title"),
    ("variable", "primary"),
    ("constant", "variant"),
    ("string", "string.special"),
    ("escape", "string.special.symbol"),
    ("number", "predictive"),
    ("comment", "text.literal"),
    ("punctuation", "text.code.span"),
];

fn rust_highlights() -> String {
    let query = include_str!("rust-highlights.scm");
    let mut output = String::new();
    let mut parts = query.split('@');
    output.push_str(parts.next().unwrap());
    for part in parts {
        let end = part
            .find(|character: char| !character.is_ascii_alphanumeric() && character != '_')
            .unwrap_or(part.len());
        let capture = &part[..end];
        let slot = RUST_CAPTURE_SLOTS
            .iter()
            .find_map(|(name, slot)| (*name == capture).then_some(*slot))
            .expect("Rust captures must have a palette slot");
        output.push('@');
        output.push_str(slot);
        output.push_str(&part[end..]);
    }
    output
}
