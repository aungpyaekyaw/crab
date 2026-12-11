# Crab

A Rust desktop code editor built with [GPUI Kit](https://gpui-kit.com/).
It includes tabbed and split editing, project-wide search, an integrated terminal,
Git diffs and merge tools, JavaScript/TypeScript language services, and Codex and
Claude sidebars.

Rust (`.rs`) files have live Tree-sitter syntax highlighting using VS Code's
[Dark+ colors](https://github.com/microsoft/vscode/blob/main/extensions/theme-defaults/themes/dark_plus.json)
and its [base palette](https://github.com/microsoft/vscode/blob/main/extensions/theme-defaults/themes/dark_vs.json).
JavaScript/TypeScript retain the WebStorm Dark palette. Rust support currently
covers syntax coloring; rust-analyzer completion, diagnostics, and rustfmt are
not integrated. Try `src/editor/fixtures/sample.rs` to see the colors.

## Setup and run

Install stable Rust and the [GPUI platform prerequisites](https://gpui-kit.com/docs/installation/).
On macOS, install Xcode and its command-line tools. Git must be available on `PATH`
for Git features.

From the repository root, run a development build:

```sh
cargo run
```

For an optimized build:

```sh
cargo run --release
```

Choose **Open Project…** on the welcome screen or **File → Open Directory…** to
start editing.

Optional integrations require Node.js and the relevant language tools in the
project you are editing, or installed and authenticated Codex / Claude Code CLIs.
Configure executable paths and preferences in **Settings**.

In JavaScript/TypeScript files (including JSX/TSX), type a symbol or press
**Ctrl+Space**, then choose a completion to insert its import automatically.
For an unresolved symbol already in the file, place the caret on it and press
**Option+Enter** on macOS / **Alt+Enter** elsewhere to choose an import.
Both use the project's TypeScript language service and support Undo.

Hover a green/red gutter marker to preview the previous text for that change.
The read-only preview compares against Git HEAD, or saved text for non-Git files.

To build and open a macOS app bundle:

```sh
./build/mac/bundle.sh
open "target/release/Crab.app"
```

The bundle includes the red crab app icon and uses the version in `Cargo.toml`.
The source artwork and generation prompt are in [assets/icons](assets/icons/README.md).
Existing settings and recent projects remain in the original `tiny-editor` config directory.

## Project structure

```text
src/
├── main.rs, app.rs       # Entry point, initialization, and windows
├── workspace.rs         # Main layout and action routing
├── workspace/           # Welcome screen and workspace tests
├── menu.rs              # Menus and keyboard shortcuts
├── editor.rs, editor/   # Tabs, split panes, text editing, and file I/O
├── project/             # Project sidebar and file tree
├── search/              # Search Everywhere: names, paths, and contents
├── git/                 # History, staging, diffs, and merge resolution
├── terminal/            # Terminal sessions and dock
├── language_services/   # Language servers and formatting
├── codex/, claude/      # AI assistant panels and CLI connections
├── settings.rs, settings/ # Configuration and settings dialog
├── recent_projects.rs   # Persistent recent-project history
└── editor_log.rs        # Editor and language-service errors
assets/                  # App icon, bundled fonts, and licenses
build/mac/               # macOS app packaging
scripts/                 # Development helpers
vendor/gpui-terminal/    # Vendored terminal implementation
Cargo.toml               # Rust workspace and dependencies
```

Tests and fixtures live alongside their modules in `src/`;
`src/test_support.rs` provides shared test helpers.
