# Crab

Getting tired of Electron wrapper and non-sense shenanigans in your editor? Use Crab. 
Crab or crap based on your preferences. Built with my sons ( Codex and Claude).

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

## License

Crab is licensed under the [MIT License](LICENSE). Vendored dependencies and
bundled fonts retain their own licenses and notices.
