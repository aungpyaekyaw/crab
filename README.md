# Tiny Editor

A Rust desktop editor built with [GPUI Kit](https://gpui-kit.com/).
Open a directory from the File menu to list its entries in the left Project panel.
The UI uses a dark theme with a tabbed text editor.

## Run

Install stable Rust and the [platform prerequisites](https://gpui-kit.com/docs/installation/).
On macOS, install Xcode and its command-line tools.

```sh
cargo run
```

Choose **File → Open Directory…** (Cmd+O on macOS, Ctrl+O elsewhere).
The fixed left panel shows an expandable file tree, including hidden entries,
with folders first and names sorted alphabetically. Click a folder to expand or
collapse it; its children load in the background when first expanded. Empty
folders and read errors appear inline. Collapse and expand a failed folder to retry.
Use arrow keys to navigate and expand folders, and Enter to open the selected file.
The tree scrolls when needed.
On macOS, File is in the system menu bar.

Click a file in the Project panel to open a tab. Opening it again selects the
existing tab. Each tab keeps its own text, selection, and undo history. The editor
supports multiline text, selection, clipboard operations, and undo/redo.

Edits autosave when the editor loses focus, including tab switches and leaving
the app window. **File → Save** (Cmd+S on macOS, Ctrl+S elsewhere) also saves the
active file. A dot beside the tab name marks unsaved changes. Closing a tab or
quitting saves first; save failures keep the affected tab open with an error.
Saves replace the file atomically and reject detected external changes rather
than overwriting them. Copy your edits elsewhere before resolving a disk conflict.

Only UTF-8 text files are supported. Local file I/O is synchronous for now, so
large files or slow disks may briefly pause the UI. Automatic directory refresh
is not implemented; reopen the project directory to refresh its tree.

## Code structure

- `src/main.rs`: entry point and module declarations.
- `src/app.rs`: application initialization and window lifecycle.
- `src/menu.rs`: actions, keyboard shortcuts, and platform menus.
- `src/workspace.rs`: component composition, focus, and action routing.
- `src/editor.rs`: tab management and active-document composition.
- `src/editor/document.rs`: text editor state, dirty indicators, and save-on-blur handling.
- `src/editor/file.rs`: text-file validation and atomic saves with conflict checks.
- `src/project/panel.rs`: project-panel state, directory picker, background loading, and rendering.
- `src/project/tree.rs`: lazy folder expansion, tree navigation, and nested file selection.
- `src/project/directory.rs`: filesystem reads and entry sorting, independent of the UI.

The project panel emits file-selection events; the workspace routes them to the
editor. Each document owns its editing state, while file operations stay separate
from UI code. Tests live alongside their modules; temporary-file fixtures are in
`src/test_support.rs`.

## Check

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

Tests cover layout, directory selection, folder expansion, nested file opening, editing, tabs, blur saves,
close protection, binary rejection, external changes, and file permissions.
