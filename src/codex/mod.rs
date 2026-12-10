pub(crate) mod attachment;
mod client;
mod state;
#[cfg(test)]
mod tests;
mod view;

use crate::settings::{CodexConfig, Settings};
use client::Client;
use gpui_kit::{
    component::input::{InputState, TextareaState},
    *,
};
use serde_json::{Value, json};
use state::{Approval, Conversation, thread_options};
use std::path::PathBuf;

pub(crate) enum PanelEvent {
    Send,
    Attach,
    Busy(bool),
    FilesChanged(PathBuf),
    Review(String),
    Close,
}
type UserQuestion = (Value, Vec<(String, String, Entity<InputState>)>);

pub(crate) struct CodexPanel {
    root: Option<PathBuf>,
    client: Option<Client>,
    conversation: Conversation,
    prompt: Entity<TextareaState>,
    attachment: Option<String>,
    account: String,
    models: Vec<(String, String)>,
    model: String,
    history: Vec<Value>,
    history_visible: bool,
    approvals: Vec<Approval>,
    question: Option<UserQuestion>,
    login_id: Option<String>,
    error: Option<String>,
    working: bool,
    scroll: ScrollHandle,
    _operation: Option<Task<()>>,
    _events: Option<Task<()>>,
}
impl EventEmitter<PanelEvent> for CodexPanel {}
impl CodexPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            root: None,
            client: None,
            conversation: Conversation::default(),
            prompt: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("Ask Codex about this project…")
                    .rows(3)
            }),
            attachment: None,
            account: "Not connected".into(),
            models: vec![],
            model: String::new(),
            history: vec![],
            history_visible: false,
            approvals: vec![],
            question: None,
            login_id: None,
            error: None,
            working: false,
            scroll: ScrollHandle::new(),
            _operation: None,
            _events: None,
        }
    }
    fn config(cx: &App) -> CodexConfig {
        cx.try_global::<Settings>()
            .map(|s| s.config.codex.clone())
            .unwrap_or_default()
    }
    pub fn busy(&self) -> bool {
        self.conversation.running || self.working
    }
    pub fn opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.root.is_none() {
            return;
        }
        if self.client.is_none() {
            self.connect(window, cx);
        } else {
            self.request(
                "account/read",
                json!({"refreshToken":false}),
                window,
                cx,
                |this, result, window, cx| {
                    match result {
                        Ok(value) => this.set_account(&value),
                        Err(e) => {
                            this.error = Some(e.to_string());
                            return;
                        }
                    }
                    this.request(
                        "model/list",
                        json!({"limit":100}),
                        window,
                        cx,
                        |this, result, _, _| match result {
                            Ok(value) => this.set_models(&value),
                            Err(e) => this.error = Some(e.to_string()),
                        },
                    );
                },
            );
        }
    }
    pub fn set_directory(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.root.as_ref() == Some(&root) {
            return;
        }
        self.disconnect(cx);
        self.root = Some(root);
        self.attachment = None;
        self.history.clear();
        self.history_visible = false;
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
            prompt: Some("Attach file to Codex".into()),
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
        self._operation = None;
        self._events = None;
        self.client = None;
        self.conversation = Conversation::default();
        self.approvals.clear();
        self.question = None;
        self.working = false;
        self.login_id = None;
        self.account = "Not connected".into();
        cx.emit(PanelEvent::Busy(false));
        if let Some(root) = &self.root {
            cx.emit(PanelEvent::FilesChanged(root.clone()));
        }
        cx.notify();
    }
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
        self.model = config.model;
        self.working = true;
        self.error = None;
        self.account = "Connecting…".into();
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (client, events) = Client::start(&config.executable, &root).await?;
                    let account = client
                        .request("account/read", json!({"refreshToken":false}))
                        .await;
                    let models = client.request("model/list", json!({"limit":100})).await;
                    Ok::<_, anyhow::Error>((client, events, account, models))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok((client, events, account, models)) => {
                        this.client = Some(client);
                        match account {
                            Ok(value) => this.set_account(&value),
                            Err(e) => {
                                this.account = "Account unavailable".into();
                                this.error = Some(e.to_string());
                            }
                        }
                        match models {
                            Ok(value) => this.set_models(&value),
                            Err(e) => this.error = Some(e.to_string()),
                        }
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
    fn set_models(&mut self, value: &Value) {
        self.models = value["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                Some((
                    m["model"].as_str()?.into(),
                    m["displayName"].as_str().unwrap_or("Model").into(),
                ))
            })
            .collect();
    }
    fn set_account(&mut self, value: &Value) {
        let account = &value["account"];
        self.account = if account.is_null() {
            if value["requiresOpenaiAuth"] == false {
                "Configured provider".into()
            } else {
                "Sign in to Codex to send messages".into()
            }
        } else {
            format!(
                "{}{}",
                account["type"].as_str().unwrap_or("Connected"),
                account["email"]
                    .as_str()
                    .map(|s| format!(" · {s}"))
                    .unwrap_or_default()
            )
        };
    }
    fn request(
        &mut self,
        method: &'static str,
        params: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, anyhow::Result<Value>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.working {
            return;
        }
        let Some(client) = self.client.clone() else {
            self.fail("Connect to Codex first.", cx);
            return;
        };
        self.working = true;
        self.error = None;
        self._operation = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { client.request(method, params).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                done(this, result, window, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request(
            "account/login/start",
            json!({"type":"chatgpt"}),
            window,
            cx,
            |this, result, _, cx| match result {
                Ok(value) => {
                    this.login_id = value["loginId"].as_str().map(str::to_owned);
                    if let Some(url) = value["authUrl"].as_str().filter(|u| state::login_url(u)) {
                        cx.open_url(url);
                        this.account = "Finish signing in in your browser…".into();
                    } else {
                        this.error = Some("Codex returned an unsupported sign-in URL.".into());
                    }
                }
                Err(e) => this.error = Some(e.to_string()),
            },
        );
    }
    fn refresh_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request(
            "account/read",
            json!({"refreshToken":false}),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(value) => this.set_account(&value),
                Err(e) => this.error = Some(e.to_string()),
            },
        );
    }
    fn load_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request(
            "thread/list",
            json!({"cwd":self.root,"limit":100,"sortKey":"updated_at","currentAccountOnly":true}),
            window,
            cx,
            |this, result, _, _| match result {
                Ok(value) => {
                    this.history = value["data"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|t| t["originator"] == "tiny_editor")
                        .cloned()
                        .collect();
                    this.history_visible = true;
                }
                Err(e) => this.error = Some(e.to_string()),
            },
        );
    }
    fn resume(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(root) = &self.root else {
            return;
        };
        let mut params = thread_options(root, &Self::config(cx));
        params["threadId"] = id.into();
        self.request(
            "thread/resume",
            params,
            window,
            cx,
            |this, result, window, cx| match result {
                Ok(value) => {
                    this.conversation.resume(&value["thread"]);
                    this.history_visible = false;
                    cx.emit(PanelEvent::Busy(this.conversation.running));
                    if value["thread"]["historyMode"] == "paginated" {
                        this.request(
                            "thread/turns/list",
                            json!({"threadId":this.conversation.thread,"itemsView":"full","sortDirection":"desc","limit":50}),
                            window, cx, |this, result, _, cx| match result {
                                Ok(page) => {
                                    let mut turns = page["data"].as_array().cloned().unwrap_or_default();
                                    turns.reverse();
                                    let thread = json!({"id":this.conversation.thread,"turns":turns});
                                    this.conversation.resume(&thread);
                                    if !page["nextCursor"].is_null() {
                                        this.error = Some("Showing the latest 50 turns of this conversation.".into());
                                    }
                                    cx.emit(PanelEvent::Busy(this.conversation.running));
                                }
                                Err(e) => this.error = Some(format!("Could not load conversation history: {e}")),
                            },
                        );
                    }
                }
                Err(e) => this.error = Some(e.to_string()),
            },
        );
    }
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (Some(client), Some(root)) = (self.client.clone(), self.root.clone()) else {
            self.fail("Open a project and connect to Codex first.", cx);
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
        let mut config = Self::config(cx);
        config.model = self.model.clone();
        let thread = self.conversation.thread.clone();
        self.conversation.running = true;
        self.conversation.diff.clear();
        self.conversation.error = None;
        self.error = None;
        self.working = true;
        cx.emit(PanelEvent::Busy(true));
        self._operation = Some(cx.spawn_in(window, async move |this,cx| {
            let thread_result = if let Some(thread) = thread { Ok(thread) } else {
                let client = client.clone(); let params = thread_options(&root,&config);
                cx.background_executor().spawn(async move { let value = client.request("thread/start",params).await?; value["thread"]["id"].as_str().map(str::to_owned).ok_or_else(||anyhow::anyhow!("Codex returned no thread id")) }).await
            };
            let result = match thread_result {
                Ok(thread) => {
                    if this.update(cx, |this,cx| { this.conversation.thread=Some(thread.clone()); cx.notify(); }).is_err() { return; }
                    let policy = if config.read_only { json!({"type":"readOnly","networkAccess":false}) } else { json!({"type":"workspaceWrite","writableRoots":[root],"networkAccess":false}) };
                    cx.background_executor().spawn(async move { client.request("turn/start",json!({"threadId":thread,"input":[{"type":"text","text":text}],"model":if config.model.is_empty(){None}else{Some(config.model)},"approvalPolicy":"on-request","approvalsReviewer":"user","sandboxPolicy":policy})).await }).await
                }
                Err(e)=>Err(e)
            };
            let _ = this.update_in(cx, |this,window,cx| {
                this.working=false;
                match result {
                    Ok(value)=>{
                        if this.conversation.running { this.conversation.turn=value["turn"]["id"].as_str().map(str::to_owned); }
                        this.prompt.update(cx,|input,cx|input.set_value("",window,cx)); this.attachment=None;
                    }
                    Err(e)=>{ this.disconnect(cx); this.error=Some(format!("{e:#}. Connection closed to stop any uncertain task; reconnect and check History.")); }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working || self.conversation.turn.is_none() {
            self.disconnect(cx);
            return;
        }
        self.request(
            "turn/interrupt",
            json!({"threadId":self.conversation.thread,"turnId":self.conversation.turn}),
            window,
            cx,
            |this, result, _, cx| {
                if let Err(e) = result {
                    this.disconnect(cx);
                    this.error = Some(format!("{e}. Codex disconnected."));
                }
            },
        );
    }
    fn reply(&mut self, id: Value, result: Option<Value>, cx: &mut Context<Self>) {
        if let Some(client) = self.client.clone() {
            cx.spawn(async move |this, cx| {
                let response = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some(result) = result {
                            client.respond(id, result).await
                        } else {
                            client.unsupported(id).await
                        }
                    })
                    .await;
                if let Err(e) = response {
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
        self.reply(approval.id.clone(), Some(approval.response(accept)), cx);
        cx.notify();
    }
    fn receive(&mut self, message: Value, window: &mut Window, cx: &mut Context<Self>) {
        let method = message["method"].as_str().unwrap_or("");
        let params = &message["params"];
        if let Some(id) = message.get("id") {
            if params["threadId"].as_str() != self.conversation.thread.as_deref()
                || self
                    .conversation
                    .turn
                    .as_deref()
                    .zip(params["turnId"].as_str())
                    .is_some_and(|(active, requested)| active != requested)
            {
                self.reply(id.clone(), None, cx);
                return;
            }
            if Approval::supported(method) {
                if self.approvals.len() < 32 {
                    self.approvals.push(Approval {
                        id: id.clone(),
                        method: method.into(),
                        params: params.clone(),
                    });
                } else {
                    let a = Approval {
                        id: id.clone(),
                        method: method.into(),
                        params: params.clone(),
                    };
                    self.reply(id.clone(), Some(a.response(false)), cx);
                }
            } else if method == "item/tool/requestUserInput" && self.question.is_none() {
                let questions = params["questions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|q| {
                        let options = q["options"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v["label"].as_str())
                            .collect::<Vec<_>>()
                            .join(" / ");
                        (
                            q["id"].as_str().unwrap_or("").into(),
                            format!("{}\n{}", q["question"].as_str().unwrap_or(""), options),
                            cx.new(|cx| InputState::new(window, cx).placeholder("Your answer")),
                        )
                    })
                    .collect();
                self.question = Some((id.clone(), questions));
            } else if method == "mcpServer/elicitation/request" {
                self.reply(
                    id.clone(),
                    Some(json!({"action":"decline","content":null})),
                    cx,
                );
                self.error=Some("Codex requested an MCP form this client cannot display. The request was declined.".into());
            } else {
                self.reply(id.clone(), None, cx);
                self.error = Some(format!("Unsupported Codex request: {method}"));
            }
            self.scroll.scroll_to_bottom();
        } else {
            match method {
                "_transport/error" => {
                    let error = params["message"]
                        .as_str()
                        .unwrap_or("Codex disconnected")
                        .to_owned();
                    self.disconnect(cx);
                    self.error = Some(error);
                }
                "account/login/completed" => {
                    self.login_id = None;
                    if params["success"] == true {
                        self.refresh_account(window, cx);
                    } else {
                        self.error =
                            Some(params["error"].as_str().unwrap_or("Sign-in failed").into());
                    }
                }
                "account/updated" => {
                    self.account = format!(
                        "{}{}",
                        params["authMode"].as_str().unwrap_or("Signed out"),
                        params["planType"]
                            .as_str()
                            .map(|v| format!(" · {v}"))
                            .unwrap_or_default()
                    )
                }
                "serverRequest/resolved" => {
                    self.approvals.retain(|a| a.id != params["requestId"]);
                    if self
                        .question
                        .as_ref()
                        .is_some_and(|(id, _)| id == &params["requestId"])
                    {
                        self.question = None;
                    }
                }
                _ => {
                    if self.conversation.event(method, params) {
                        self.approvals.clear();
                        self.question = None;
                        cx.emit(PanelEvent::Busy(false));
                        if let Some(root) = &self.root {
                            cx.emit(PanelEvent::FilesChanged(root.clone()));
                        }
                    }
                }
            }
        }
        cx.notify();
    }
}
