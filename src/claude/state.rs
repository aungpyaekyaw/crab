use serde_json::{Value, json};
use std::collections::HashSet;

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
    pub session: Option<String>,
    pub running: bool,
    pub rows: Vec<Row>,
    pub error: Option<String>,
    /// Actionable explanation of an API failure reported during this turn.
    api_error: Option<String>,
    pub cost: f64,
    /// Id of the top-level assistant message currently streaming.
    streaming: Option<String>,
    /// Reply rows whose final text has arrived; later text gets its own row.
    settled: HashSet<String>,
    user_rows: usize,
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

    /// Records a prompt sent by this client. The CLI does not echo user text.
    pub fn user(&mut self, text: &str) {
        self.user_rows += 1;
        let id = format!("user-{}", self.user_rows);
        self.row(&id, RowKind::User, "You", text, false);
    }

    /// Applies one stream-json message. Returns true when the turn finished, so
    /// project files should be refreshed (including failed or interrupted turns).
    pub fn message(&mut self, message: &Value) -> bool {
        let subagent = !message["parent_tool_use_id"].is_null();
        match message["type"].as_str().unwrap_or("") {
            "system" => match message["subtype"].as_str().unwrap_or("") {
                "init" => {
                    self.session = message["session_id"].as_str().map(str::to_owned);
                }
                "compact_boundary" => self.row(
                    &format!("compact-{}", self.rows.len()),
                    RowKind::Activity,
                    "Context",
                    "Earlier conversation was summarized to free context.",
                    false,
                ),
                _ => {}
            },
            "stream_event" if !subagent => self.stream(&message["event"]),
            "assistant" => self.assistant(message, subagent),
            "user" => self.tool_results(&message["message"]["content"]),
            "result" => {
                self.running = false;
                self.streaming = None;
                self.settled.clear();
                if let Some(session) = message["session_id"].as_str() {
                    self.session = Some(session.into());
                }
                self.cost += message["total_cost_usd"].as_f64().unwrap_or(0.);
                let api_error = self.api_error.take();
                self.error = if message["is_error"] == true
                    || message["subtype"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("error"))
                {
                    Some(api_error.unwrap_or_else(|| result_error(message)))
                } else {
                    None
                };
                return true;
            }
            _ => {}
        }
        false
    }

    fn stream(&mut self, event: &Value) {
        match event["type"].as_str().unwrap_or("") {
            "message_start" => {
                self.streaming = event["message"]["id"].as_str().map(str::to_owned);
            }
            "content_block_delta" if event["delta"]["type"] == "text_delta" => {
                let Some(message) = self.streaming.clone() else {
                    return;
                };
                let id = format!("{message}:{}", event["index"].as_u64().unwrap_or(0));
                self.row(
                    &id,
                    RowKind::Assistant,
                    "Claude",
                    event["delta"]["text"].as_str().unwrap_or(""),
                    true,
                );
            }
            _ => {}
        }
    }

    fn assistant(&mut self, message: &Value, subagent: bool) {
        let inner = &message["message"];
        let id = inner["id"]
            .as_str()
            .or(message["uuid"].as_str())
            .unwrap_or("assistant")
            .to_owned();
        if let Some(error) = message["error"].as_str() {
            // API failures (authentication, rate limits) arrive as a synthetic reply,
            // usually after the CLI has retried for a while.
            let explanation = api_error(error);
            self.error = Some(explanation.clone());
            self.api_error = Some(explanation);
        }
        for (index, block) in inner["content"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            match block["type"].as_str().unwrap_or("") {
                "text" => {
                    let text = block["text"].as_str().unwrap_or("");
                    if text.trim().is_empty() {
                        continue;
                    }
                    if subagent {
                        let row = format!("{id}:{index}:subagent");
                        self.row(&row, RowKind::Activity, "Subagent", text, false);
                        continue;
                    }
                    // The CLI may split one message into several, one block each, so
                    // block indexes differ from the streamed ones. Match the streamed
                    // row of this message whose text this block completes.
                    let prefix = format!("{id}:");
                    let row = self
                        .rows
                        .iter()
                        .find(|r| {
                            r.kind == RowKind::Assistant
                                && r.id.starts_with(&prefix)
                                && !self.settled.contains(&r.id)
                                && text.starts_with(r.text.as_str())
                        })
                        .map(|r| r.id.clone())
                        .unwrap_or_else(|| format!("{id}:final-{}", self.settled.len()));
                    self.row(&row, RowKind::Assistant, "Claude", text, false);
                    self.settled.insert(row);
                }
                "tool_use" => {
                    let tool = block["id"].as_str().unwrap_or("tool");
                    let name = block["name"].as_str().unwrap_or("Tool");
                    let title = format!(
                        "{}{name}{}",
                        if subagent { "Subagent · " } else { "" },
                        summary(name, &block["input"])
                            .map(|s| format!(" · {s}"))
                            .unwrap_or_default()
                    );
                    let input = serde_json::to_string_pretty(&block["input"]).unwrap_or_default();
                    self.row(tool, RowKind::Activity, &title, &input, false);
                }
                _ => {}
            }
        }
    }

    fn tool_results(&mut self, content: &Value) {
        for block in content.as_array().into_iter().flatten() {
            if block["type"] != "tool_result" {
                continue;
            }
            let Some(id) = block["tool_use_id"].as_str() else {
                continue;
            };
            let output = match &block["content"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            if block["is_error"] == true
                && let Some(row) = self.rows.iter_mut().find(|r| r.id == id)
                && !row.title.ends_with(" · failed")
            {
                row.title.push_str(" · failed");
            }
            self.row(
                id,
                RowKind::Activity,
                "Tool",
                &format!("\n\n{output}"),
                true,
            );
        }
    }
}

