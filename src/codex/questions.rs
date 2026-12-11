use super::*;
use gpui_kit::component::input::InputEvent;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Question {
    pub id: String,
    #[serde(default)]
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Option<Vec<QuestionOption>>,
    #[serde(default)]
    pub is_other: bool,
    #[serde(default)]
    pub is_secret: bool,
}

#[derive(Deserialize)]
pub(super) struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

pub(super) struct QuestionField {
    pub question: Question,
    pub selected: Option<usize>,
    pub input: Entity<InputState>,
    _subscription: Subscription,
}

impl QuestionField {
    pub fn options(&self) -> &[QuestionOption] {
        self.question.options.as_deref().unwrap_or_default()
    }

    pub fn allows_text(&self) -> bool {
        self.options().is_empty() || self.question.is_other
    }

    fn answer(&self, cx: &App) -> Option<String> {
        if let Some(option) = self.selected.and_then(|i| self.options().get(i)) {
            return Some(option.label.clone());
        }
        let text = self.input.read(cx).value().to_string();
        (self.allows_text() && !text.trim().is_empty()).then_some(text)
    }
}

pub(super) struct UserQuestion {
    pub id: Value,
    pub fields: Vec<QuestionField>,
}

impl UserQuestion {
    pub fn response(&self, cx: &App) -> Option<Value> {
        let answers = self
            .fields
            .iter()
            .map(|field| {
                Some((
                    field.question.id.clone(),
                    json!({"answers": [field.answer(cx)?]}),
                ))
            })
            .collect::<Option<serde_json::Map<_, _>>>()?;
        Some(json!({"answers": answers}))
    }
}

impl CodexPanel {
    pub(super) fn receive_question(
        &mut self,
        id: Value,
        params: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A repeated request must not erase an answer the user is editing.
        if self.questions.iter().any(|q| q.id == id) {
            return;
        }
        let parsed = serde_json::from_value::<Vec<Question>>(params["questions"].clone());
        let Ok(questions) = parsed else {
            self.reply(id, None, cx);
            self.error = Some("Codex sent an invalid question form.".into());
            return;
        };
        let mut ids = std::collections::HashSet::new();
        if questions.is_empty()
            || questions
                .iter()
                .any(|q| q.id.is_empty() || !ids.insert(&q.id))
            || self.questions.len() >= 32
        {
            self.reply(id, None, cx);
            self.error = Some("Codex sent an empty, duplicate, or excessive question form.".into());
            return;
        }
        let fields = questions
            .into_iter()
            .map(|question| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Your answer")
                        .masked(question.is_secret)
                });
                let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        for request in &mut this.questions {
                            for field in &mut request.fields {
                                if field.input == input {
                                    field.selected = None;
                                }
                            }
                        }
                        cx.notify();
                    }
                });
                QuestionField {
                    question,
                    selected: None,
                    input,
                    _subscription: subscription,
                }
            })
            .collect();
        self.questions.push(UserQuestion { id, fields });
    }

    pub(super) fn answer_question(&mut self, cx: &mut Context<Self>) {
        let Some(response) = self.questions.first().and_then(|q| q.response(cx)) else {
            return;
        };
        let question = self.questions.remove(0);
        self.reply(question.id, Some(response), cx);
        cx.notify();
    }
}
