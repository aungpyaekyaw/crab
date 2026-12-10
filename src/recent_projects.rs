use std::{fs, io::Write, path::PathBuf};

use gpui_kit::Global;

#[derive(Default)]
pub(crate) struct RecentProjects {
    pub paths: Vec<PathBuf>,
    pub error: Option<String>,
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
            Ok(paths) => recent.paths = paths,
            Err(error) => recent.error = Some(format!("Could not load recent projects: {error}")),
        }
        recent
    }

    fn read(path: &std::path::Path) -> anyhow::Result<Vec<PathBuf>> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn remember(&mut self, directory: PathBuf) -> anyhow::Result<()> {
        let directory = directory.canonicalize()?;
        let mut paths = self.paths.clone();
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
            paths = Self::read(path)?;
            Self::promote(&mut paths, directory);
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&serde_json::to_vec_pretty(&paths)?)?;
            file.as_file().sync_all()?;
            file.persist(path)?;
        } else {
            Self::promote(&mut paths, directory);
        }
        self.paths = paths;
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
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid json");
        assert!(
            RecentProjects::default()
                .remember(dir.path().join("missing"))
                .is_err()
        );
    }
}
