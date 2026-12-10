use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    User,
    Assistant,
    Activity,
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub id: String,
    pub kind: RowKind,
    pub title: String,
    pub text: String,
    pub expanded: bool,
}
#[derive(Default)]
pub(super) struct Conversation {
    pub thread: Option<String>,
    pub turn: Option<String>,
    pub running: bool,
    pub rows: Vec<Row>,
    pub diff: String,
    pub error: Option<String>,
}
impl Conversation {
    pub fn row(&mut self, id: &str, kind: RowKind, title: &str, text: &str, append: bool) {
        // shortcut: retain 500 visible items; add transcript virtualization for longer sessions.
        let row = if let Some(index) = self.rows.iter().position(|r| r.id == id) {
            &mut self.rows[index]
        } else {
            if self.rows.len() >= 500 {
                self.rows.remove(0);
            }
            self.rows.push(Row {
                id: id.into(),
                kind,
                title: title.into(),
                text: String::new(),
                expanded: false,
            });
            self.rows.last_mut().unwrap()
        };
        if !append {
            row.kind = kind;
            row.title = title.into();
            row.text.clear();
        }
        let available = 256_000usize.saturating_sub(row.text.len());
        row.text
            .push_str(&text[..text.floor_char_boundary(available.min(text.len()))]);
    }
    pub fn item(&mut self, item: &Value) {
        let id = item["id"].as_str().unwrap_or("unknown");
        match item["type"].as_str().unwrap_or("") {
            "agentMessage" => {
                let (kind, title) = if item["phase"] == "commentary" {
                    (RowKind::Activity, "Progress")
                } else {
                    (RowKind::Assistant, "Codex")
                };
                self.row(id, kind, title, item["text"].as_str().unwrap_or(""), false);
            }
            "userMessage" => {
                let text = item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                self.row(id, RowKind::User, "You", &text, false);
            }
            "commandExecution" => self.row(
                id,
                RowKind::Activity,
                &format!("Command · {}", item["status"].as_str().unwrap_or("running")),
                &format!(
                    "{}\n{}\n{}",
                    item["command"].as_str().unwrap_or(""),
                    item["status"].as_str().unwrap_or(""),
                    item["aggregatedOutput"].as_str().unwrap_or("")
                ),
                false,
            ),
            "fileChange" => self.row(
                id,
                RowKind::Activity,
                &format!(
                    "File changes · {}",
                    item["status"].as_str().unwrap_or("pending")
                ),
                &item["changes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        format!(
                            "{}\n{}",
                            c["path"].as_str().unwrap_or(""),
                            c["diff"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                false,
            ),
            "plan" => self.row(
                id,
                RowKind::Activity,
                "Plan",
                item["text"].as_str().unwrap_or(""),
                false,
            ),
            "mcpToolCall" => self.row(
                id,
                RowKind::Activity,
                "Tool",
                &format!(
                    "{} / {} · {}",
                    item["server"].as_str().unwrap_or(""),
                    item["tool"].as_str().unwrap_or(""),
                    item["status"].as_str().unwrap_or("")
                ),
                false,
            ),
            _ => {}
        }
    }
    // Returns true when files should be refreshed, including interrupted/failed turns.
    pub fn event(&mut self, method: &str, params: &Value) -> bool {
        if params["threadId"].as_str() != self.thread.as_deref() {
            return false;
        }
        if let (Some(active), Some(turn)) = (&self.turn, params["turnId"].as_str())
            && turn != active
        {
            return false;
        }
        match method {
            "turn/started" => {
                self.turn = params["turn"]["id"].as_str().map(str::to_owned);
                self.running = true;
            }
            "turn/completed" => {
                if self
                    .turn
                    .as_deref()
                    .is_some_and(|id| Some(id) != params["turn"]["id"].as_str())
                {
                    return false;
                }
                self.running = false;
                self.turn = None;
                self.error = params["turn"]["error"]["message"]
                    .as_str()
                    .map(str::to_owned);
                return true;
            }
            "item/started" | "item/completed" => self.item(&params["item"]),
            "item/agentMessage/delta" => self.row(
                params["itemId"].as_str().unwrap_or("message"),
                RowKind::Assistant,
                "Codex",
                params["delta"].as_str().unwrap_or(""),
                true,
            ),
            "item/commandExecution/outputDelta" => self.row(
                params["itemId"].as_str().unwrap_or("command"),
                RowKind::Activity,
                "Command",
                params["delta"].as_str().unwrap_or(""),
                true,
            ),
            "turn/diff/updated" => self.diff = params["diff"].as_str().unwrap_or("").into(),
            "turn/plan/updated" => self.row(
                "plan",
                RowKind::Activity,
                "Plan",
                &params["plan"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|step| {
                        format!(
                            "{}: {}",
                            step["status"].as_str().unwrap_or(""),
                            step["step"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                false,
            ),
            "error" => {
                self.error = params["error"]["message"].as_str().map(str::to_owned);
            }
            _ => {}
        }
        false
    }
    pub fn resume(&mut self, thread: &Value) {
        *self = Self::default();
        self.thread = thread["id"].as_str().map(str::to_owned);
        for turn in thread["turns"].as_array().into_iter().flatten() {
            for item in turn["items"].as_array().into_iter().flatten() {
                self.item(item);
            }
            if turn["status"] == "inProgress" {
                self.running = true;
                self.turn = turn["id"].as_str().map(str::to_owned);
            }
        }
    }
}
#[derive(Clone)]
pub(super) struct Approval {
    pub id: Value,
    pub method: String,
    pub params: Value,
}
impl Approval {
    pub fn supported(method: &str) -> bool {
        matches!(
            method,
            "item/commandExecution/requestApproval"
                | "item/fileChange/requestApproval"
                | "item/permissions/requestApproval"
        )
    }
    pub fn response(&self, accept: bool) -> Value {
        if self.method == "item/permissions/requestApproval" {
            json!({"permissions":if accept { self.params["permissions"].clone() } else { json!({}) },"scope":"turn"})
        } else {
            json!({"decision":if accept { "accept" } else { "decline" }})
        }
    }
    pub fn description(&self) -> String {
        let detail = if self.method == "item/commandExecution/requestApproval" {
            format!(
                "{}\nDirectory: {}",
                self.params["command"]
                    .as_str()
                    .unwrap_or("Command execution"),
                self.params["cwd"].as_str().unwrap_or("")
            )
        } else if self.method == "item/fileChange/requestApproval" {
            "Allow the proposed file changes shown in the conversation.".into()
        } else {
            serde_json::to_string_pretty(&self.params["permissions"]).unwrap_or_default()
        };
        let extras = [
            "networkApprovalContext",
            "additionalPermissions",
            "grantRoot",
        ]
        .into_iter()
        .filter_map(|key| {
            self.params
                .get(key)
                .filter(|v| !v.is_null())
                .map(|v| format!("{key}: {v}"))
        })
        .collect::<Vec<_>>()
        .join("\n");
        format!(
            "{detail}\n{}\n{extras}",
            self.params["reason"].as_str().unwrap_or("")
        )
    }
}
pub(super) fn thread_options(
    root: &std::path::Path,
    config: &crate::settings::CodexConfig,
) -> Value {
    json!({"cwd":root,"model":if config.model.trim().is_empty(){None}else{Some(config.model.trim())},"sandbox":if config.read_only{"read-only"}else{"workspace-write"},"approvalPolicy":"on-request","approvalsReviewer":"user","config":{"model_verbosity":"low"}})
}
pub(super) fn login_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.host_str().is_some_and(|h| {
                h == "chatgpt.com" || h == "openai.com" || h.ends_with(".openai.com")
            })
    })
}
