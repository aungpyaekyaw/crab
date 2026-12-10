mod app;
mod claude;
mod codex;
mod editor;
mod editor_log;
mod git;
mod language_services;
mod menu;
mod project;
mod recent_projects;
mod search;
mod settings;
mod terminal;
mod workspace;

#[cfg(test)]
mod test_support;

fn main() {
    app::run();
}
