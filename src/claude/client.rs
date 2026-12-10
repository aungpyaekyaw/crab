//! Claude Code CLI transport: `claude -p` with stream-json input and output.
//!
//! The CLI reads user messages and control requests as JSON lines on stdin and
//! writes conversation messages, control requests (tool permissions), and
//! control responses on stdout. This is the protocol the Claude Agent SDKs use.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use smol::{
    channel::{Receiver, Sender},
    future::FutureExt,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// How the CLI process is launched. Changing any of these needs a new process.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Launch {
    pub model: String,
    pub permission_mode: &'static str,
    /// Keep Bedrock, Vertex, and Foundry settings from the inherited environment.
    /// When false, the CLI uses the Anthropic account it is signed in to.
    pub cloud_provider: bool,
}

/// Variables that route Claude Code to a cloud provider, or name that provider's
/// model IDs. Removed unless the user opts into cloud providers.
pub(super) const CLOUD_PROVIDER_ENV: &[&str] = &[
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_SKIP_BEDROCK_AUTH",
    "CLAUDE_CODE_SKIP_VERTEX_AUTH",
    "CLAUDE_CODE_SKIP_FOUNDRY_AUTH",
    "AWS_BEARER_TOKEN_BEDROCK",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_VERTEX_BASE_URL",
    "ANTHROPIC_VERTEX_PROJECT_ID",
    "ANTHROPIC_FOUNDRY_BASE_URL",
    "ANTHROPIC_FOUNDRY_RESOURCE",
    "ANTHROPIC_FOUNDRY_API_KEY",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
];

