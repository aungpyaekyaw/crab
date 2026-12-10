use smol::{io::AsyncReadExt, stream::StreamExt};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub folder: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Match {
    pub entry: usize,
    pub line: Option<u32>,
    pub preview: Option<String>,
}

// shortcut: scan text files up to 1 MiB; use a streaming search for larger files if needed.
const MAX_CONTENT_BYTES: u64 = 1024 * 1024;

async fn content_match(root: &Path, entry: &Entry, query: &str) -> Option<(u32, String)> {
    let path = smol::fs::canonicalize(root.join(&entry.path)).await.ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let metadata = smol::fs::metadata(&path).await.ok()?;
    if !metadata.is_file() || metadata.len() > MAX_CONTENT_BYTES {
        return None;
    }
    let file = smol::fs::File::open(path).await.ok()?;
    let mut text = String::new();
    file.take(MAX_CONTENT_BYTES + 1)
        .read_to_string(&mut text)
        .await
        .ok()?;
    if text.len() as u64 > MAX_CONTENT_BYTES || text.contains('\0') {
        return None;
    }
    text.lines().enumerate().find_map(|(line, text)| {
        text.to_lowercase()
            .contains(query)
            .then(|| ((line + 1) as u32, text.trim().chars().take(200).collect()))
    })
}

pub(super) async fn index(root: &Path) -> (Vec<Entry>, usize) {
    let mut entries = Vec::new();
    let mut pending = vec![root.to_owned()];
    let mut unreadable = 0;
    while let Some(directory) = pending.pop() {
        let Ok(mut children) = smol::fs::read_dir(&directory).await else {
            unreadable += 1;
            continue;
        };
        while let Some(child) = children.next().await {
            let Ok(child) = child else {
                unreadable += 1;
                continue;
            };
            let Ok(kind) = child.file_type().await else {
                unreadable += 1;
                continue;
            };
            let path = child.path();
            // List symlinks without traversing them, avoiding cycles and leaving the project.
            let folder = kind.is_dir()
                || (kind.is_symlink()
                    && smol::fs::metadata(&path)
                        .await
                        .is_ok_and(|meta| meta.is_dir()));
            let name = child.file_name();
            if folder && (name.to_string_lossy().starts_with('.') || name == "node_modules") {
                continue;
            }
            if kind.is_dir() {
                pending.push(path.clone());
            }
            if folder || kind.is_file() || kind.is_symlink() {
                entries.push(Entry {
                    path: path.strip_prefix(root).unwrap().to_owned(),
                    folder,
                });
            }
        }
    }
    (entries, unreadable)
}

pub(super) fn query_parts(root: &Path, query: &str) -> (String, Option<u32>) {
    let query = query.trim();
    let (query, line) = query
        .rsplit_once(':')
        .and_then(|(path, line)| {
            line.parse::<u32>()
                .ok()
                .filter(|line| *line > 0)
                .map(|line| (path, Some(line)))
        })
        .unwrap_or((query, None));
    let query = Path::new(query)
        .strip_prefix(root)
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| query.to_owned());
    (
        query
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_lowercase(),
        line,
    )
}

pub(super) async fn matches(root: &Path, entries: &[Entry], query: &str) -> Vec<Match> {
    let content_query = query.trim().to_lowercase();
    let (query, line) = query_parts(root, query);
    let content_root = smol::fs::canonicalize(root)
        .await
        .unwrap_or_else(|_| root.to_owned());
    let mut matches = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if line.is_some() && entry.folder {
            continue;
        }
        let path = entry
            .path
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        if !path.contains(&query) {
            if !entry.folder
                && !content_query.is_empty()
                && let Some((line, preview)) =
                    content_match(&content_root, entry, &content_query).await
            {
                matches.push((
                    4,
                    path,
                    Match {
                        entry: index,
                        line: Some(line),
                        preview: Some(preview),
                    },
                ));
            }
            continue;
        }
        let name = entry
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let rank = if query.is_empty() {
            entry.path.components().count()
        } else if path == query || name == query {
            0
        } else if path.ends_with(&format!("/{query}")) {
            1
        } else if name.contains(&query) {
            2
        } else {
            3
        };
        matches.push((
            rank,
            path,
            Match {
                entry: index,
                line,
                preview: None,
            },
        ));
    }
    matches.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    matches.into_iter().map(|(_, _, result)| result).collect()
}

#[derive(Default)]
pub(crate) struct DoubleShift {
    pressed: Option<Instant>,
    previous: Option<Instant>,
}

impl DoubleShift {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, modifiers: gpui_kit::Modifiers, now: Instant) -> bool {
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            self.reset();
        } else if modifiers.shift {
            self.pressed.get_or_insert(now);
        } else if let Some(start) = self.pressed.take() {
            let quick = now.duration_since(start) <= Duration::from_millis(500);
            let double = quick
                && self
                    .previous
                    .is_some_and(|last| now.duration_since(last) <= Duration::from_millis(500));
            self.previous = if quick && !double { Some(now) } else { None };
            return double;
        }
        false
    }
}
