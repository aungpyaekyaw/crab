mod app;
mod editor;
mod menu;
mod project;
mod workspace;

#[cfg(test)]
mod test_support;

fn main() {
    app::run();
}
