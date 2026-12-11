use super::history::git;
use crate::language_services::indicator::{self, FileServices};
use gpui_kit::{
    component::{ActiveTheme, h_flex, label::Label},
    *,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) struct BranchBar {
    label: String,
    file_path: Option<PathBuf>,
    language_services: Option<FileServices>,
    _poll: Option<Task<()>>,
}

fn branch(directory: &Path) -> String {
    if git(directory, &["rev-parse", "--git-dir"]).is_err() {
        return "No Git repository".into();
    }
    if let Ok(name) = git(directory, &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
        return String::from_utf8_lossy(&name).trim().into();
    }
    git(directory, &["rev-parse", "--short", "HEAD"])
        .map(|hash| format!("Detached · {}", String::from_utf8_lossy(&hash).trim()))
        .unwrap_or_else(|_| "Branch unavailable".into())
}

impl BranchBar {
    pub fn new() -> Self {
        Self {
            label: "No project selected".into(),
            file_path: None,
            language_services: None,
            _poll: None,
        }
    }
    pub(crate) fn set_file_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.file_path != path {
            self.file_path = path;
            cx.notify();
        }
    }
    pub(crate) fn set_language_services(
        &mut self,
        services: Option<FileServices>,
        cx: &mut Context<Self>,
    ) {
        if self.language_services != services {
            self.language_services = services;
            cx.notify();
        }
    }
    pub fn set_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.label = "Reading branch…".into();
        self._poll = Some(cx.spawn(async move |this, cx| {
            loop {
                let directory = directory.clone();
                let label = cx
                    .background_executor()
                    .spawn(async move { branch(&directory) })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if this.label != label {
                            this.label = label;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        }));
        cx.notify();
    }
}

impl Render for BranchBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("status-bar")
            .test_support()
            .h(px(24.))
            .w_full()
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .overflow_hidden()
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tokens.sidebar)
            .child(
                Label::new(self.label.clone())
                    .id("current-branch")
                    .text_xs()
                    .truncate(),
            )
            .child(
                Label::new(
                    self.file_path
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                )
                .id("current-file-path")
                .text_xs()
                .flex_1()
                .min_w_0()
                .truncate(),
            )
            .children(self.language_services.as_ref().map(indicator::badge))
    }
}

#[cfg(test)]
mod tests {
    use super::branch;
    use crate::{git::tests::git, test_support::TestDirectory};
    #[test]
    fn shows_unborn_nested_detached_and_non_repository_states() {
        let directory = TestDirectory::new();
        assert_eq!(branch(&directory.0), "No Git repository");
        git(
            &directory,
            &["init", "--initial-branch=main", "--template="],
        );
        assert_eq!(branch(&directory.0), "main");
        git(&directory, &["commit", "--allow-empty", "-m", "First"]);
        std::fs::create_dir(directory.0.join("nested")).unwrap();
        assert_eq!(branch(&directory.0.join("nested")), "main");
        git(&directory, &["checkout", "--detach"]);
        assert!(branch(&directory.0).starts_with("Detached · "));
        git(&directory, &["checkout", "-b", "feature"]);
        assert_eq!(branch(&directory.0), "feature");
    }
}
