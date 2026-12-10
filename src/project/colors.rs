use gpui_kit::{Hsla, rgb};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FolderRole {
    Normal,
    Source,
    Resource,
    Test,
    Excluded,
}

impl FolderRole {
    fn for_path(path: &Path) -> Self {
        // shortcut: infer roles by directory names until explicit marked roots are supported.
        path.components()
            .map(|part| match part.as_os_str().to_str().unwrap_or("") {
                "src" | "source" | "app" | "lib" => Self::Source,
                "assets" | "resources" | "public" | "static" => Self::Resource,
                "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e" | "cypress" => Self::Test,
                "node_modules" | "node_module" | "vendor" | "target" | "build" | "dist" | "out"
                | "coverage" | ".git" | ".hg" | ".svn" | ".next" | ".nuxt" | ".output"
                | ".cache" | ".turbo" | ".venv" | "venv" | "__pycache__" => Self::Excluded,
                _ => Self::Normal,
            })
            .max()
            .unwrap_or(Self::Normal)
    }

    fn color(self) -> Hsla {
        rgb(match self {
            Self::Normal => 0xced0d6,
            Self::Source => 0x548af7,
            Self::Resource => 0xb589ec,
            Self::Test => 0x57965c,
            // Use the requested red for excluded folders instead of WebStorm's orange.
            Self::Excluded => 0xdb5c5c,
        })
        .into()
    }
}

// WebStorm Dark file-status colors; ordering resolves staged/unstaged overlaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FileStatus {
    ChangedDescendants,
    Ignored,
    Untracked,
    Modified,
    Renamed,
    Added,
    Deleted,
    Conflict,
}

impl FileStatus {
    fn color(self) -> Hsla {
        rgb(match self {
            Self::ChangedDescendants | Self::Modified => 0x6897bb,
            Self::Ignored => 0x848504,
            Self::Untracked => 0xd1675a,
            Self::Renamed => 0x3a8484,
            Self::Added => 0x629755,
            Self::Deleted => 0x6c6c6c,
            Self::Conflict => 0xd5756c,
        })
        .into()
    }
}

#[derive(Default, PartialEq)]
pub(super) struct TreeColors {
    paths: HashMap<PathBuf, FileStatus>,
}

impl TreeColors {
    pub fn read(directory: &Path) -> Self {
        let Ok(directory) = directory.canonicalize() else {
            return Self::default();
        };
        let Ok(status) = crate::git::changes::read_tree_status(&directory) else {
            return Self::default();
        };
        Self::from_status(&directory, status)
    }

    fn from_status(directory: &Path, status: crate::git::changes::Status) -> Self {
        let mut colors = Self::default();
        for change in status.changes {
            let kind = match change.status {
                'U' => FileStatus::Conflict,
                '!' => FileStatus::Ignored,
                '?' => FileStatus::Untracked,
                'A' | 'C' => FileStatus::Added,
                'R' => FileStatus::Renamed,
                'D' => FileStatus::Deleted,
                _ => FileStatus::Modified,
            };
            for (index, name) in std::iter::once(change.path)
                .chain(change.previous)
                .enumerate()
            {
                let path = status.root.join(name);
                if kind == FileStatus::Ignored && directory.starts_with(&path) {
                    colors.paths.insert(PathBuf::new(), kind);
                }
                let Ok(path) = path.strip_prefix(directory) else {
                    continue;
                };
                if index == 0 {
                    colors
                        .paths
                        .entry(path.to_owned())
                        .and_modify(|old| *old = (*old).max(kind))
                        .or_insert(kind);
                }
                if kind != FileStatus::Ignored {
                    for parent in path
                        .ancestors()
                        .skip(1)
                        .filter(|p| !p.as_os_str().is_empty())
                    {
                        colors
                            .paths
                            .entry(parent.to_owned())
                            .or_insert(FileStatus::ChangedDescendants);
                    }
                }
            }
        }
        colors
    }

    pub fn decoration(&self, path: &Path, folder: bool) -> (Option<Hsla>, Option<Hsla>) {
        let ignored = path
            .ancestors()
            .any(|p| self.paths.get(p) == Some(&FileStatus::Ignored));
        let role = if ignored && folder {
            FolderRole::Excluded
        } else {
            FolderRole::for_path(if folder {
                path
            } else {
                path.parent().unwrap_or(Path::new(""))
            })
        };
        let icon = folder.then(|| role.color());
        let label = if role == FolderRole::Excluded && folder {
            Some(role.color())
        } else {
            self.paths
                .get(path)
                .copied()
                .or(ignored.then_some(FileStatus::Ignored))
                .map(FileStatus::color)
                .or_else(|| (folder && role != FolderRole::Normal).then(|| role.color()))
        };
        (icon, label)
    }
}

#[cfg(test)]
mod tests;
