use crate::settings::{Config, Service, Settings};
use anyhow::{Context, Result, bail};
use gpui_kit::{App, Global};
use serde_json::{Value, json};
use smol::{future::FutureExt, io::AsyncWriteExt};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
mod client;
mod definitions;
mod imports;
pub(crate) mod indicator;
mod providers;
mod references;
pub(crate) use providers::Provider;
pub(crate) use providers::editor_range;

#[derive(Default)]
struct Pool {
    servers: HashMap<(PathBuf, Service, String), Weak<Server>>,
}
impl Global for Pool {}
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Pool::default());
}
pub(crate) fn restart(cx: &mut App) {
    cx.global_mut::<Pool>().servers.clear();
}

struct Server {
    root: PathBuf,
    service: Service,
    config: Config,
    client: smol::lock::Mutex<Option<std::result::Result<client::Client, String>>>,
    reported_error: Mutex<Option<String>>,
}
impl Server {
    async fn client(&self) -> Result<client::Client> {
        let mut slot = self.client.lock().await;
        if slot.is_none() {
            let result = match command(&self.root, self.service, &self.config) {
                Ok(command) => {
                    client::Client::start(
                        command,
                        &self.root,
                        self.service,
                        &self.config.typescript_sdk,
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            *slot = Some(result.map_err(|error| format!("{error:#}")));
        }
        slot.as_ref().unwrap().clone().map_err(anyhow::Error::msg)
    }
    fn take_error(&self) -> Option<crate::editor_log::Entry> {
        let slot = self.client.try_lock()?;
        let error = match slot.as_ref()? {
            Ok(client) => client.error(),
            Err(error) => Some(error.clone()),
        };
        let mut previous = self.reported_error.lock().unwrap();
        if *previous == error {
            return None;
        }
        *previous = error.clone();
        error.map(|message| crate::editor_log::Entry {
            source: self.service.name(),
            path: self.root.clone(),
            message,
        })
    }
    fn status(&self) -> String {
        match self.state() {
            indicator::ServiceState::Running => "Ready".into(),
            indicator::ServiceState::Starting => "Starting…".into(),
            indicator::ServiceState::Failed(error) => error,
        }
    }
    fn state(&self) -> indicator::ServiceState {
        use indicator::ServiceState;
        match self.client.try_lock().as_deref().and_then(Option::as_ref) {
            Some(Ok(client)) => client
                .error()
                .map_or(ServiceState::Running, ServiceState::Failed),
            Some(Err(error)) => ServiceState::Failed(error.clone()),
            None => ServiceState::Starting,
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    text: String,
    version: i32,
    saved: u64,
}
pub(crate) struct DocumentServices {
    uri: String,
    language: &'static str,
    servers: Vec<Arc<Server>>,
    snapshot: Mutex<Snapshot>,
    sent: smol::lock::Mutex<HashMap<Service, (i32, u64)>>,
}
impl DocumentServices {
    pub(crate) fn statuses(&self) -> Vec<indicator::ServiceStatus> {
        self.servers
            .iter()
            .map(|server| indicator::ServiceStatus {
                service: server.service,
                root: server.root.clone(),
                state: server.state(),
            })
            .collect()
    }

    pub fn new(path: &Path, text: &str, cx: &mut App) -> Option<Arc<Self>> {
        let language = language_id(path)?;
        let config = cx.try_global::<Settings>()?.config.clone();
        let root = project_root(path);
        let config_key = serde_json::to_string(&config).ok()?;
        let pool = cx.global_mut::<Pool>();
        pool.servers.retain(|_, server| server.strong_count() > 0);
        let servers = [Service::TypeScript, Service::Eslint, Service::Tailwind]
            .into_iter()
            .filter(|s| config.tool(*s).enabled)
            .map(|service| {
                let key = (root.clone(), service, config_key.clone());
                let server = pool
                    .servers
                    .get(&key)
                    .and_then(Weak::upgrade)
                    .unwrap_or_else(|| {
                        Arc::new(Server {
                            root: root.clone(),
                            service,
                            config: config.clone(),
                            client: smol::lock::Mutex::new(None),
                            reported_error: Mutex::new(None),
                        })
                    });
                pool.servers.insert(key, Arc::downgrade(&server));
                server
            })
            .collect();
        Some(Arc::new(Self {
            uri: uri(path).ok()?,
            language,
            servers,
            snapshot: Mutex::new(Snapshot {
                text: text.into(),
                version: 1,
                saved: 0,
            }),
            sent: smol::lock::Mutex::new(HashMap::new()),
        }))
    }
    pub fn update(&self, text: &str, saved: bool) {
        let mut snapshot = self.snapshot.lock().unwrap();
        if snapshot.text != text {
            snapshot.text = text.into();
            snapshot.version += 1;
        }
        if saved {
            snapshot.saved += 1;
        }
    }
    async fn sync(&self) -> (Snapshot, Vec<(Service, client::Client)>) {
        let mut sent = self.sent.lock().await;
        let snapshot = self.snapshot.lock().unwrap().clone();
        let results = futures::future::join_all(
            self.servers
                .iter()
                .map(|server| async { (server.service, server.client().await) }),
        )
        .await;
        let mut clients = Vec::new();
        for (service, result) in results {
            let Ok(client) = result else {
                continue;
            };
            let previous = sent.get(&service).copied();
            let sync = async {
                if previous.is_none() {
                    client.notify("textDocument/didOpen", json!({"textDocument":{"uri":self.uri,"languageId":self.language,"version":snapshot.version,"text":snapshot.text}})).await?;
                } else if previous.is_some_and(|(version, _)| version != snapshot.version) {
                    client.clear_diagnostics(&self.uri);
                    client.notify("textDocument/didChange", json!({"textDocument":{"uri":self.uri,"version":snapshot.version},"contentChanges":[{"text":snapshot.text}]})).await?;
                }
                if previous.is_some_and(|(_, saved)| saved != snapshot.saved) {
                    client.notify("textDocument/didSave", json!({"textDocument":{"uri":self.uri},"text":snapshot.text})).await?;
                }
                Ok::<_, anyhow::Error>(())
            }.await;
            if sync.is_ok() {
                sent.insert(service, (snapshot.version, snapshot.saved));
                clients.push((service, client));
            }
        }
        (snapshot, clients)
    }
    pub async fn poll(
        &self,
    ) -> (
        String,
        Vec<lsp_types::Diagnostic>,
        Vec<crate::editor_log::Entry>,
    ) {
        let (snapshot, clients) = self.sync().await;
        let mut diagnostics = Vec::new();
        for (service, client) in clients {
            let _ = client.pull_diagnostics(&self.uri, snapshot.version).await;
            if let Some(value) = client.diagnostics(&self.uri) {
                if value["version"]
                    .as_i64()
                    .is_some_and(|v| v != i64::from(snapshot.version))
                {
                    continue;
                }
                if let Ok(mut items) = serde_json::from_value::<Vec<lsp_types::Diagnostic>>(
                    value["diagnostics"].clone(),
                ) {
                    for item in &mut items {
                        item.source = Some(service.name().into());
                    }
                    diagnostics.extend(items);
                }
            }
        }
        let errors = self
            .servers
            .iter()
            .filter_map(|server| server.take_error())
            .collect();
        (snapshot.text, diagnostics, errors)
    }
}
impl Drop for DocumentServices {
    fn drop(&mut self) {
        let uri = self.uri.clone();
        let clients: Vec<_> = self
            .servers
            .iter()
            .filter_map(|server| server.client.try_lock()?.as_ref()?.as_ref().ok().cloned())
            .collect();
        smol::spawn(async move {
            for client in clients {
                let _ = client
                    .notify("textDocument/didClose", json!({"textDocument":{"uri":uri}}))
                    .await;
                client.clear_diagnostics(&uri);
            }
        })
        .detach();
    }
}
pub(crate) fn status(service: Service, cx: &App) -> String {
    cx.try_global::<Pool>()
        .into_iter()
        .flat_map(|pool| pool.servers.values())
        .filter_map(Weak::upgrade)
        .filter(|s| s.service == service)
        .map(|s| format!("{}: {}", s.root.display(), s.status()))
        .collect::<Vec<_>>()
        .join("\n")
}
pub(crate) fn uri(path: &Path) -> Result<String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|_| anyhow::anyhow!("Invalid file path: {}", path.display()))
}
fn language_id(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()? {
        "js" | "mjs" | "cjs" => Some("javascript"),
        "jsx" => Some("javascriptreact"),
        "ts" | "mts" | "cts" => Some("typescript"),
        "tsx" => Some("typescriptreact"),
        _ => None,
    }
}
pub(crate) fn project_root(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or(path);
    parent
        .ancestors()
        .find(|root| {
            root.join("package.json").is_file()
                || root.join("tsconfig.json").is_file()
                || root.join(".git").exists()
        })
        .unwrap_or(parent)
        .to_path_buf()
}
fn command(root: &Path, service: Service, config: &Config) -> Result<Command> {
    let configured = config.tool(service).command.trim();
    let mut script = None;
    let mut tsserver = None;
    if service == Service::TypeScript && !config.typescript_sdk.trim().is_empty() {
        let package = Path::new(config.typescript_sdk.trim());
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(package.join("package.json"))?)?;
        anyhow::ensure!(
            manifest["name"] == "typescript",
            "Choose a TypeScript package directory in Settings."
        );
        let major = manifest["version"]
            .as_str()
            .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
            .unwrap_or(0);
        if major >= 7 {
            let mut command = Command::new(&config.node);
            command
                .arg(package.join("bin/tsc"))
                .arg("--lsp")
                .current_dir(root);
            return Ok(command);
        }
        let path = package.join("lib/tsserver.js");
        anyhow::ensure!(
            path.is_file(),
            "The selected TypeScript package has no lib/tsserver.js"
        );
        tsserver = Some(path);
    }
    if configured.is_empty() {
        if service == Service::TypeScript && tsserver.is_none() {
            for directory in root.ancestors() {
                let package = directory.join("node_modules/typescript");
                if let Ok(text) = std::fs::read_to_string(package.join("package.json")) {
                    let manifest: Value = serde_json::from_str(&text)?;
                    let major = manifest["version"]
                        .as_str()
                        .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
                        .unwrap_or(0);
                    if major >= 7 {
                        let mut command = Command::new(&config.node);
                        command
                            .arg(package.join("bin/tsc"))
                            .arg("--lsp")
                            .current_dir(root);
                        return Ok(command);
                    }
                    break;
                }
            }
        }
        for directory in root.ancestors() {
            let package = directory.join("node_modules").join(service.package());
            if let Ok(text) = std::fs::read_to_string(package.join("package.json")) {
                let manifest: Value = serde_json::from_str(&text)?;
                if let Some(bin) = manifest["bin"]
                    .as_str()
                    .or_else(|| manifest["bin"][service.command()].as_str())
                {
                    script = Some(package.join(bin));
                    break;
                }
            }
        }
    } else if matches!(
        root.join(configured)
            .canonicalize()
            .unwrap_or_else(|_| root.join(configured))
            .extension()
            .and_then(|s| s.to_str()),
        Some("js" | "mjs" | "cjs")
    ) {
        script = Some(root.join(configured));
    }
    let mut command = if let Some(script) = script {
        let mut command = Command::new(&config.node);
        command.arg(script);
        command
    } else {
        Command::new(if configured.is_empty() {
            service.command()
        } else {
            configured
        })
    };
    command.current_dir(root);
    if Path::new(&config.node).is_absolute()
        && let Some(bin) = Path::new(&config.node).parent()
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        command.env(
            "PATH",
            std::env::join_paths(
                std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path)),
            )?,
        );
    }
    if service == Service::TypeScript
        && matches!(
            Path::new(configured).file_name().and_then(|p| p.to_str()),
            Some("tsc" | "tsc.js" | "tsgo" | "tsgo.exe")
        )
    {
        command.arg("--lsp");
    }
    Ok(command)
}
pub(crate) async fn format(path: PathBuf, text: String, config: Config) -> Result<String> {
    if !config.prettier.enabled {
        bail!("Prettier is disabled in Settings.");
    }
    let root = project_root(&path);
    let mut command = smol::process::Command::from(command(&root, Service::Prettier, &config)?);
    let mut child = command.args(["--stdin-filepath"]).arg(path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).reap_on_drop(true).spawn().context("Could not start Prettier. Install it in your project or set its executable in Settings.")?;
    let mut stdin = child.stdin.take().context("Missing formatter stdin")?;
    async move {
        let writing = async {
            stdin.write_all(text.as_bytes()).await?;
            drop(stdin);
            Ok::<_, anyhow::Error>(())
        };
        let (written, output) = futures::join!(writing, child.output());
        written?;
        let output = output?;
        if !output.status.success() {
            bail!(
                "Prettier: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(String::from_utf8(output.stdout)?)
    }
    .or(async {
        smol::Timer::after(Duration::from_secs(20)).await;
        bail!("Prettier timed out");
    })
    .await
}

#[cfg(test)]
mod tests;

#[cfg(all(test, unix))]
mod import_tests;
