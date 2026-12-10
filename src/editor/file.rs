use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_SAVE: AtomicU64 = AtomicU64::new(0);

pub(crate) struct TextFile {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
}

impl TextFile {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let path = path.canonicalize()?;
        if !fs::metadata(&path)?.is_file() {
            return Err(io::Error::other("Only regular text files can be opened."));
        }
        let text = fs::read_to_string(&path)?;
        if text.contains('\0') {
            return Err(io::Error::other("This file contains binary data."));
        }
        Ok(Self { path, text })
    }

    // shortcut: local file I/O is synchronous; use a serialized worker for large files or slow disks.
    pub(crate) fn save(&mut self, text: &str) -> io::Result<()> {
        if text == self.text {
            return Ok(());
        }
        let metadata = fs::symlink_metadata(&self.path)?;
        if !metadata.is_file() || metadata.permissions().readonly() {
            return Err(io::Error::other(
                "The file is no longer a writable regular file.",
            ));
        }
        if fs::read_to_string(&self.path)? != self.text {
            return Err(io::Error::other(
                "The file changed on disk. Your edits are kept in this tab; autosave has stopped to avoid overwriting those changes.",
            ));
        }

        let temporary = self.path.with_file_name(format!(
            ".tiny-editor-{}-{}.tmp",
            std::process::id(),
            NEXT_SAVE.fetch_add(1, Ordering::Relaxed),
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        let result = (|| {
            file.write_all(text.as_bytes())?;
            file.set_permissions(metadata.permissions())?;
            file.sync_all()?;
            // Check again after writing the replacement, before touching the original.
            if fs::read_to_string(&self.path)? != self.text {
                return Err(io::Error::other(
                    "The file changed on disk during save. Your edits are kept in this tab.",
                ));
            }
            fs::rename(&temporary, &self.path)
        })();
        drop(file);
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        self.text = text.to_owned();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
