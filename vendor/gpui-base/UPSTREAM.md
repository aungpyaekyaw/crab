# GPUI Base

Vendored from the crates.io `gpui-base` 0.13.0 package (Apache-2.0).
Upstream: https://github.com/longbridge/gpui-kit
Package source commit: `24bbe05a8345e463355792e6d070f2269aec2e7a`, `crates/base`.
Cargo metadata/cache markers and the package lockfile are omitted.

Crab's `[patch.crates-io]` points all GPUI Kit consumers at this copy.
It is excluded from workspace membership; Crab integration tests exercise
its patched behavior using the actual completion and code-action popovers.

Local changes:

- `src/input/editor/lsp/completions.rs`: optional asynchronous resolution hook
  for a selected completion, before insertion.
- `src/input/editor/lsp/overlay.rs`: resolve selected completions, reject stale
  or read-only responses, apply primary and additional edits together, and keep
  the caret after the completed symbol. Plain insertText replaces the prefix.
- `src/input/base/state.rs`: atomic batch edits that retain one caret and record
  the correct cursor state for Undo/Redo, plus a read-only accessor so rendering
  preserves an agent's edit lock.
- `src/input/editor/lsp/mod.rs`: apply in-document LSP edits as an atomic batch.
- `src/input/editor/lsp/code_actions.rs`: reject stale/read-only action menus.
- `src/input/base/element.rs`, `src/input/base/state.rs`, and
  `src/input/editor/decorations.rs`: expose visible gutter mark bounds from
  prepaint so the host can attach hover previews at the actual painted positions,
  including wrapped/folded lines and deletion boundaries.

These changes can be removed once an upstream release supports equivalent
completion resolution, additional edits, and atomic code-action application.
