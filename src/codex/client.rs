use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use smol::{
    channel::{Receiver, Sender},
    future::FutureExt,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
};
use std::{
    collections::HashMap,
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
        let mut command = Command::new(executable);
        command
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(root);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = smol::process::Command::from(command).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).reap_on_drop(true).spawn().context("Could not start Codex. Install Codex CLI or set its absolute executable path in Settings → Codex.")?;
        let mut stdin = child.stdin.take().context("Missing Codex stdin")?;
        let stdout = child.stdout.take().context("Missing Codex stdout")?;
        let mut stderr = child.stderr.take().context("Missing Codex stderr")?;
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
                    fail(&weak, &writer_events, error.to_string());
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
                        fail(&weak, &events, e.to_string());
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
        smol::spawn(async move {
            let mut buf = [0; 4096];
            while matches!(stderr.read(&mut buf).await, Ok(n) if n > 0) {}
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
fn fail(weak: &Weak<Inner>, events: &Sender<Value>, error: String) {
    if let Some(inner) = weak.upgrade() {
        *inner.error.lock().unwrap() = Some(error.clone());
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
