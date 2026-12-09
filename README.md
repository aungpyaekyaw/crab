# Tiny Editor

A Rust desktop editor built with [GPUI Kit](https://gpui-kit.com/).
Open a directory from the File menu to list its entries in the left Project panel.

## Run

Install stable Rust and the [platform prerequisites](https://gpui-kit.com/docs/installation/).
On macOS, install Xcode and its command-line tools.

```sh
cargo run
```

Choose **File → Open Directory…** (Cmd+O on macOS, Ctrl+O elsewhere).
The fixed left panel lists immediate folders and files, including hidden entries,
with folders first and names sorted alphabetically. The list scrolls when needed.
On macOS, File is in the system menu bar.

Close the window to quit. Folder expansion, file editing, and automatic refresh
are not implemented yet; reopen the directory to refresh its listing.

## Code structure

- `src/main.rs`: entry point and module declarations.
- `src/app.rs`: application initialization and window lifecycle.
- `src/menu.rs`: actions, keyboard shortcuts, and platform menus.
- `src/workspace.rs`: component composition, focus, and action routing.
- `src/editor.rs`: editor-area component, currently the welcome screen.
- `src/project/panel.rs`: project-panel state, directory picker, background loading, and rendering.
- `src/project/directory.rs`: filesystem reads and entry sorting, independent of the UI.

The project module exposes only `ProjectPanel`; its state and filesystem helpers
stay internal. Component tests live in `src/project/panel/tests.rs` and
`src/workspace/tests.rs`.

## Check

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

Tests check the panel layout at two window sizes and directory selection, listing,
cancellation, replacement, and read errors.
