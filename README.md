# Tiny Editor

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

To build and open a macOS app bundle:

```sh
./build/mac/bundle.sh
open "target/release/Tiny Editor.app"
```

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
assets/                  # Bundled fonts and licenses
build/mac/               # macOS app packaging
scripts/                 # Development helpers
vendor/gpui-terminal/    # Vendored terminal implementation
Cargo.toml               # Rust workspace and dependencies
```

Tests and fixtures live alongside their modules in `src/`;
`src/test_support.rs` provides shared test helpers.