fn summary(tool: &str, input: &Value) -> Option<String> {
    let value = match tool {
        "Bash" => input["description"].as_str().or(input["command"].as_str()),
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => input["file_path"]
            .as_str()
            .or(input["notebook_path"].as_str()),
        "Grep" | "Glob" => input["pattern"].as_str(),
        "WebFetch" => input["url"].as_str(),
        "WebSearch" => input["query"].as_str(),
        "Task" | "Agent" => input["description"].as_str(),
        _ => None,
    }?;
    Some(
        value
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect(),
    )
}

fn api_error(code: &str) -> String {
    match code {
        "authentication_failed" => "Claude Code could not authenticate. The panel runs `claude` with \
            Tiny Editor's environment, so it uses the same credentials as your shell: for Amazon \
            Bedrock, AWS_BEARER_TOKEN_BEDROCK or your AWS profile; otherwise `claude auth login`. \
            Check that `claude -p hello` works in a terminal, then restart Tiny Editor from that \
            shell and reconnect."
            .into(),
        "billing_error" => {
            "Claude Code reported a billing problem with its account. Check the account's billing, then reconnect."
                .into()
        }
        "rate_limit" => "Claude Code hit a rate or usage limit. Wait, then try again.".into(),
        other => format!("Claude request failed ({other})."),
    }
}

