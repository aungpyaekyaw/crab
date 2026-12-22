# Agent project context

This file preserves the detailed README from before it was shortened, including
implemented features, architecture, setup, checks, and known limitations.
The current `README.md` contains the short project overview, setup, and structure.
Consult the source and Git history when these notes differ from the implementation.

## Recent progress

- Merge and cherry-pick resolvers show amber conflict markers beside line numbers
  in Current, Result, and Incoming. Clicking a marker selects that conflict for
  Use Block and moves all three panes to their corresponding lines, keeping focus
  in the clicked pane. Previous/Next also navigate all three panes. Markers update
  as result text changes and disappear when their conflict is resolved.

- Refresh, Close, Settings, Hide, Stop, and Send controls use icon buttons with
  hover labels and accessibility names. The application menu has About Tiny
  Editor directly below Settings, showing the app name and Cargo package version.

- JavaScript/TypeScript completions resolve the selected item and apply its
  symbol replacement and import edits together, with one Undo and correct caret
  placement. Module descriptions distinguish same-named exports. Option/Alt+Enter
  offers TypeScript import quick fixes at the caret. Stale, read-only, overlapping,
  and cross-file edits are rejected. GPUI Base 0.13.0 is vendored for completion
  resolution and atomic edit support; see `vendor/gpui-base/UPSTREAM.md`.

- Every Git Log commit has a Cherry-pick context menu. Merge commits offer parent
  selection. Clean picks commit automatically; conflicts use the existing
  three-pane resolver, Apply & Stage, and Complete Cherry-pick. Resolve
  cherry-pick… reopens pending picks, including after restart. Operations require
  a clean working tree, protect ignored local files, preserve the selected
  commit's author/message, and retain empty picks as empty commits. Only one
  commit is picked at a time; external rebase/revert/multi-commit sequences must
  be completed with Git. Use `git cherry-pick --abort` to abandon a pending pick.

- Normal editor tabs show green gutter bars for added lines and red boundary
  marks for removed lines, including unsaved changes against Git HEAD. Markers
  update on edits/undo; the Git baseline refreshes on open, focus, save, and
  workspace reload. Non-Git and ignored files compare against their saved text.
  Hover a marker to see the previous changed/deleted block in a read-only,
  scrollable code preview. Added lines explain that there is no previous text.
  The preview identifies Git HEAD or saved text as its baseline.

- Project folder context menus offer New File…, Paste, Delete, and Reveal in
  Finder (Explorer on Windows). File menus offer Delete and Reveal. The project
  header also offers New File and Paste; deleting the open project root is disabled.
  New File asks for a filename and opens the new file. Paste copies clipboard
  files/folders without overwriting, and rejects symbolic links/special files;
  copies completed before an error remain on disk. Delete is permanent and asks
  for confirmation. Operations save open buffers first, run in the background,
  and refresh the tree while preserving expanded folders.

- Search Everywhere now searches saved file contents, shows a preview and line
  number, and opens the first matching line. Name/path matches appear first.
- Search skips hidden directories and `node_modules` at every depth; hidden files
  such as `.env` remain searchable.
- The Codex panel keeps Send and Stop visible at narrow widths by truncating long
  status text and preventing the buttons from shrinking. A layout regression test
  covers idle and working states at normal and narrow panel sizes.
- The public README was shortened; its detailed content is preserved below.

---

# Crab

