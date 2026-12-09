mod app;
mod editor;
mod menu;
mod project;
mod terminal;
mod workspace;

#[cfg(test)]
mod test_support;

fn main() {
    app::run();
}