fn result_error(message: &Value) -> String {
    let detail = message["result"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            message["errors"].as_array().map(|errors| {
                errors
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        })
        .filter(|s| !s.is_empty());
    match message["subtype"].as_str().unwrap_or("") {
        "error_max_turns" => "Claude stopped after reaching the turn limit.".into(),
        "error_during_execution" => detail.unwrap_or_else(|| "Claude stopped this task.".into()),
        _ => detail.unwrap_or_else(|| "Claude could not complete this task.".into()),
    }
}

/// A `can_use_tool` control request waiting for Allow once / Deny.
#[derive(Clone)]
pub(super) struct Approval {
    pub id: String,
    pub tool: String,
    pub input: Value,
    pub reason: Option<String>,
}
impl Approval {
    pub fn from_request(id: String, request: &Value) -> Self {
        Self {
            id,
            tool: request["tool_name"].as_str().unwrap_or("Tool").into(),
            input: request["input"].clone(),
            reason: request["decision_reason"]
                .as_str()
                .or(request["blocked_path"].as_str())
                .map(str::to_owned),
        }
    }
    pub fn response(&self, accept: bool) -> Value {
        if accept {
            json!({"behavior":"allow","updatedInput":self.input})
        } else {
            json!({"behavior":"deny","message":"The user denied this request in Tiny Editor."})
        }
    }
    pub fn title(&self) -> String {
        if self.tool == "ExitPlanMode" {
            "Claude wants to start editing with this plan".into()
        } else {
            format!("Allow {}?", self.tool)
        }
    }
    pub fn description(&self) -> String {
        let detail = match self.tool.as_str() {
            "Bash" => format!(
                "{}\n{}",
                self.input["command"].as_str().unwrap_or(""),
                self.input["description"].as_str().unwrap_or("")
            ),
            "ExitPlanMode" => self.input["plan"].as_str().unwrap_or("").into(),
            "Write" => format!(
                "Write {}",
                self.input["file_path"].as_str().unwrap_or("a file")
            ),
            "Edit" | "MultiEdit" => format!(
                "Edit {}",
                self.input["file_path"].as_str().unwrap_or("a file")
            ),
            _ => serde_json::to_string_pretty(&self.input).unwrap_or_default(),
        };
        let detail: String = detail.trim().chars().take(4000).collect();
        match &self.reason {
            Some(reason) => format!("{detail}\n{reason}"),
            None => detail,
        }
    }
}

/// An `AskUserQuestion` tool call: each question and its option labels.
pub(super) struct Question {
    pub text: String,
    pub options: Vec<String>,
}
pub(super) fn questions(input: &Value) -> Vec<Question> {
    input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| Question {
            text: q["question"].as_str().unwrap_or("").into(),
            options: q["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|o| o["label"].as_str().map(str::to_owned))
                .collect(),
        })
        .collect()
}
/// Answers are keyed by question text, as the CLI's AskUserQuestion tool expects.
pub(super) fn answer(input: &Value, answers: &[(String, String)]) -> Value {
    let mut updated = input.clone();
    updated["answers"] = answers
        .iter()
        .map(|(question, answer)| (question.clone(), Value::String(answer.clone())))
        .collect::<serde_json::Map<_, _>>()
        .into();
    json!({"behavior":"allow","updatedInput":updated})
}

pub(super) fn permission_mode(config: &crate::settings::ClaudeConfig) -> &'static str {
    if config.read_only {
        "plan"
    } else {
        "acceptEdits"
    }
}

/// Account line from the `initialize` response, falling back to `auth status`.
pub(super) fn account(init: &Value, status: &Value) -> String {
    let mut parts = Vec::new();
    for source in [&init["account"], status] {
        for key in ["email", "subscriptionType", "organization"] {
            if let Some(value) = source[key].as_str().filter(|v| !v.is_empty())
                && !parts.iter().any(|p| p == value)
            {
                parts.push(value.to_owned());
            }
        }
    }
    if parts.is_empty()
        && let Some(provider) = status["apiProvider"].as_str()
        && provider != "firstParty"
    {
        parts.push(format!("Cloud provider · {provider}"));
    }
    if parts.is_empty() {
        "Connected".into()
    } else {
        parts.join(" · ")
    }
}

pub(super) fn models(init: &Value) -> Vec<(String, String)> {
    init["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let value = m["value"].as_str()?;
            (value != "default").then(|| {
                (
                    value.to_owned(),
                    m["displayName"].as_str().unwrap_or(value).to_owned(),
                )
            })
        })
        .collect()
}