A Rust desktop editor built with [GPUI Kit](https://gpui-kit.com/).
The welcome screen offers **Open Project…** and your 20 most recently opened
projects, newest first. Click a recent project to reopen it; each entry shows its
folder name and full path. History persists across launches in `recent-projects.json`
beside the settings file. Missing or inaccessible folders show an error on the
welcome screen so you can choose another project.
Open a directory from the welcome screen or File menu to list its entries in the left Project panel.
The UI uses a dark theme with a tabbed text editor and a bottom terminal dock.

Switch the left sidebar to **Commit** to see **Staged** filenames in blue and
**Unstaged** filenames in red, including untracked files. **View → Commit** or
Cmd+0 on macOS / Alt+0 elsewhere also opens it. A partially staged file appears
in both groups. Click a file for a read-only side-by-side diff: staged changes
compare **HEAD → Index**, and unstaged changes compare **Index → Working tree**.
Deleted lines are red and added lines are green. Diffs open as separate tabs beside
normal files in the main editor; staged and unstaged diffs have distinct tabs.
Switch tabs to return to editing, or use **Close** to close a diff. The file list refreshes every two seconds while visible; use the diff's
**Refresh** button after external edits. Binary files and submodules display an
explanation instead of a text diff.

The bottom status bar shows the current Git branch and active file path, including
the file being reviewed in a diff tab. The branch updates after branch changes.
Detached HEAD shows its short commit ID; folders without Git show “No Git repository”.

Each changed file has a checkbox. Right-click a staged or unstaged file for
**Edit file** to open its working copy in a normal editor tab (unavailable for
missing files). Unstaged files also offer **Add to stage** and **Delete** (with confirmation). Right-click **Unstaged (count)** to stage only
checked files; the group checkbox selects all. Staged files and their group offer
**Unstage**, which preserves working files. Checkboxes select bulk actions;
**Commit** and **Commit & Push** commit **all staged changes** using the message
field. Unstaged edits are preserved. Push uses the repository's configured upstream;
if push fails after committing, the local commit is kept and the error is shown.
Git errors and hook failures keep the commit message for correction. Operations run
in the background, refresh the change list, and cannot overlap with Codex or merges.
The bottom **Git Log** tab shows a WebStorm-style commit graph for the opened
project (or the app's working directory before opening one). **View → Git Log**
and Cmd+9 on macOS / Alt+9 elsewhere open it. The log includes local and
remote-tracking branches, tags, commit subjects, authors, dates, and hashes.
Select a row or use Up/Down/Home/End to inspect the full message and changed files;
the hash button copies the full commit ID. Merge changes are compared with the
first parent. Renames appear as a deletion and an addition.

Git must be installed and available on PATH. History loads in the background,
shows the latest 1000 commits in date order (children before parents), and refreshes with **Refresh**
or when opening another project. Branch choices include only tips in the loaded
history. Graph lanes include only displayed commits and are rebuilt when filters
change, so hidden branches and parents outside the loaded history do not reserve space.
**Git Log settings → Long Edges** is off by default: long connections show endpoint
stubs and their hidden middle lanes are reused to keep the graph narrow. Enable it
to restore the full connections. The graph and details scroll; drag the divider
above the tool dock for more space. Switching tools preserves terminal sessions.
Right-click a commit with a local or remote-tracking branch label to open
**Branch 'name' → Merge 'name' into current-branch**. For example, **Branch
'origin/main'** merges the locally fetched remote tip into your checked-out local
branch. Each branch on that commit has its own submenu; the checked-out local
branch, tags, and symbolic aliases such as `origin/HEAD` are excluded. Detached
HEAD has no merge menu.
Open editor buffers save first, and Git requires a clean working tree and index,
including untracked files. Incoming paths are checked against ignored local files,
and branch tips are checked again before the merge starts.
Merges run in the background and use merge commits (`--no-ff`); a clean merge
completes automatically. Configure a Git user name and email before merging.

When conflicts occur, the merge dialog lists every unresolved file. Click a file
for a three-pane resolver: read-only **Current**, editable **Result**, and read-only
**Incoming**. The result starts with Git's automatic merge, including conflict
markers. Deletions/current conflict lines are red; additions/incoming conflict
lines are green. Result highlighting updates as you edit or accept a side.
**Use Block** accepts one side of the selected conflict while preserving
the rest; **Accept Left/Right** replaces the entire file. **Previous/Next** navigates
remaining conflict blocks. You can also edit the result directly. **Apply & Stage**
writes and stages that file only, and is unavailable while conflict markers remain.
**Complete Merge** commits once all files are resolved. Closing the dialog leaves
the merge in progress; **Resolve merge…** reopens it, including after restarting.
Use `git merge --abort` in the repository if you want to abandon a pending merge.

The resolver supports UTF-8 regular files, including add/add and modify/delete
conflicts. Binary files, symlinks, and submodules must be resolved with Git, followed
by **Refresh** in the conflict dialog. Changes made outside the resolver are checked
before applying. Open clean editor tabs and the project tree refresh after merge
operations; unsaved buffers are preserved. Nothing is fetched or pushed.

### Try a merge conflict

```sh
python3 scripts/create-merge-demo.py
```

Open `target/merge-conflict-demo` in the app, then open **Git Log**. Right-click
**Feature greeting and purple theme**, choose either `feat/feat-1` or `feat/feat-2`,
and merge into `main`. The two branch labels share one commit, and both produce
conflicts in `greeting.rs` and `settings.toml`; `feature-notes.txt` merges automatically.
The demo is isolated from this project's Git history. The script refuses to overwrite
an existing directory; pass a new path to create another copy.

## Run

Install stable Rust and the [platform prerequisites](https://gpui-kit.com/docs/installation/).
On macOS, install Xcode and its command-line tools.

Run these commands from the repository root.

**Debug build** — for development, with debug information and faster compilation:

```sh
cargo run
```

To build first and run the debug binary separately:

```sh
cargo build
./target/debug/crab
```

**Release build** — optimized for everyday use:

```sh
cargo run --release
```

To build first and run the release binary separately:

```sh
cargo build --release
./target/release/crab
```

`cargo run` builds the selected profile before launching it. Running a binary
directly uses the existing build; rebuild after changing the source. On Windows,
the binaries are `target\debug\crab.exe` and `target\release\crab.exe`.

### Generate a macOS release app

`cargo build --release` produces an executable. To package it as **Crab.app**,
run the following from the repository root on your Mac:

```sh
./build/mac/bundle.sh
```

Open the generated app:

```sh
open "target/release/Crab.app"
```

You can also double-click it in Finder or copy it to `/Applications`. Rerun
`./build/mac/bundle.sh` after source changes to update the executable inside the app.
The bundle version is read from `Cargo.toml` automatically.

This creates a bundle for your build machine's architecture with an ad hoc signature
for local use. This recipe does not include Developer ID signing or notarization
for distribution. The red crab icon comes from `assets/icons/crab.png`;
`build/mac/icon.sh` generates all standard and Retina sizes and packages `Crab.icns`.

### Open a project

Choose **File → Open Directory…** (Cmd+O on macOS, Ctrl+O elsewhere).
Drag the right edge of the Project/Commit sidebar to resize it. Both panels
support horizontal scrolling and show full filenames; use the bottom scrollbar
or a horizontal trackpad gesture. The Project panel shows an expandable file tree, including hidden entries,
with folders first and names sorted alphabetically. Click a folder to expand or
collapse it; its children load in the background when first expanded. Empty
folders and read errors appear inline. Collapse and expand a failed folder to retry.
Use arrow keys to navigate and expand folders, and Enter to open the selected file.
Folder icons and names use WebStorm-inspired roles: blue for sources (`src`,
`source`, `app`, `lib`), green for tests (`tests`, `specs`, `e2e`, `cypress`),
purple for resources (`assets`, `resources`, `public`, `static`), and red for
dependency, metadata, build, and cache folders (`node_modules`, `.git`, `target`,
`dist`, and similar directories). Roles carry into nested folders; exclusions
take priority. Other folders use neutral icons.

In Git projects, names use WebStorm Dark status colors: blue for modified files
and folders containing changes, green for added/copied files, teal for renames,
soft red for untracked files, red for conflicts, and olive for ignored files.
Ignored folders stay red. Status colors refresh in the background every two seconds;
folder icons keep their role colors. The palette follows JetBrains' [folder categories](https://www.jetbrains.com/help/webstorm/configuring-project-structure.html)
and [file-status colors](https://www.jetbrains.com/help/webstorm/adding-files-to-version-control.html),
with the requested red replacing orange for excluded folders.
Roles are inferred from names and Git ignore rules; these visual hints do not
change indexing or language-service behavior, and explicit marked-root settings
are not yet supported.
The tree scrolls when needed.
On macOS, File is in the system menu bar.
**File → New Window** (Cmd+Shift+N on macOS, Ctrl+Shift+N elsewhere) starts an
independent application instance. Each instance has its own project, tabs, terminals,
and Codex connection; closing one leaves the others running. On macOS, you can also
launch another copy with `open -n "target/release/Crab.app"`. Settings are shared
on disk; stale settings saves and conflicting file edits are rejected instead of
silently overwriting another instance's changes.

The bottom dock starts its first interactive login shell after you open a project
directory. Before then, no shell runs and **+** is disabled. Click **+** to add a terminal;
each session appears as a header tab before **+**, with its own
close button. Tabs scroll horizontally when needed and keep their shell and
output when you switch sessions. Drag the divider above the dock to resize it. Terminals
support ANSI colors, scrollback, text selection, copy/paste, Tab completion,
arrow keys, and Ctrl+C. Copy/paste uses Cmd+C/V on macOS and Ctrl+Shift+C/V elsewhere.
New shells start in the selected project directory. Existing shells keep their working
directories. The **×** button stops that terminal's shell; exited sessions keep
their output until closed. Sessions are not restored after quitting the app.

Click a file in the Project panel to open a tab. Opening it again selects the
existing tab. Each tab keeps its own text, selection, and undo history. The editor
supports multiline text, selection, clipboard operations, and undo/redo.
Right-click a main editor tab to **Close All**, **Close Other Tabs**, **Close Tabs
to the Left**, or **Close Tabs to the Right**. These actions apply within the
clicked tab's pane, include file and diff tabs, save edits before closing, and
stop if a file cannot be saved. **Split Right**, **Split Left**, **Split Top**, and
**Split Bottom** move the clicked tab into a new pane on that side, preserving its
buffer and undo history. Drag the divider to resize panes, or split again for a
nested layout. Click a pane to direct newly opened files and editor commands to
it. Closing a pane's last tab removes that pane.

**Edit → Find…** (Cmd+F on macOS, Ctrl+F elsewhere) searches the active file.
**Edit → Replace…** (Cmd+Option+F / Ctrl+H) adds Replace and Replace All. Each file
keeps its search state; replacements support Undo and respect read-only mode.

Press **Shift twice** quickly, or choose **Edit → Search Everywhere…**, to open
the centered project search. It matches file/folder names, paths, and saved file
contents case-insensitively. Hidden directories (names starting with `.`) and
`node_modules` directories are excluded at every depth. Hidden files and other
Git-ignored entries are searchable. Eight result rows fit at once; scroll or use
Up/Down for more. Enter or a click opens a file; selecting a folder searches
inside that folder. Escape closes the popup and restores focus.
Enter a path such as `/src/test/example.ts:54` to open a matching file at line 54.
Absolute paths within the project and matching subpaths are supported; lines
beyond the end of a file go to its last line. Name/path matches appear first,
followed by content matches showing the first matching line and a text preview;
opening a content match jumps to that line. Content search reads UTF-8 text files
up to 1 MiB and skips binary, unreadable, and external symbolic-link targets.
Symbolic-link directories are listed but not traversed.

The code editor uses bundled **JetBrains Mono** (14 px, 1.2 line height) and the
WebStorm **Dark** palette: orange keywords, green strings, teal numbers, blue
functions, purple properties, muted comments, and gold JSX tags. JavaScript
(`.js`, `.jsx`, `.mjs`, `.cjs`), TypeScript (`.ts`, `.mts`, `.cts`), and TSX (`.tsx`)
are detected by extension and highlighted with Tree-sitter as you edit. Other
files remain plain text. Try the three samples in `src/editor/fixtures`.

Colors come from JetBrains' [Dark scheme source](https://github.com/JetBrains/intellij-community/blob/master/platform/platform-resources/src/themes/expUI/expUI_darkScheme.xml),
also checked against WebStorm 2026.3.0.1's bundled scheme; see its
[color scheme documentation](https://www.jetbrains.com/help/webstorm/configuring-colors-and-fonts.html).
The font is [JetBrains Mono v2.304](https://github.com/JetBrains/JetBrainsMono/tree/v2.304),
distributed with its SIL Open Font License in `assets/fonts/OFL.txt`.
This matches the syntax palette; project-aware semantic coloring is not implemented.

### Language services and settings

Open **Crab → Settings…** (Cmd+, on macOS, Ctrl+, elsewhere).
The sidebar's **Language Services** chevron expands **Prettier**, **TypeScript**,
**ESLint**, and **Tailwind CSS**. Each page has an enable switch and an optional
executable path; the Node.js executable is shared. Every path input has a dropdown
of detected installations and a **…** button for the native file/directory picker.
Choose an executable, an installation directory, or a tool's package directory;
Cancel keeps the existing value. Manual entry remains available. Runtime discovery
checks the open project's `node_modules`, PATH, common system locations, and nvm,
fnm, asdf, and Volta installations without executing the candidates.

The TypeScript page also has a **TypeScript runtime / package** selector. Choose a
`typescript` package directory or one of its files; the editor resolves the package.
TypeScript 5/6 runs through `typescript-language-server` using the selected package;
TypeScript 7+ starts that package's native server. Leave it empty for automatic
project detection. **Save** persists settings and
restarts services for open files. **Cancel** discards changes.

JavaScript, JSX, TypeScript, and TSX files get TypeScript and Tailwind completions
and hover documentation, plus inline diagnostics from TypeScript, ESLint, and
Tailwind. Type to see suggestions or press Ctrl+Space. **File → Format Document**
(Alt+Shift+F) runs Prettier with the current buffer and the file's project configuration.
Formatting is undoable and refuses to replace edits made while Prettier was running.
It follows the editor's normal save behavior; there is no format-on-save option yet.

Install Node.js and the tools in the project you are editing, for example:

```sh
npm install --save-dev typescript typescript-language-server prettier eslint vscode-langservers-extracted @tailwindcss/language-server
```

Use your project's existing TypeScript, ESLint, and Tailwind versions and configuration.
Tailwind also needs the project's `tailwindcss` package and its CSS entry point/config;
ESLint needs an `eslint.config.*` file (and the appropriate TypeScript parser/plugin
to lint TS/TSX). Crab looks in the nearest project's and its ancestors'
`node_modules`, then PATH; it never downloads tools automatically. TypeScript 7+
uses its native LSP server; older TypeScript uses `typescript-language-server`.
Prettier uses its CLI because it is a formatter, not an LSP server.

For a GUI-launched app that cannot find Node.js, set its absolute executable path
in Settings. Tool overrides accept executable paths or `.js`/`.mjs`/`.cjs` entry
files without shell arguments. JavaScript entry files run with the configured Node.js.
The bottom **Editor Log** tab (also **View → Editor Log**) collects language-service,
formatting, and file open/save/reload errors with service and file/project context.
New errors reveal the log without taking keyboard focus. Entries are newest first,
scrollable, and retained for the session (up to 500); **Clear** removes the history.
Repeated service failures are logged once until the error changes or services restart.
Inline code diagnostics stay in the editor. Service status also appears on its
settings page; save Settings to retry after installing or repairing a tool.
Tools and project configurations execute locally, so open projects you trust.

Settings are stored in the OS config directory: `~/Library/Application Support/tiny-editor/settings.json`
on macOS, `$XDG_CONFIG_HOME/tiny-editor/settings.json` (normally `~/.config`) on Linux,
and `%APPDATA%\tiny-editor\settings.json` on Windows. The legacy directory name is
preserved so the Crab rename keeps existing settings and recent projects. Malformed or externally changed
settings files are preserved and reported instead of overwritten.
**Edit → Go to Definition** (Cmd+B on macOS, Ctrl+B elsewhere, or F12) jumps to
the symbol under the caret in JavaScript, JSX, TypeScript, and TSX files. It uses
the TypeScript language service and opens the target file in an editor tab, reusing
an existing tab and its live buffer when available. If the server returns multiple
definitions, the first is opened. File targets are supported; unsupported URIs
and request/open errors are reported in Editor Log. Responses are discarded if
the source text, caret, or focus changes while the request is running.
This first integration does not include rename or ESLint quick fixes.

### Codex

Open a project, then **View → Codex** (Cmd+Shift+I on macOS, Ctrl+Shift+I elsewhere).
Codex and Claude have separate tabs in a shared, resizable right sidebar, like
Project and Commit on the left. Switching tabs preserves each conversation and
the sidebar width. Opening the panel automatically connects to the locally installed
`codex app-server` over stdio. Reopening it refreshes account and model information while keeping the
conversation; running tasks are left alone. **Connect** retries a failed connection.
Existing Codex CLI authentication is reused; **Sign in** opens Codex's browser
sign-in flow. **Settings → Codex** configures the executable, default model, and
read-only workspace mode. If a GUI launch cannot find `codex`, enter its absolute
executable path. The integration was tested with Codex CLI **0.174.0**; install a
recent CLI with the [official setup instructions](https://developers.openai.com/codex/cli).
For npm/nvm installations, use the `bin/codex` path returned by `command -v codex`.
Crab includes that directory in the child process's PATH so the launcher
can find its Node.js runtime when opened from Finder. Startup failures include
the process exit status and the last 8 KB of stderr in the sidebar.

Send a task to stream replies, command output, and file changes in the sidebar.
When Codex requests user input, a dedicated form replaces the transcript and
composer until answered. Select an option or enter a custom answer when offered,
then choose **Submit answers**. Every question must be answered; long forms scroll
while Submit stays visible. Multiple requests queue, and resolved or interrupted
requests are dismissed automatically. Secret answers use masked inputs.
Replies render as selectable Markdown, and new or resumed chats request low
response verbosity. Progress, plans, commands, and file changes appear as compact
rows; expand a row to inspect its output. Approvals and errors remain visible.
**Attach file** opens a file picker for a text file, even without an editor tab open.
**Attach selection / file** includes the selected text, or the active file if
nothing is selected (up to 64 KB). Codex also has project-directory context.
The model menu uses models returned by App Server. **History** lists this editor's
recent chats for the project; selecting one resumes it. **New chat** starts fresh.
**Stop** interrupts the current task; **Disconnect** terminates this client’s server.
Hiding the sidebar keeps a running task active.
Drag the Codex panel's left divider to resize it; its width is kept when hidden
and reopened. Project paths and account details are omitted from the panel header.

Codex may edit the project by default. Broader access uses App Server approval
requests, displayed with **Allow once** and **Deny**. Read-only mode applies to the
next task. Open buffers save before sending; project editors temporarily become
read-only while a task runs, and clean tabs and project files refresh afterward.
**Review changes** opens the turn's side-by-side red/green diff. Changes are already
on disk: review does not apply or revert them. The existing Commit panel also shows
the current working-tree changes. Avoid concurrent edits from other tools during
an agent task. Failed saves and external modifications are reported and preserved.

This is a native local App Server client, not the VS Code extension.
The sidebar retains the latest 500 items, clips very large outputs, and
loads up to 50 recent turns when resuming paginated history. It lists the latest
100 project conversations before filtering for this editor. MCP elicitation forms
are declined with an explanation; cloud tasks and image attachments are not included.
Codex manages credentials; Crab does not copy or store authentication tokens.

Protocol reference: [Codex App Server](https://developers.openai.com/codex/app-server).

### Claude

Open a project, then **View → Claude** (Cmd+Shift+J on macOS, Ctrl+Shift+J elsewhere).
The panel starts the locally installed [Claude Code](https://code.claude.com/docs) CLI in the
project directory and talks to it over stdio with its stream-json protocol, the same one the
Claude Agent SDKs use. Select the **Claude** tab to switch from Codex; only one agent
can work at a time. **Settings → Claude** configures the executable, default model, and read-only
mode. If a GUI launch cannot find `claude`, enter its absolute path (`command -v claude`).
By default the panel uses the Anthropic account Claude Code is signed in to (Claude
subscription or Console), even if the shell that started Crab exports Amazon Bedrock,
Google Vertex AI, or Microsoft Foundry settings: it removes variables such as
`CLAUDE_CODE_USE_BEDROCK`, `AWS_BEARER_TOKEN_BEDROCK`, and `ANTHROPIC_MODEL` from the CLI's
environment. Turn on **Use Bedrock / Vertex / Foundry from the environment** in Settings → Claude
to pass them through instead. **Connect** checks `claude auth status` first; if the CLI is not
signed in, **Sign in** runs `claude auth login`, which opens the browser, and connects when it
finishes. Claude Code stores the credentials; Crab does not copy or store tokens.
The CLI retries failed requests for a while without reporting them, so after 20 seconds without
output the status line says so; authentication, billing, and rate-limit failures are explained
in the panel.

Send a task to stream replies; tool calls (commands, reads, edits, searches, subagents) appear
as compact rows that expand to show their input and output. By default Claude may edit files
in the project (`acceptEdits`); commands and other tools ask for approval with **Allow once**
and **Deny**. **Read-only (plan mode)** lets Claude read and propose a plan, then ask before it
starts editing; it applies to the next task. Claude's multiple-choice questions appear as a
form. **Attach file** and **Attach selection / file** work as in the Codex panel. The model menu
lists the models the CLI reports. **New chat** starts a fresh CLI session; **Stop** interrupts
the current task; **Disconnect** stops the CLI and any commands it started.

As with Codex, open buffers save before sending, project editors are read-only while a task
runs, and clean tabs, the project tree, and the Commit panel refresh afterward. Review edits in
the Commit panel. Previous Claude sessions are not listed in the panel yet; resume them with
`claude --resume` in the Terminal tab. Tested with Claude Code **2.1.76**.

Edits autosave when the editor loses focus, including tab switches and leaving
the app window. **File → Save** (Cmd+S on macOS, Ctrl+S elsewhere) also saves the
active file. A dot beside the tab name marks unsaved changes. Closing a tab or
quitting saves first; save failures keep the affected tab open with an error.
Saves replace the file atomically and reject detected external changes rather
than overwriting them. Copy your edits elsewhere before resolving a disk conflict.

Only UTF-8 text files are supported. Local file I/O is synchronous for now, so
large files or slow disks may briefly pause the UI. The tree refreshes after merge
operations; for other external changes, reopen the project directory.

## Code structure

- `src/main.rs`: entry point and module declarations.
- `src/app.rs`: application initialization and window lifecycle.
- `src/menu.rs`: actions, keyboard shortcuts, and platform menus.
- `src/workspace.rs`: component composition, focus, and action routing.
- `src/git/mod.rs`: Git log panel, background loading, commit selection, and details.
- `src/git/history.rs`: read-only Git commands and commit/file parsing.
- `src/git/graph.rs`: branch-lane layout for the commit graph.
- `src/git/changes/`: Commit sidebar, Git status/snapshots, and split change viewer.
- `src/git/merge.rs`: guarded merge operations, index snapshots, and conflict parsing.
- `src/git/merge/dialog.rs`: conflict list and three-pane file resolver.
- `src/git/merge/highlight.rs`: red/green line decorations for the resolver.
- `scripts/create-merge-demo.py`: reproducible two-branch conflict repository.
- `src/editor.rs`: tab management and active-document composition.
- `src/editor/document.rs`: text editor state, dirty indicators, and save-on-blur handling.
- `src/editor/appearance.rs`: bundled font, editor palette, and JS/TS/TSX grammar setup.
- `src/editor/file.rs`: text-file validation and atomic saves with conflict checks.
- `src/settings.rs` and `src/settings/dialog.rs`: persisted language-service settings and dialog.
- `src/language_services/`: shared LSP processes, document synchronization, completion/hover,
  diagnostics, UTF-16 conversion, and Prettier formatting.
- `src/codex/`: local App Server transport, streamed conversation state, approvals,
  and the native Codex sidebar.
- `src/claude/`: Claude Code CLI stream-json transport, conversation state, tool
  approvals and questions, and the native Claude sidebar.
- `src/project/panel.rs`: project-panel state, directory picker, background loading, and rendering.
- `src/project/tree.rs`: lazy folder expansion, tree navigation, and nested file selection.
- `src/project/directory.rs`: filesystem reads and entry sorting, independent of the UI.
- `src/terminal/dock.rs`: terminal list, active session, and add/close actions.
- `src/terminal/session.rs`: asynchronous shell startup, terminal view, status, and cleanup.
- `vendor/gpui-terminal`: pinned terminal emulator and PTY implementation; provenance
  and the GPUI compatibility change are documented in `UPSTREAM.md`.

The project panel emits file-selection events; the workspace routes them to the
editor. Each document owns its editing state, while file operations stay separate
from UI code. Tests live alongside their modules; temporary-file fixtures are in
`src/test_support.rs`.

## Check

```sh
cargo fmt -p crab --check
cargo test --workspace
cargo clippy --all-targets -- -D warnings
```

Tests cover native path selection/cancellation, runtime discovery, TypeScript runtime selection, sidebar resizing, horizontal scrolling, layout, directory selection, folder expansion, nested file opening, editing, tabs, blur saves,
close protection, binary rejection, external changes, file permissions, terminal sessions,
shell startup failures, and real PTY output, resizing, and exit status. Git tests cover
branch and merge layouts, real repository history, changed files, keyboard selection,
refresh, project switching, narrow layouts, and accessibility rendering. Merge tests
exercise real conflicting and clean merges, dirty/stale-state rejection, external edits,
custom conflict markers, deletion and binary cases, branch submenus, staged resolutions,
resuming a merge, and refreshing editor buffers and project files.
Change-view tests cover staged/unstaged snapshots, untracked files, renames,
deletions, unborn branches, binary rejection, stale selections, split rendering,
and resolver line colors.

Language-service tests cover protocol framing, Unicode positions, settings navigation,
cancel/save, and protection of external settings changes. To run the optional test
against real npm tools in an isolated, disposable demo directory:

```sh
npm install --prefix target/lsp-demo --no-audit --no-fund typescript typescript-language-server @tailwindcss/language-server tailwindcss prettier eslint@9 vscode-langservers-extracted
cargo test -p crab language_services::tests::real_ -- --ignored
```

These tests write sample files/configurations only under `target/lsp-demo` and check
completion through the editor popup, diagnostics after an unsaved edit, Tailwind hover,
and Prettier output. Close demo files in the editor before rerunning the tests.
Open that directory in the editor to try the services interactively.

Codex tests cover JSONL framing, server exit, streamed events, approval denial,
interruption, settings, editor locks, and sidebar layout. The deterministic test
peer uses Python 3 on Unix. An optional live smoke test requires an installed,
signed-in CLI and sends one minimal read-only prompt from a temporary directory:

```sh
cargo test -p crab codex::tests::real_app_server_turn -- --ignored
```

Claude tests cover the CLI arguments, JSONL framing, process exit, streamed replies and tool
rows, approval denial, interruption, permission-mode changes, questions, settings, and sidebar
layout, using a deterministic Python 3 stand-in for the CLI. An optional live smoke test needs
an installed, signed-in Claude Code CLI and sends one minimal prompt from a temporary directory:

```sh
cargo test -p crab claude::tests::real_cli_turn -- --ignored
```
