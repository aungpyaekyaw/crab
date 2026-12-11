use crate::settings::Service;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use smol::{
    future::FutureExt,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
};
use std::{
    collections::HashMap,
    path::Path,
    process::Stdio,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

#[derive(Clone)]
pub(super) struct Client(Arc<Inner>);
struct Inner {
    _child: Mutex<Child>,
    stdin: smol::lock::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, smol::channel::Sender<Result<Value>>>>,
    next_id: AtomicU64,
    pull_diagnostics: AtomicBool,
    resolve_completion: AtomicBool,
    pub diagnostics: Mutex<HashMap<String, Value>>,
    pub error: Mutex<Option<String>>,
    settings: Value,
    root_uri: String,
}
impl Drop for Inner {
    fn drop(&mut self) {
        #[cfg(unix)]
        // Each server starts in its own group; also stop its TypeScript workers.
        unsafe {
            libc::kill(-(self._child.get_mut().unwrap().id() as i32), libc::SIGKILL);
        }
    }
}

impl Client {
    pub async fn start(
        mut command: std::process::Command,
        root: &Path,
        service: Service,
        typescript_sdk: &str,
    ) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut command = smol::process::Command::from(command);
        let mut child = command
            .arg("--stdio")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .reap_on_drop(true)
            .spawn()
            .with_context(|| format!("Could not start {}", service.name()))?;
        let stdout = child.stdout.take().context("Missing server stdout")?;
        let mut stderr = child.stderr.take().context("Missing server stderr")?;
        let stdin = child.stdin.take().context("Missing server stdin")?;
        let root_uri = super::uri(root)?;
        let client = Self(Arc::new(Inner {
            _child: Mutex::new(child),
            stdin: smol::lock::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            pull_diagnostics: AtomicBool::new(false),
            resolve_completion: AtomicBool::new(false),
            diagnostics: Mutex::new(HashMap::new()),
            error: Mutex::new(None),
            settings: configuration(service, root),
            root_uri: root_uri.clone(),
        }));
        let weak = Arc::downgrade(&client.0);
        smol::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_message(&mut reader).await {
                    Ok(message) => {
                        let Some(inner) = weak.upgrade() else {
                            break;
                        };
                        if let Err(error) = Self(inner).receive(message).await {
                            fail(&weak, error.to_string());
                            break;
                        }
                    }
                    Err(error) => {
                        fail(&weak, error.to_string());
                        break;
                    }
                }
            }
        })
        .detach();
        // Drain stderr without keeping the process alive or retaining unlimited logs.
        smol::spawn(async move {
            let mut buffer = [0; 4096];
            while matches!(stderr.read(&mut buffer).await, Ok(n) if n > 0) {}
        })
        .detach();
        let capabilities = client.request("initialize", json!({
            "processId": std::process::id(), "rootUri": root_uri,
            "clientInfo": {"name":"Crab", "version":env!("CARGO_PKG_VERSION")},
            "workspaceFolders":[{"uri":root_uri,"name":root.file_name().unwrap_or_default().to_string_lossy()}],
            "capabilities": {
                "general":{"positionEncodings":["utf-16"]},
                "workspace":{"configuration":true,"workspaceFolders":true},
                "textDocument":{
                    "synchronization":{"didSave":true},
                    "completion":{"completionItem":{"snippetSupport":false,"insertReplaceSupport":true,
                        "labelDetailsSupport":true,"resolveSupport":{"properties":["detail","documentation","additionalTextEdits"]}}},
                    "codeAction":{"codeActionLiteralSupport":{"codeActionKind":{"valueSet":["quickfix"]}}},
                    "hover":{"contentFormat":["markdown","plaintext"]},
                    "definition":{"linkSupport":true},
                    "diagnostic":{"dynamicRegistration":false,"relatedDocumentSupport":false},
                    "publishDiagnostics":{"versionSupport":true}
                }
            },
            "initializationOptions":{"userLanguages":{"typescriptreact":"javascriptreact"},"provideFormatter":false,
                "preferences":{"includeCompletionsForModuleExports":true,"includeCompletionsForImportStatements":true,"includeCompletionsWithInsertText":true},
                "tsserver":{"path":if service == Service::TypeScript && !typescript_sdk.is_empty() { Some(Path::new(typescript_sdk).join("lib/tsserver.js")) } else { None }}}
        })).await?;
        let encoding = capabilities
            .pointer("/capabilities/positionEncoding")
            .and_then(Value::as_str)
            .unwrap_or("utf-16");
        ensure!(
            encoding == "utf-16",
            "Unsupported server position encoding: {encoding}"
        );
        client.0.pull_diagnostics.store(
            capabilities
                .pointer("/capabilities/diagnosticProvider")
                .is_some_and(|v| !v.is_null() && v != false),
            Ordering::Relaxed,
        );
        client.0.resolve_completion.store(
            capabilities
                .pointer("/capabilities/completionProvider/resolveProvider")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            Ordering::Relaxed,
        );
        client.notify("initialized", json!({})).await?;
        client
            .notify(
                "workspace/didChangeConfiguration",
                json!({"settings": client.0.settings}),
            )
            .await?;
        Ok(client)
    }
    async fn write(&self, message: Value) -> Result<()> {
        if let Some(error) = self.error() {
            bail!("{error}");
        }
        let bytes = serde_json::to_vec(&message)?;
        let result: Result<()> = async {
            let mut stdin = self.0.stdin.lock().await;
            stdin
                .write_all(format!("Content-Length: {}\r\n\r\n", bytes.len()).as_bytes())
                .await?;
            stdin.write_all(&bytes).await?;
            stdin.flush().await?;
            Ok(())
        }
        .or(async {
            smol::Timer::after(Duration::from_secs(20)).await;
            bail!("Language server stopped accepting messages")
        })
        .await;
        if let Err(error) = &result {
            // A partially written frame cannot safely be followed by another message.
            fail(&Arc::downgrade(&self.0), error.to_string());
        }
        result
    }
    pub async fn notify(&self, method: &str, params: Value) -> Result<()> {
        self.write(json!({"jsonrpc":"2.0","method":method,"params":params}))
            .await
    }
    pub fn resolves_completions(&self) -> bool {
        self.0.resolve_completion.load(Ordering::Relaxed)
    }
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        if let Some(error) = self.error() {
            bail!("{error}");
        }
        let id = self.0.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = smol::channel::bounded(1);
        self.0.pending.lock().unwrap().insert(id, sender);
        // Remove pending requests even when the caller cancels its task.
        struct Pending<'a>(&'a Client, u64);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                self.0.0.pending.lock().unwrap().remove(&self.1);
            }
        }
        let _pending = Pending(self, id);
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        async { receiver.recv().await.context("Language server stopped")? }
            .or(async {
                smol::Timer::after(Duration::from_secs(20)).await;
                bail!("{method} timed out")
            })
            .await
    }
    async fn receive(&self, message: Value) -> Result<()> {
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            let params = &message["params"];
            if let Some(id) = message.get("id") {
                let result = match method {
                    "workspace/configuration" => Value::Array(
                        params["items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|item| {
                                let section = item["section"].as_str().unwrap_or("");
                                if section.is_empty() {
                                    return self.0.settings.clone();
                                }
                                section
                                    .split('.')
                                    .try_fold(&self.0.settings, |value, key| value.get(key))
                                    .cloned()
                                    .unwrap_or(Value::Null)
                            })
                            .collect(),
                    ),
                    "workspace/workspaceFolders" => {
                        json!([{"uri":self.0.root_uri,"name":"Project"}])
                    }
                    "client/registerCapability"
                    | "client/unregisterCapability"
                    | "window/workDoneProgress/create"
                    | "window/showMessageRequest" => Value::Null,
                    "workspace/diagnostic/refresh" => Value::Null,
                    "workspace/applyEdit" => {
                        json!({"applied":false,"failureReason":"Workspace edits are not supported yet"})
                    }
                    "eslint/noConfig" | "eslint/noLibrary" | "eslint/probeFailed" => {
                        *self.0.error.lock().unwrap() = Some(format!(
                            "{method}: check the project's ESLint installation and configuration"
                        ));
                        Value::Null
                    }
                    _ => {
                        self.write(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported"}})).await?;
                        return Ok(());
                    }
                };
                self.write(json!({"jsonrpc":"2.0","id":id,"result":result}))
                    .await?;
            } else if method == "textDocument/publishDiagnostics" {
                if let Some(uri) = params["uri"].as_str() {
                    self.0
                        .diagnostics
                        .lock()
                        .unwrap()
                        .insert(uri.to_owned(), params.clone());
                }
            } else if method == "window/showMessage" && params["type"] == 1 {
                *self.0.error.lock().unwrap() = params["message"].as_str().map(str::to_owned);
            }
        } else if let Some(id) = message["id"].as_u64()
            && let Some(sender) = self.0.pending.lock().unwrap().remove(&id)
        {
            let result = if message.get("error").is_some() {
                Err(anyhow::anyhow!("{}", message["error"]["message"]))
            } else {
                Ok(message["result"].clone())
            };
            let _ = sender.try_send(result);
        }
        Ok(())
    }
    pub fn diagnostics(&self, uri: &str) -> Option<Value> {
        self.0.diagnostics.lock().unwrap().get(uri).cloned()
    }
    pub async fn pull_diagnostics(&self, uri: &str, version: i32) -> Result<()> {
        if self.0.pull_diagnostics.load(Ordering::Relaxed) {
            let result = self
                .request(
                    "textDocument/diagnostic",
                    json!({"textDocument":{"uri":uri}}),
                )
                .await?;
            if result["kind"] == "full" {
                self.0.diagnostics.lock().unwrap().insert(
                    uri.into(),
                    json!({"version":version,"diagnostics":result["items"]}),
                );
            }
        }
        Ok(())
    }
    pub fn clear_diagnostics(&self, uri: &str) {
        self.0.diagnostics.lock().unwrap().remove(uri);
    }
    pub fn error(&self) -> Option<String> {
        self.0.error.lock().unwrap().clone()
    }
}
fn fail(weak: &Weak<Inner>, error: String) {
    if let Some(inner) = weak.upgrade() {
        *inner.error.lock().unwrap() = Some(error.clone());
        for (_, sender) in inner.pending.lock().unwrap().drain() {
            let _ = sender.try_send(Err(anyhow::anyhow!(error.clone())));
        }
    }
}
pub(super) async fn read_message<R: smol::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> Result<Value> {
    let mut length = None;
    let mut total = 0;
    loop {
        let mut line = String::new();
        let count = (&mut *reader).take(8193).read_line(&mut line).await?;
        ensure!(count > 0, "Language server exited");
        total += count;
        ensure!(total <= 8192, "LSP header is too large");
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("Content-Length")
        {
            ensure!(length.is_none(), "Duplicate Content-Length");
            length = Some(value.trim().parse::<usize>()?);
        }
    }
    let length = length.context("Missing Content-Length")?;
    ensure!(length <= 16 * 1024 * 1024, "LSP message is too large");
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn configuration(service: Service, root: &Path) -> Value {
    match service {
        Service::Eslint => {
            json!({"validate":"on","run":"onType","nodePath":null,"format":false,"quiet":false,"onIgnoredFiles":"off","useESLintClass":true,"useFlatConfig":true,"rulesCustomizations":[],"experimental":{"useFlatConfig":true},"problems":{"shortenToSingleLine":false},"codeAction":{"disableRuleComment":{"enable":false,"location":"separateLine"},"showDocumentation":{"enable":false}},"codeActionOnSave":{"mode":"all"},"workingDirectory":{"directory":root,"changeProcessCWD":false},"workspaceFolder":{"uri":super::uri(root).ok(),"name":"Project"}})
        }
        Service::Tailwind => {
            json!({"editor":{"tabSize":2},"tailwindCSS":{"validate":true,"suggestions":true,"hovers":true,"classAttributes":["class","className","ngClass"],"includeLanguages":{},"experimental":{},"lint":{"cssConflict":"warning","invalidApply":"error","invalidScreen":"error","invalidVariant":"error","invalidConfigPath":"error","invalidTailwindDirective":"error","recommendedVariantOrder":"warning"}}})
        }
        _ => {
            json!({"typescript":{"suggest":{"completeFunctionCalls":false,"autoImports":true}},"javascript":{"suggest":{"autoImports":true}},"formattingOptions":{"tabSize":2,"insertSpaces":true}})
        }
    }
}
