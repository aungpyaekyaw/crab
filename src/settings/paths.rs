use super::Service;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PathKind {
    Node,
    TypeScript,
    Service(Service),
    Codex,
    Claude,
}
impl PathKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Node => "Node.js executable",
            Self::TypeScript => "TypeScript runtime",
            Self::Service(service) => service.name(),
            Self::Codex => "Codex executable",
            Self::Claude => "Claude executable",
        }
    }
    fn command(self) -> &'static str {
        match self {
            Self::Node => {
                if cfg!(windows) {
                    "node.exe"
                } else {
                    "node"
                }
            }
            Self::Codex => {
                if cfg!(windows) {
                    "codex.cmd"
                } else {
                    "codex"
                }
            }
            Self::Claude => {
                if cfg!(windows) {
                    "claude.exe"
                } else {
                    "claude"
                }
            }
            Self::Service(service) => service.command(),
            Self::TypeScript => "typescript",
        }
    }
}

pub(super) fn typescript_package(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .take(4)
        .find(|dir| {
            std::fs::read_to_string(dir.join("package.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .is_some_and(|v| v["name"] == "typescript")
        })
        .map(Path::to_path_buf)
}

pub(super) fn resolve(kind: PathKind, selected: &Path) -> Result<PathBuf, String> {
    if kind == PathKind::TypeScript {
        for path in [
            selected.to_path_buf(),
            selected.join("typescript"),
            selected.join("node_modules/typescript"),
        ] {
            if let Some(package) = typescript_package(&path) {
                return Ok(package);
            }
        }
    } else if selected.is_file() {
        return Ok(selected.to_path_buf());
    } else if selected.is_dir() {
        for path in [
            selected.join(kind.command()),
            selected.join("bin").join(kind.command()),
            selected.join("node_modules/.bin").join(kind.command()),
        ] {
            if path.is_file() {
                return Ok(path);
            }
        }
        if let PathKind::Service(service) = kind {
            for package in [
                selected.to_path_buf(),
                selected.join("node_modules").join(service.package()),
            ] {
                if let Some(bin) = package_bin(&package, service.command()) {
                    return Ok(bin);
                }
            }
        }
    }
    Err(format!(
        "No {} found in {}. Choose its executable or installation directory.",
        kind.name(),
        selected.display()
    ))
}

fn package_bin(package: &Path, name: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(package.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    let bin = manifest["bin"]
        .as_str()
        .or_else(|| manifest["bin"][name].as_str())?;
    let path = package.join(bin);
    path.is_file().then_some(path)
}

fn children(path: PathBuf) -> Vec<PathBuf> {
    let mut result: Vec<_> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .take(256)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    result.sort();
    result.reverse();
    result
}

pub(super) fn discover(project: Option<PathBuf>) -> Vec<(PathKind, Vec<PathBuf>)> {
    let mut bins: Vec<_> = std::env::var_os("PATH")
        .as_deref()
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .collect();
    #[cfg(unix)]
    bins.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if let Some(home) = dirs::home_dir() {
        bins.extend([
            home.join(".volta/bin"),
            home.join(".local/bin"),
            home.join(".claude/local"),
        ]);
        let nvm = std::env::var_os("NVM_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".nvm"));
        bins.extend(
            children(nvm.join("versions/node"))
                .into_iter()
                .map(|v| v.join("bin")),
        );
        bins.extend(
            children(home.join(".asdf/installs/nodejs"))
                .into_iter()
                .map(|v| v.join("bin")),
        );
        for base in [
            home.join(".local/share/fnm"),
            home.join("Library/Application Support/fnm"),
        ] {
            bins.extend(
                children(base.join("node-versions"))
                    .into_iter()
                    .map(|v| v.join("installation/bin")),
            );
        }
    }
    #[cfg(windows)]
    for variable in ["ProgramFiles", "APPDATA", "NVM_HOME", "NVM_SYMLINK"] {
        if let Some(value) = std::env::var_os(variable) {
            let base = PathBuf::from(value);
            bins.extend([base.clone(), base.join("nodejs"), base.join("npm")]);
        }
    }
    let project = project.or_else(|| std::env::current_dir().ok());
    let mut packages: Vec<_> = project
        .iter()
        .flat_map(|root| root.ancestors())
        .map(|p| p.join("node_modules"))
        .collect();
    for bin in &bins {
        if let Some(parent) = bin.parent() {
            packages.push(parent.join("lib/node_modules"));
        }
        packages.push(bin.join("node_modules"));
    }
    let kinds = [
        PathKind::Node,
        PathKind::TypeScript,
        PathKind::Service(Service::Prettier),
        PathKind::Service(Service::TypeScript),
        PathKind::Service(Service::Eslint),
        PathKind::Service(Service::Tailwind),
        PathKind::Codex,
        PathKind::Claude,
    ];
    kinds
        .into_iter()
        .map(|kind| {
            let mut found = Vec::new();
            if let PathKind::Service(service) = kind {
                found.extend(
                    packages
                        .iter()
                        .filter_map(|p| package_bin(&p.join(service.package()), service.command())),
                );
            } else if kind == PathKind::TypeScript {
                found.extend(
                    packages
                        .iter()
                        .filter_map(|p| typescript_package(&p.join("typescript"))),
                );
            }
            if kind != PathKind::TypeScript {
                found.extend(
                    bins.iter()
                        .map(|p| p.join(kind.command()))
                        .filter(|p| p.is_file()),
                );
            }
            let mut seen = std::collections::HashSet::new();
            found.retain(|path| seen.insert(path.clone()));
            (kind, found)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_runtime_directories_and_project_packages() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join(PathKind::Node.command()), "").unwrap();
        assert_eq!(
            resolve(PathKind::Node, root.path()).unwrap(),
            bin.join(PathKind::Node.command())
        );
        let ts = root.path().join("node_modules/typescript");
        std::fs::create_dir_all(ts.join("lib")).unwrap();
        std::fs::write(
            ts.join("package.json"),
            r#"{"name":"typescript","version":"5.9.0"}"#,
        )
        .unwrap();
        std::fs::write(ts.join("lib/tsserver.js"), "").unwrap();
        assert_eq!(resolve(PathKind::TypeScript, root.path()).unwrap(), ts);
        assert_eq!(
            resolve(PathKind::TypeScript, &ts.join("lib/tsserver.js")).unwrap(),
            ts
        );
        assert!(resolve(PathKind::Codex, root.path()).is_err());
        assert!(
            discover(Some(root.path().into()))
                .into_iter()
                .any(|(kind, paths)| kind == PathKind::TypeScript && paths.contains(&ts))
        );
    }
}
