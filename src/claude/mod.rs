//! Claude sidebar: a native client for the locally installed Claude Code CLI.
mod client;
mod state;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    codex::{PanelEvent, attachment},
    settings::{ClaudeConfig, Settings},
};
use client::{Client, Launch};
use gpui_kit::{
    component::input::{InputState, TextareaState},
    *,
};
use serde_json::{Value, json};
use state::{Approval, Conversation};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// A pending AskUserQuestion request: request id, tool input, and one answer
/// field per question.
struct PendingQuestion {
    id: String,
    input: Value,
    fields: Vec<(String, String, Entity<InputState>)>,
}

pub(crate) struct ClaudePanel {
    root: Option<PathBuf>,
    client: Option<Client>,
    /// Model and permission mode the running CLI currently uses.
    active: Launch,
    conversation: Conversation,
    prompt: Entity<TextareaState>,
    attachment: Option<String>,
    account: String,
    models: Vec<(String, String)>,
    model: String,
    approvals: Vec<Approval>,
    question: Option<PendingQuestion>,
    error: Option<String>,
    working: bool,
    /// The CLI reported that it is not signed in with the panel's environment.
    signed_out: bool,
    /// A running `claude auth login`; dropping it stops the sign-in.
    login: Option<Task<()>>,
    /// When the CLI last sent anything during the running turn.
    last_activity: Option<Instant>,
    scroll: ScrollHandle,
    _operation: Option<Task<()>>,
    _events: Option<Task<()>>,
    _ticker: Option<Task<()>>,
}
impl EventEmitter<PanelEvent> for ClaudePanel {}
impl ClaudePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            root: None,
            client: None,
            active: Launch::default(),
            conversation: Conversation::default(),
            prompt: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("Ask Claude about this project…")
                    .rows(3)
            }),
            attachment: None,
            account: "Not connected".into(),
            models: vec![],
            model: String::new(),
            approvals: vec![],
            question: None,
            error: None,
            working: false,
            signed_out: false,
            login: None,
            last_activity: None,
            scroll: ScrollHandle::new(),
            _operation: None,
            _events: None,
            _ticker: None,
        }
    }
    /// Seconds without output from the CLI during a running turn, once long
    /// enough to mention. The CLI retries failed requests silently.
    fn quiet_for(&self) -> Option<u64> {
        let elapsed = self.last_activity?.elapsed().as_secs();
        (self.conversation.running && elapsed >= 20).then_some(elapsed)
    }
    fn config(cx: &App) -> ClaudeConfig {
        cx.try_global::<Settings>()
            .map(|s| s.config.claude.clone())
            .unwrap_or_default()
    }
    pub fn busy(&self) -> bool {
        self.conversation.running || self.working
    }
    pub fn opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.root.is_none() || self.client.is_some() || self.login.is_some() {
            return;
        }
        self.connect(window, cx);
    }
    pub fn set_directory(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.root.as_ref() == Some(&root) {
            return;
        }
        self.disconnect(cx);
        self.root = Some(root);
        self.attachment = None;
        cx.notify();
    }
    pub fn fail(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error = Some(message.into());
        cx.notify();
    }
    pub fn attach(&mut self, context: Result<String, String>, cx: &mut Context<Self>) {
        match context {
            Ok(text) => {
                self.attachment = Some(text);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
    fn attach_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Attach file to Claude".into()),
        });
        self.working = true;
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let paths = picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                cx.background_executor()
                    .spawn(async move {
                        attachment::read(&path)
                            .map(Some)
                            .map_err(|e| format!("Could not attach {}: {e}", path.display()))
                    })
                    .await
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(Some(text)) => this.attach(Ok(text), cx),
                    Ok(None) => {}
                    Err(error) => this.fail(error, cx),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(crate) fn disconnect(&mut self, cx: &mut Context<Self>) {
        // Dropping the client kills the CLI's process group, including tool commands.
        self._operation = None;
        self._events = None;
        self.client = None;
        self.active = Launch::default();
        self.conversation = Conversation::default();
        self.approvals.clear();
        self.question = None;
        self.working = false;
        self.account = "Not connected".into();
        cx.emit(PanelEvent::Busy(false));
        if let Some(root) = &self.root {
            cx.emit(PanelEvent::FilesChanged(root.clone()));
        }
        cx.notify();
    }
    /// Starts a CLI process. Each process holds one conversation, so this is
    /// also how a new chat starts.
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(root) = self.root.clone() else {
            self.fail("Open a project directory first.", cx);
            return;
        };
        self.disconnect(cx);
        let config = Self::config(cx);
        let launch = Launch {
            model: config.model.clone(),
            permission_mode: state::permission_mode(&config),
            cloud_provider: config.cloud_provider,
        };
        if self.model.is_empty() || !self.models.iter().any(|(m, _)| *m == self.model) {
            self.model = config.model.clone();
        }
        self.working = true;
        self.error = None;
        self.signed_out = false;
        self.account = "Connecting…".into();
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let started = launch.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Older CLIs without `auth status` still start; the first turn
                    // then reports any sign-in problem.
                    let status = client::auth_status(&config.executable, &root, started.cloud_provider)
                        .await
                        .unwrap_or(Value::Null);
                    if status["loggedIn"] == false {
                        return Ok(None);
                    }
                    let (client, events, init) =
                        Client::start(&config.executable, &root, &started).await?;
                    Ok::<_, anyhow::Error>(Some((client, events, init, status)))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok(None) => {
                        this.signed_out = true;
                        this.account = "Not signed in".into();
                        this.error = Some(if launch.cloud_provider {
                            "Claude Code is not signed in with the cloud-provider settings from the environment. Check them, or turn off “Use Bedrock / Vertex / Foundry” in Settings → Claude.".into()
                        } else {
                            "Sign in to your Anthropic account (Claude subscription or Console) to use Claude.".into()
                        });
                    }
                    Ok(Some((client, events, init, status))) => {
                        this.client = Some(client);
                        this.active = launch;
                        this.account = state::account(&init, &status);
                        this.models = state::models(&init);
                        this._events = Some(cx.spawn_in(window, async move |this, cx| {
                            while let Ok(event) = events.recv().await {
                                if this
                                    .update_in(cx, |this, window, cx| {
                                        this.receive(event, window, cx)
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        }));
                    }
                    Err(e) => {
                        this.account = "Connection failed".into();
                        this.error = Some(format!("{e:#}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    /// Runs `claude auth login`, which opens the browser, then connects.
    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.login.is_some() || self.busy() {
            return;
        }
        let Some(root) = self.root.clone() else {
            self.fail("Open a project directory first.", cx);
            return;
        };
        let config = Self::config(cx);
        self.error = None;
        self.account = "Finish signing in in your browser…".into();
        self.login = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    client::sign_in(&config.executable, &root, config.cloud_provider).await
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.login = None;
                match result {
                    Ok(()) => this.connect(window, cx),
                    Err(e) => {
                        this.account = "Not signed in".into();
                        this.error = Some(format!("{e:#}"));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        self.login = None;
        self.account = "Sign-in cancelled".into();
        cx.notify();
    }
    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if self.client.is_some() {
            self.connect(window, cx);
        } else {
            self.conversation = Conversation::default();
            self.error = None;
            cx.notify();
        }
    }
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (Some(client), Some(_)) = (self.client.clone(), self.root.clone()) else {
            self.fail("Open a project and connect to Claude first.", cx);
            return;
        };
        let prompt = self.prompt.read(cx).value().to_string();
        if prompt.trim().is_empty() {
            return;
        }
        if prompt.len() > 128_000 {
            self.fail("Keep the prompt below 128 KB.", cx);
            return;
        }
        let mut text = prompt;
        if let Some(attachment) = &self.attachment {
            text.push_str("\n\nEditor context:\n");
            text.push_str(attachment);
        }
        // Permission settings apply to the next task without restarting the CLI.
        let mode = state::permission_mode(&Self::config(cx));
        let set_mode = (mode != self.active.permission_mode).then_some(mode);
        let set_model = (self.model != self.active.model).then(|| self.model.clone());
        let session = self.conversation.session.clone();
        self.conversation.user(&text);
        self.conversation.running = true;
        self.conversation.error = None;
        self.error = None;
        self.working = true;
        self.scroll.scroll_to_bottom();
        self.last_activity = Some(Instant::now());
        // Re-render once a second so the status line can report a long silence.
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let running = this
                    .update(cx, |this, cx| {
                        if this.quiet_for().is_some() {
                            cx.notify();
                        }
                        this.conversation.running
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        }));
        cx.emit(PanelEvent::Busy(true));
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let configure = (set_mode, set_model.clone());
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(mode) = configure.0 {
                        client
                            .request(json!({"subtype":"set_permission_mode","mode":mode}))
                            .await?;
                    }
                    if let Some(model) = configure.1 {
                        let model = if model.is_empty() { "default".into() } else { model };
                        client
                            .request(json!({"subtype":"set_model","model":model}))
                            .await?;
                    }
                    client.send_user(text, session).await
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok(()) => {
                        if let Some(mode) = set_mode {
                            this.active.permission_mode = mode;
                        }
                        if let Some(model) = set_model {
                            this.active.model = model;
                        }
                        this.prompt
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        this.attachment = None;
                    }
                    Err(e) => {
                        this.disconnect(cx);
                        this.error = Some(format!(
                            "{e:#}. Connection closed to stop any uncertain task; reconnect to continue."
                        ));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone().filter(|_| !self.working) else {
            self.disconnect(cx);
            return;
        };
        if !self.conversation.running {
            return;
        }
        self.working = true;
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { client.request(json!({"subtype":"interrupt"})).await })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                if let Err(e) = result {
                    this.disconnect(cx);
                    this.error = Some(format!("{e}. Claude disconnected."));
                }
                cx.notify();
            });
            // The CLI ends an interrupted turn with a result message. If it does
            // not, close the connection rather than keep editors locked.
            cx.background_executor()
                .timer(Duration::from_secs(10))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.conversation.running {
                    this.disconnect(cx);
                    this.error =
                        Some("Claude did not stop in time; the connection was closed.".into());
                }
            });
        }));
        cx.notify();
    }
    fn reply(
        &mut self,
        id: String,
        response: Option<Value>,
        subtype: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(client) = self.client.clone() {
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        match response {
                            Some(response) => client.respond(id, response).await,
                            None => client.unsupported(id, &subtype).await,
                        }
                    })
                    .await;
                if let Err(e) = result {
                    let _ = this.update(cx, |this, cx| this.fail(e.to_string(), cx));
                }
            })
            .detach();
        }
    }
    fn approve(&mut self, index: usize, accept: bool, cx: &mut Context<Self>) {
        if index >= self.approvals.len() {
            return;
        }
        let approval = self.approvals.remove(index);
        self.reply(
            approval.id.clone(),
            Some(approval.response(accept)),
            String::new(),
            cx,
        );
        cx.notify();
    }
    fn answer(&mut self, submit: bool, cx: &mut Context<Self>) {
        let Some(question) = self.question.take() else {
            return;
        };
        let response = if submit {
            let answers: Vec<_> = question
                .fields
                .iter()
                .map(|(text, _, input)| (text.clone(), input.read(cx).value().trim().to_owned()))
                .collect();
            state::answer(&question.input, &answers)
        } else {
            json!({"behavior":"deny","message":"The user declined to answer in Tiny Editor."})
        };
        self.reply(question.id, Some(response), String::new(), cx);
        cx.notify();
    }
    fn receive(&mut self, message: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.last_activity = Some(Instant::now());
        match message["type"].as_str().unwrap_or("") {
            "_transport_error" => {
                let error = message["message"]
                    .as_str()
                    .unwrap_or("Claude disconnected")
                    .to_owned();
                self.disconnect(cx);
                self.error = Some(error);
            }
            "control_request" => {
                let id = message["request_id"].as_str().unwrap_or("").to_owned();
                let request = &message["request"];
                let subtype = request["subtype"].as_str().unwrap_or("").to_owned();
                if subtype != "can_use_tool" || !self.conversation.running {
                    self.reply(id, None, subtype, cx);
                } else if request["tool_name"] == "AskUserQuestion" && self.question.is_none() {
                    let fields = state::questions(&request["input"])
                        .into_iter()
                        .map(|q| {
                            let label = if q.options.is_empty() {
                                q.text.clone()
                            } else {
                                format!("{}\n{}", q.text, q.options.join(" / "))
                            };
                            let input =
                                cx.new(|cx| InputState::new(window, cx).placeholder("Your answer"));
                            (q.text, label, input)
                        })
                        .collect();
                    self.question = Some(PendingQuestion {
                        id,
                        input: request["input"].clone(),
                        fields,
                    });
                } else {
                    let approval = Approval::from_request(id, request);
                    if self.approvals.len() < 32 {
                        self.approvals.push(approval);
                    } else {
                        self.reply(
                            approval.id.clone(),
                            Some(approval.response(false)),
                            subtype,
                            cx,
                        );
                    }
                }
                self.scroll.scroll_to_bottom();
            }
            "control_cancel_request" => {
                let id = message["request_id"].as_str().unwrap_or("");
                self.approvals.retain(|a| a.id != id);
                if self.question.as_ref().is_some_and(|q| q.id == id) {
                    self.question = None;
                }
            }
            _ => {
                if self.conversation.message(&message) {
                    self.approvals.clear();
                    self.question = None;
                    cx.emit(PanelEvent::Busy(false));
                    if let Some(root) = &self.root {
                        cx.emit(PanelEvent::FilesChanged(root.clone()));
                    }
                }
            }
        }
        cx.notify();
    }
}