#[derive(Clone)]
pub(super) struct Client(Arc<Inner>);
struct Inner {
    child: Mutex<smol::process::Child>,
    outgoing: Sender<Value>,
    pending: Mutex<HashMap<String, Sender<Result<Value>>>>,
    next_id: AtomicU64,
    error: Mutex<Option<String>>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        #[cfg(unix)]
        // The dedicated group includes commands spawned by Claude's tools.
        unsafe {
            libc::kill(-(self.child.get_mut().unwrap().id() as i32), libc::SIGKILL);
        }
    }
}
impl Client {
    /// Starts the CLI and completes the `initialize` handshake, whose response
    /// lists models and account details.
    pub async fn start(
        executable: &str,
        root: &Path,
        launch: &Launch,
    ) -> Result<(Self, Receiver<Value>, Value)> {
        Self::start_command(cli_command(
            executable,
            root,
            launch,
            std::env::var_os("PATH"),
        )?)
        .await
    }
    async fn start_command(mut command: Command) -> Result<(Self, Receiver<Value>, Value)> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = smol::process::Command::from(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .reap_on_drop(true)
            .spawn()
            .context("Could not start Claude. Install Claude Code or set its absolute executable path in Settings → Claude.")?;
        let mut stdin = child.stdin.take().context("Missing Claude stdin")?;
        let stdout = child.stdout.take().context("Missing Claude stdout")?;
        let mut stderr = child.stderr.take().context("Missing Claude stderr")?;
        let stderr_tail = Arc::new(Mutex::new(Vec::new()));
        let tail = stderr_tail.clone();
        let (stderr_done, stderr_finished) = smol::channel::bounded(1);
        smol::spawn(async move {
            let mut buf = [0; 4096];
            while let Ok(n) = stderr.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let mut tail = tail.lock().unwrap();
                tail.extend_from_slice(&buf[..n]);
                let excess = tail.len().saturating_sub(8192);
                tail.drain(..excess);
            }
            let _ = stderr_done.try_send(());
        })
        .detach();
        let (outgoing, writes) = smol::channel::bounded::<Value>(256);
        let (events, incoming) = smol::channel::bounded::<Value>(1024);
        let client = Self(Arc::new(Inner {
            child: Mutex::new(child),
            outgoing,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            error: Mutex::new(None),
        }));
        let weak = Arc::downgrade(&client.0);
        let writer_events = events.clone();
        let writer_tail = stderr_tail.clone();
        let writer_finished = stderr_finished.clone();
        smol::spawn(async move {
            while let Ok(value) = writes.recv().await {
                let result: Result<()> = async {
                    let mut bytes = serde_json::to_vec(&value)?;
                    bytes.push(b'\n');
                    stdin.write_all(&bytes).await?;
                    stdin.flush().await?;
                    Ok(())
                }
                .or(async {
                    smol::Timer::after(Duration::from_secs(20)).await;
                    bail!("Claude stopped accepting messages")
                })
                .await;
                if let Err(error) = result {
                    let error =
                        failure_detail(&weak, &writer_tail, &writer_finished, error.to_string())
                            .await;
                    fail(&weak, &writer_events, error);
                    break;
                }
            }
        })
        .detach();
        let weak = Arc::downgrade(&client.0);
        smol::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                let message = match read_message(&mut reader).await {
                    Ok(v) => v,
                    Err(e) => {
                        let error =
                            failure_detail(&weak, &stderr_tail, &stderr_finished, e.to_string())
                                .await;
                        fail(&weak, &events, error);
                        break;
                    }
                };
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                if message["type"] == "control_response" {
                    let response = &message["response"];
                    let id = response["request_id"].as_str().unwrap_or("");
                    let sender = inner.pending.lock().unwrap().remove(id);
                    if let Some(sender) = sender {
                        let result = if response["subtype"] == "error" {
                            Err(anyhow::anyhow!(
                                "{}",
                                response["error"]
                                    .as_str()
                                    .unwrap_or("Claude request failed")
                            ))
                        } else {
                            Ok(response["response"].clone())
                        };
                        let _ = sender.try_send(result);
                    }
                } else {
                    drop(inner);
                    if events.send(message).await.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
        let init = client
            .request_with_timeout(
                json!({"subtype":"initialize","hooks":null}),
                Duration::from_secs(60),
            )
            .await?;
        Ok((client, incoming, init))
    }
    async fn send(&self, message: Value) -> Result<()> {
        if let Some(error) = self.error() {
            bail!("{error}");
        }
        self.0
            .outgoing
            .send(message)
            .or(async {
                smol::Timer::after(Duration::from_secs(20)).await;
                Err(smol::channel::SendError(Value::Null))
            })
            .await
            .context("Claude message queue is unavailable")
    }
    /// Sends a control request (`interrupt`, `set_model`, `set_permission_mode`, …).
    pub async fn request(&self, request: Value) -> Result<Value> {
        self.request_with_timeout(request, Duration::from_secs(30))
            .await
    }
    async fn request_with_timeout(&self, request: Value, timeout: Duration) -> Result<Value> {
        let subtype = request["subtype"].as_str().unwrap_or("request").to_owned();
        let id = format!(
            "tiny_editor_{}",
            self.0.next_id.fetch_add(1, Ordering::Relaxed)
        );
        let (sender, receiver) = smol::channel::bounded(1);
        self.0.pending.lock().unwrap().insert(id.clone(), sender);
        struct Pending<'a>(&'a Client, String);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                self.0.0.pending.lock().unwrap().remove(&self.1);
            }
        }
        let _pending = Pending(self, id.clone());
        self.send(json!({"type":"control_request","request_id":id,"request":request}))
            .await?;
        async { receiver.recv().await.context("Claude disconnected")? }
            .or(async {
                smol::Timer::after(timeout).await;
                bail!("Claude {subtype} timed out; reconnect before retrying a task")
            })
            .await
    }
    /// Starts a turn. Progress arrives as events until a `result` message.
    pub async fn send_user(&self, text: String, session_id: Option<String>) -> Result<()> {
        self.send(json!({
            "type":"user",
            "message":{"role":"user","content":[{"type":"text","text":text}]},
            "parent_tool_use_id":null,
            "session_id":session_id.unwrap_or_default(),
        }))
        .await
    }
    /// Answers a control request that the CLI sent (for example `can_use_tool`).
    pub async fn respond(&self, request_id: String, response: Value) -> Result<()> {
        self.send(json!({"type":"control_response","response":{"subtype":"success","request_id":request_id,"response":response}}))
            .await
    }
    pub async fn unsupported(&self, request_id: String, subtype: &str) -> Result<()> {
        self.send(json!({"type":"control_response","response":{"subtype":"error","request_id":request_id,"error":format!("Tiny Editor does not support {subtype} requests")}}))
            .await
    }
    pub fn error(&self) -> Option<String> {
        self.0.error.lock().unwrap().clone()
    }
}

pub(super) fn cli_command(
    executable: &str,
    root: &Path,
    launch: &Launch,
    path: Option<OsString>,
) -> Result<Command> {
    let mut command = base_command(executable, root, launch.cloud_provider, path)?;
    command.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        // Route tool permission prompts to this client as control requests.
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        launch.permission_mode,
    ]);
    if !launch.model.trim().is_empty() {
        command.args(["--model", launch.model.trim()]);
    }
    Ok(command)
}

