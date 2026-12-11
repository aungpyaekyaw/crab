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
    // Direct Cargo launches have no app bundle, so AppKit falls back to the
    // process name. Set it before GPUI starts AppKit or background threads.
    #[cfg(target_os = "macos")]
    objc2_foundation::NSProcessInfo::processInfo()
        .setProcessName(&objc2_foundation::NSString::from_str("Crab"));
    app::run();
}
