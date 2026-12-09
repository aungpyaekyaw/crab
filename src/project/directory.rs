use std::{ffi::OsString, fs, io, path::Path};

pub(super) struct ProjectEntry {
    pub(super) name: OsString,
    pub(super) is_directory: bool,
}

pub(super) fn read_directory(path: &Path) -> io::Result<Vec<ProjectEntry>> {
    let mut entries = fs::read_dir(path)?
        .map(|entry| {
            let entry = entry?;
            Ok(ProjectEntry {
                name: entry.file_name(),
                is_directory: entry.file_type()?.is_dir(),
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then(a.name.cmp(&b.name))
    });
    Ok(entries)
}