/// `claude` in the project directory with the environment the panel controls.
fn base_command(
    executable: &str,
    root: &Path,
    cloud_provider: bool,
    path: Option<OsString>,
) -> Result<Command> {
    let mut command = Command::new(executable);
    command
        .current_dir(root)
        // A parent Claude Code session must not make the child think it is nested.
        .env_remove("CLAUDECODE");
    if !cloud_provider {
        for name in CLOUD_PROVIDER_ENV {
            command.env_remove(name);
        }
    }
    // npm's launcher uses /usr/bin/env node. GUI apps do not inherit nvm's PATH.
    // Keep the original bin directory: canonicalizing the npm symlink loses Node.
    if Path::new(executable).is_absolute()
        && let Some(bin) = Path::new(executable).parent()
    {
        let inherited = path
            .as_deref()
            .map(std::env::split_paths)
            .into_iter()
            .flatten();
        command.env(
            "PATH",
            std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(inherited))?,
        );
    } else if let Some(path) = path {
        command.env("PATH", path);
    }
    Ok(command)
}

async fn failure_detail(
    weak: &Weak<Inner>,
    stderr: &Mutex<Vec<u8>>,
    finished: &Receiver<()>,
    mut error: String,
) -> String {
    // Give the stderr reader time to collect the reason for an early exit.
    finished
        .recv()
        .or(async {
            smol::Timer::after(Duration::from_millis(200)).await;
            Err(smol::channel::RecvError)
        })
        .await
        .ok();
    if let Some(inner) = weak.upgrade()
        && let Ok(Some(status)) = inner.child.lock().unwrap().try_status()
    {
        error.push_str(&format!(" ({status})"));
    }
    let tail = stderr.lock().unwrap();
    let detail = String::from_utf8_lossy(&tail);
    if !detail.trim().is_empty() {
        error.push('\n');
        error.push_str(detail.trim());
    }
    error
}
fn fail(weak: &Weak<Inner>, events: &Sender<Value>, error: String) {
    if let Some(inner) = weak.upgrade() {
        let mut failure = inner.error.lock().unwrap();
        if failure.is_some() {
            return;
        }
        *failure = Some(error.clone());
        drop(failure);
        for (_, sender) in inner.pending.lock().unwrap().drain() {
            let _ = sender.try_send(Err(anyhow::anyhow!(error.clone())));
        }
        let _ = events.try_send(json!({"type":"_transport_error","message":error}));
    }
}
pub(super) async fn read_message<R: smol::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> Result<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        let count = (&mut *reader)
            .take(16 * 1024 * 1024 + 1)
            .read_line(&mut line)
            .await?;
        ensure!(count > 0, "Claude exited");
        ensure!(
            count <= 16 * 1024 * 1024 && line.ends_with('\n'),
            "Invalid or oversized Claude message"
        );
        // The CLI never sends blank lines today; tolerate them rather than fail.
        if !line.trim().is_empty() {
            return Ok(serde_json::from_str(&line)?);
        }
    }
}

pub(super) fn auth_command(
    executable: &str,
    root: &Path,
    cloud_provider: bool,
    path: Option<OsString>,
    args: &[&str],
) -> Result<Command> {
    let mut command = base_command(executable, root, cloud_provider, path)?;
    command.arg("auth").args(args);
    Ok(command)
}

/// `claude auth status --json`: whether the CLI is signed in with this environment.
pub(super) async fn auth_status(
    executable: &str,
    root: &Path,
    cloud_provider: bool,
) -> Result<Value> {
    let command = auth_command(
        executable,
        root,
        cloud_provider,
        std::env::var_os("PATH"),
        &["status", "--json"],
    )?;
    let output = smol::process::Command::from(command)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .or(async {
            smol::Timer::after(Duration::from_secs(20)).await;
            Err(std::io::Error::other("timed out"))
        })
        .await
        .context("Could not check Claude sign-in")?;
    // Signed-out status exits non-zero but still prints JSON.
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "Could not read Claude sign-in status: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })
}

/// `claude auth login`: opens the browser and waits for the sign-in to finish.
/// Dropping the future stops the sign-in.
pub(super) async fn sign_in(executable: &str, root: &Path, cloud_provider: bool) -> Result<()> {
    let command = auth_command(
        executable,
        root,
        cloud_provider,
        std::env::var_os("PATH"),
        &["login"],
    )?;
    let output = smol::process::Command::from(command)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .or(async {
            smol::Timer::after(Duration::from_secs(600)).await;
            Err(std::io::Error::other("Sign-in timed out after 10 minutes"))
        })
        .await
        .context("Could not start Claude sign-in")?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout).trim(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    ensure!(
        output.status.success(),
        "Claude sign-in failed ({}): {}",
        output.status,
        text.trim()
    );
    Ok(())
}
