# Tiny Editor

A Rust desktop editor built with [GPUI Kit](https://gpui-kit.com/).
The first milestone opens a resizable window with a themed welcome screen.

## Run

Install stable Rust and the [platform prerequisites](https://gpui-kit.com/docs/installation/).
On macOS, install Xcode and its command-line tools.

```sh
cargo run
```

Close the window to quit. Editing and file operations are not implemented yet.

## Check

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

The rendering test checks that the workspace fills the window at two sizes.
