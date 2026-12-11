use std::{
    fs::{self, OpenOptions},
    io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone)]
pub(crate) enum ProjectOperation {
    NewFile {
        directory: PathBuf,
        name: String,
    },
    Paste {
        directory: PathBuf,
        sources: Vec<PathBuf>,
    },
    Delete(PathBuf),
}

#[derive(Clone)]
pub(crate) struct ProjectOperationRequested {
    pub root: PathBuf,
    pub operation: ProjectOperation,
}

pub(crate) struct ProjectOperationFinished {
    pub root: PathBuf,
    pub deleted: Option<PathBuf>,
    pub created: Option<PathBuf>,
}

pub(super) fn new_file_path(directory: &Path, name: &str) -> io::Result<PathBuf> {
    let mut components = Path::new(name).components();
    if name.trim().is_empty()
        || name.contains(['/', '\\', '\0'])
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
    {
        return Err(io::Error::other(
            "Enter a filename without a directory path.",
        ));
    }
    let path = directory.join(name);
    if path.try_exists()? || fs::symlink_metadata(&path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "That name already exists.",
        ));
    }
    Ok(path)
}

impl ProjectOperationRequested {
    pub(super) fn run(&self) -> io::Result<Option<PathBuf>> {
        let root = self.root.canonicalize()?;
        match &self.operation {
            ProjectOperation::NewFile { directory, name } => {
                let directory = checked_directory(&root, directory)?;
                let path = new_file_path(&directory, name)?;
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?;
                Ok(Some(path))
            }
            ProjectOperation::Paste { directory, sources } => {
                let directory = checked_directory(&root, directory)?;
                for source in sources {
                    let name = source
                        .file_name()
                        .ok_or_else(|| io::Error::other("Cannot copy a filesystem root."))?;
                    if directory.starts_with(source.canonicalize()?) {
                        return Err(io::Error::other("Cannot paste a folder into itself."));
                    }
                    copy_entry(source, &directory.join(name)).map_err(|error| {
                        io::Error::new(error.kind(), format!("Could not paste {}: {error}. Any items already copied are kept; existing items are never overwritten.", source.display()))
                    })?;
                }
                Ok(None)
            }
            ProjectOperation::Delete(path) => {
                let parent = path
                    .parent()
                    .ok_or_else(|| io::Error::other("Cannot delete a filesystem root."))?;
                let parent = checked_directory(&root, parent)?;
                let name = path
                    .file_name()
                    .ok_or_else(|| io::Error::other("Invalid filename."))?;
                let path = parent.join(name);
                if path == root {
                    return Err(io::Error::other("Cannot delete the open project folder."));
                }
                if fs::symlink_metadata(&path)?.is_dir() {
                    fs::remove_dir_all(path)?;
                } else {
                    fs::remove_file(path)?;
                }
                Ok(None)
            }
        }
    }
}

fn checked_directory(root: &Path, directory: &Path) -> io::Result<PathBuf> {
    let directory = directory.canonicalize()?;
    if !directory.starts_with(root) || !directory.is_dir() {
        return Err(io::Error::other(
            "The destination is no longer a folder inside this project.",
        ));
    }
    Ok(directory)
}

fn copy_entry(source: &Path, destination: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir() {
        fs::create_dir(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        let mut input = fs::File::open(source)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        io::copy(&mut input, &mut output)?;
    } else {
        // shortcut: copy regular files and folders only; add link handling when links are needed.
        return Err(io::Error::other(
            "Pasting symbolic links and special files is not supported.",
        ));
    }
    fs::set_permissions(destination, metadata.permissions())
}

#[cfg(test)]
mod tests;
