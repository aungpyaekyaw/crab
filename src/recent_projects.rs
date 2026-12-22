use std::{collections::BTreeSet, fs, io::Write, path::PathBuf};

use gpui_kit::Global;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct RecentProjects {
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    codex_open: BTreeSet<PathBuf>,
    #[serde(skip)]
    pub error: Option<String>,
    #[serde(skip)]
    path: Option<PathBuf>,
}
impl Global for RecentProjects {}

impl RecentProjects {
    pub fn load(path: PathBuf) -> Self {
        let mut recent = Self {
            path: Some(path.clone()),
            ..Self::default()
        };
        match Self::read(&path) {
            Ok(saved) => {
                recent.paths = saved.paths;
                recent.codex_open = saved.codex_open;
            }
            Err(error) => recent.error = Some(format!("Could not load recent projects: {error}")),
        }
        recent
    }

    fn read(path: &std::path::Path) -> anyhow::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => {
                #[derive(serde::Deserialize)]
                #[serde(untagged)]
                enum Saved {
                    Legacy(Vec<PathBuf>),
                    Current(RecentProjects),
                }
                Ok(match serde_json::from_slice(&bytes)? {
                    Saved::Legacy(paths) => Self {
                        paths,
                        ..Self::default()
                    },
                    Saved::Current(saved) => saved,
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn remember(&mut self, directory: PathBuf) -> anyhow::Result<()> {
        let directory = directory.canonicalize()?;
        self.update(|saved| Self::promote(&mut saved.paths, directory))
    }

    pub fn codex_open(&self, directory: &std::path::Path) -> bool {
        self.codex_open.contains(
            &directory
                .canonicalize()
                .unwrap_or_else(|_| directory.to_path_buf()),
        )
    }

    pub fn set_codex_open(
        &mut self,
        directory: &std::path::Path,
        open: bool,
    ) -> anyhow::Result<()> {
        let directory = directory.canonicalize()?;
        self.update(|saved| {
            if open {
                saved.codex_open.insert(directory);
            } else {
                saved.codex_open.remove(&directory);
            }
        })
    }

    fn update(&mut self, change: impl FnOnce(&mut Self)) -> anyhow::Result<()> {
        let mut saved = self.clone();
        if let Some(path) = &self.path {
            let parent = path
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Invalid recent projects path"))?;
            fs::create_dir_all(parent)?;
            // Serialize updates from independent app instances before rereading history.
            let lock = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path.with_extension("lock"))?;
            lock.lock()?;
            saved = Self::read(path)?;
            change(&mut saved);
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&serde_json::to_vec_pretty(&saved)?)?;
            file.as_file().sync_all()?;
            file.persist(path)?;
        } else {
            change(&mut saved);
        }
        self.paths = saved.paths;
        self.codex_open = saved.codex_open;
        self.error = None;
        Ok(())
    }

    fn promote(paths: &mut Vec<PathBuf>, directory: PathBuf) {
        paths.retain(|path| path != &directory);
        paths.insert(0, directory);
        paths.truncate(20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_visibility_migrates_legacy_history_and_merges_project_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recent-projects.json");
        let first_project = dir.path().join("first");
        let second_project = dir.path().join("second");
        fs::create_dir(&first_project).unwrap();
        fs::create_dir(&second_project).unwrap();
        let legacy_paths = vec![first_project.canonicalize().unwrap()];
        fs::write(&path, serde_json::to_vec(&legacy_paths).unwrap()).unwrap();
        let mut first = RecentProjects::load(path.clone());
        let mut second = RecentProjects::load(path.clone());
        assert_eq!(first.paths, legacy_paths);
        assert!(!first.codex_open(&first_project));
        first
            .set_codex_open(&first_project.join("."), true)
            .unwrap();
        second.set_codex_open(&second_project, true).unwrap();
        first.remember(second_project.clone()).unwrap();
        let restored = RecentProjects::load(path.clone());
        assert!(restored.codex_open(&first_project));
        assert!(restored.codex_open(&second_project));
        assert_eq!(restored.paths.len(), 2);
        second.set_codex_open(&first_project, false).unwrap();
        let restored = RecentProjects::load(path);
        assert!(!restored.codex_open(&first_project));
        assert!(restored.codex_open(&second_project));
        assert_eq!(restored.paths.len(), 2);
    }

    #[test]
    fn history_persists_deduplicates_and_merges_updates_from_other_instances() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recent-projects.json");
        let mut first = RecentProjects::load(path.clone());
        let mut second = RecentProjects::load(path.clone());
        for index in 0..22 {
            let project = dir.path().join(format!("project-{index}"));
            fs::create_dir(&project).unwrap();
            first.remember(project).unwrap();
        }
        let project = dir.path().join("project-10");
        second.remember(project.join(".")).unwrap();
        let loaded = RecentProjects::load(path);
        assert_eq!(loaded.paths.len(), 20);
        assert_eq!(loaded.paths[0], project.canonicalize().unwrap());
        assert_eq!(
            loaded.paths[1],
            dir.path().join("project-21").canonicalize().unwrap()
        );
        assert_eq!(
            loaded
                .paths
                .iter()
                .filter(|p| **p == loaded.paths[0])
                .count(),
            1
        );
    }

    #[test]
    fn invalid_history_and_failed_opens_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recent-projects.json");
        fs::write(&path, "invalid json").unwrap();
        let mut recent = RecentProjects::load(path.clone());
        assert!(recent.error.is_some());
        assert!(recent.remember(dir.path().to_path_buf()).is_err());
        assert!(recent.set_codex_open(dir.path(), true).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid json");
        assert!(
            RecentProjects::default()
                .remember(dir.path().join("missing"))
                .is_err()
        );
    }
}
