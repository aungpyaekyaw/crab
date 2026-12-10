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

#[derive(Clone)]
pub(super) struct Client(Arc<Inner>);
struct Inner {
    child: Mutex<smol::process::Child>,
    outgoing: Sender<Value>,
    pending: Mutex<HashMap<u64, Sender<Result<Value>>>>,
    next_id: AtomicU64,
    error: Mutex<Option<String>>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        #[cfg(unix)]
        // The dedicated group includes commands spawned by this server.
        unsafe {
            libc::kill(-(self.child.get_mut().unwrap().id() as i32), libc::SIGKILL);
        }
    }
}
impl Client {
    pub async fn start(executable: &str, root: &Path) -> Result<(Self, Receiver<Value>)> {
        Self::start_command(app_server_command(
            executable,
            root,
            std::env::var_os("PATH"),
        )?)
        .await
    }
    async fn start_command(mut command: Command) -> Result<(Self, Receiver<Value>)> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = smol::process::Command::from(command).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).reap_on_drop(true).spawn().context("Could not start Codex. Install Codex CLI or set its absolute executable path in Settings → Codex.")?;
        let mut stdin = child.stdin.take().context("Missing Codex stdin")?;
        let stdout = child.stdout.take().context("Missing Codex stdout")?;
        let mut stderr = child.stderr.take().context("Missing Codex stderr")?;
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
                    bail!("Codex stopped accepting messages")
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
                if message.get("method").is_some() {
                    drop(inner);
                    if events.send(message).await.is_err() {
                        break;
                    }
                } else if let Some(id) = message["id"].as_u64() {
                    let sender = inner.pending.lock().unwrap().remove(&id);
                    if let Some(sender) = sender {
                        let result = if message.get("error").is_some() {
                            Err(anyhow::anyhow!(
                                "{}",
                                message["error"]["message"]
                                    .as_str()
                                    .unwrap_or("Codex request failed")
                            ))
                        } else {
                            Ok(message["result"].clone())
                        };
                        let _ = sender.try_send(result);
                    }
                }
            }
        })
        .detach();
        client.request("initialize", json!({"clientInfo":{"name":"tiny_editor","title":"Tiny Editor","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":false}})).await?;
        client
            .send(json!({"method":"initialized","params":{}}))
            .await?;
        Ok((client, incoming))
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
            .context("Codex message queue is unavailable")
    }
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.0.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = smol::channel::bounded(1);
        self.0.pending.lock().unwrap().insert(id, sender);
        struct Pending<'a>(&'a Client, u64);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                self.0.0.pending.lock().unwrap().remove(&self.1);
            }
        }
        let _pending = Pending(self, id);
        self.send(json!({"id":id,"method":method,"params":params}))
            .await?;
        async { receiver.recv().await.context("Codex disconnected")? }
            .or(async {
                smol::Timer::after(Duration::from_secs(30)).await;
                bail!("Codex {method} timed out; reconnect before retrying a task")
            })
            .await
    }
    pub async fn respond(&self, id: Value, result: Value) -> Result<()> {
        self.send(json!({"id":id,"result":result})).await
    }
    pub async fn unsupported(&self, id: Value) -> Result<()> {
        self.send(json!({"id":id,"error":{"code":-32601,"message":"This Tiny Editor client does not support this request"}})).await
    }
    pub fn error(&self) -> Option<String> {
        self.0.error.lock().unwrap().clone()
    }
}

fn app_server_command(executable: &str, root: &Path, path: Option<OsString>) -> Result<Command> {
    let mut command = Command::new(executable);
    command
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(root);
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
        let _ = events.try_send(json!({"method":"_transport/error","params":{"message":error}}));
    }
}
pub(super) async fn read_message<R: smol::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> Result<Value> {
    let mut line = String::new();
    let count = (&mut *reader)
        .take(16 * 1024 * 1024 + 1)
        .read_line(&mut line)
        .await?;
    ensure!(count > 0, "Codex App Server exited");
    ensure!(
        count <= 16 * 1024 * 1024 && line.ends_with('\n'),
        "Invalid or oversized Codex message"
    );
    Ok(serde_json::from_str(&line)?)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    fn script(path: &Path, content: &str) {
        fs::write(path, content).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn absolute_npm_style_launcher_finds_sibling_runtime_with_gui_path() {
        smol::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let bin = root.path().join("version with spaces/bin");
            fs::create_dir_all(&bin).unwrap();
            let launcher = root.path().join("launcher.js");
            script(&launcher, "#!/usr/bin/env tiny_test_runtime\n");
            script(
                &bin.join("tiny_test_runtime"),
                "#!/bin/sh\nwhile IFS= read -r line; do printf '%s\\n' '{\"id\":1,\"result\":{}}'; done\n",
            );
            let executable = bin.join("codex");
            symlink(&launcher, &executable).unwrap();
            let command = app_server_command(
                executable.to_str().unwrap(),
                root.path(),
                Some("/usr/bin:/bin".into()),
            )
            .unwrap();
            let (_client, _events) = Client::start_command(command).await.unwrap();
        });
    }

    #[test]
    fn startup_failure_includes_bounded_stderr_and_exit_status() {
        smol::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let executable = root.path().join("broken-codex");
            script(
                &executable,
                "#!/bin/sh\nprintf '%010000d' 0 >&2\nprintf '\\nMissing runtime dependency\\n' >&2\nexit 127\n",
            );
            let error = match Client::start(executable.to_str().unwrap(), root.path()).await {
                Ok(_) => panic!("Broken server unexpectedly started"),
                Err(e) => e.to_string(),
            };
            assert!(error.contains("Missing runtime dependency"), "{error}");
            assert!(error.contains("127"), "{error}");
            assert!(error.len() < 8500);
        });
    }

    #[test]
    #[ignore = "requires CODEX_TEST_EXECUTABLE pointing to an installed Codex CLI"]
    fn real_gui_environment_handshake() {
        smol::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let executable = std::env::var("CODEX_TEST_EXECUTABLE").unwrap();
            let command = app_server_command(
                &executable,
                root.path(),
                Some("/usr/bin:/bin:/usr/sbin:/sbin".into()),
            )
            .unwrap();
            let (client, _events) = Client::start_command(command).await.unwrap();
            let models = client
                .request("model/list", json!({"limit":100}))
                .await
                .unwrap();
            assert!(models["data"].as_array().is_some());
        });
    }
}
