use super::state::{Row, RowKind};
use super::*;
use gpui_kit::component::Disableable;
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, Textarea},
        label::Label,
        menu::{DropdownMenu, PopupMenuItem},
        radio::Radio,
        text::TextView,
        v_flex,
    },
    prelude::FluentBuilder,
};

impl CodexPanel {
    fn question_form(
        &self,
        request: &questions::UserQuestion,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .id("codex-question")
            .test_support()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .p_2()
            .border_1()
            .border_color(cx.theme().warning)
            .rounded_md()
            .child(
                Label::new("Codex needs your answer")
                    .text_sm()
                    .flex_shrink_0(),
            )
            .child(
                v_flex()
                    .id("codex-question-fields")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_3()
                    .children(request.fields.iter().enumerate().map(|(index, field)| {
                        v_flex()
                            .id(("codex-question-field", index))
                            .test_support()
                            .w_full()
                            .min_w_0()
                            .flex_shrink_0()
                            .gap_2()
                            .when(!field.question.header.is_empty(), |view| {
                                view.child(
                                    Label::new(field.question.header.clone())
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            })
                            .child(Label::new(field.question.question.clone()).text_sm())
                            .children(field.options().iter().enumerate().map(
                                |(option_index, option)| {
                                    Radio::new(SharedString::from(format!(
                                        "codex-question-{index}-option-{option_index}"
                                    )))
                                    .w_full()
                                    .min_w_0()
                                    .small()
                                    .label(option.label.clone())
                                    .checked(field.selected == Some(option_index))
                                    .when(!option.description.is_empty(), |radio| {
                                        radio.child(
                                            Label::new(option.description.clone())
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(field) = this
                                            .questions
                                            .first_mut()
                                            .and_then(|q| q.fields.get_mut(index))
                                        {
                                            field.selected = Some(option_index);
                                        }
                                        cx.notify();
                                    }))
                                },
                            ))
                            .when(field.allows_text(), |view| {
                                view.when(!field.options().is_empty(), |view| {
                                    view.child(Label::new("Or write your own answer").text_xs())
                                })
                                .child(
                                    Input::new(&field.input)
                                        .id(("codex-question-input", index))
                                        .aria_label(field.question.question.clone()),
                                )
                            })
                    })),
            )
            .child(
                Button::new("codex-answer")
                    .primary()
                    .small()
                    .flex_shrink_0()
                    .label("Submit answers")
                    .disabled(request.response(cx).is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.answer_question(cx))),
            )
            .into_any_element()
    }

    fn transcript_row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let container = v_flex()
            .id(("codex-message", index))
            .test_support()
            .w_full()
            .min_w_0()
            .gap_2();
        match row.kind {
            RowKind::User => container
                .p_3()
                .bg(cx.theme().muted)
                .rounded_md()
                .child(Label::new(row.text.clone()).text_sm())
                .into_any_element(),
            RowKind::Assistant => container
                .py_2()
                .child(
                    TextView::markdown(
                        SharedString::from(format!("codex-reply-{}", row.id)),
                        row.text.clone(),
                    )
                    .selectable(true)
                    .scrollable(false)
                    .text_sm(),
                )
                .into_any_element(),
            RowKind::Activity => {
                let id = row.id.clone();
                let preview: String = row
                    .text
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("")
                    .chars()
                    .take(100)
                    .collect();
                container
                    .child(
                        Button::new(("codex-activity-toggle", index))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .icon(if row.expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(format!("{} · {preview}", row.title))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(row) =
                                    this.conversation.rows.iter_mut().find(|row| row.id == id)
                                {
                                    row.expanded = !row.expanded;
                                    cx.notify();
                                }
                            })),
                    )
                    .when(row.expanded, |view| {
                        view.child(
                            div()
                                .id(("codex-activity-details", index))
                                .test_support()
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .p_2()
                                .border_l_1()
                                .border_color(cx.theme().border)
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(Label::new(row.text.clone()).text_xs()),
                        )
                    })
                    .into_any_element()
            }
        }
    }
}

impl Render for CodexPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.client.is_some();
        let busy = self.busy();
        let answering = !self.questions.is_empty();
        let weak = cx.entity().downgrade();
        let models = self.models.clone();
        v_flex().id("codex-panel").test_support().size_full().min_h_0().gap_2().p_3().bg(cx.theme().background)
            .child(h_flex().gap_2().child(Label::new("Codex").text_lg().flex_1())
                .child(Button::new("codex-settings").ghost().small().icon(IconName::Settings).accessibility_label("Settings").tooltip("Settings").on_click(cx.listener(|this,_,window,cx|crate::settings::open_codex(this.root.clone(),window,cx))))
                .child(Button::new("codex-close").ghost().small().icon(IconName::PanelRightClose).accessibility_label("Hide").tooltip("Hide").on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Close)))))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("codex-connect").small().label(if connected{"Disconnect"}else if self.working{"Cancel"}else{"Connect"}).on_click(cx.listener(|this,_,window,cx|if this.client.is_some() || this.working{this.disconnect(cx)}else{this.connect(window,cx)})))
                .when(connected,|view|view
                    .child(Button::new("codex-login").small().label("Sign in").disabled(busy || self.login_id.is_some()).on_click(cx.listener(|this,_,window,cx|this.sign_in(window,cx))))
                    .when(self.login_id.is_some(),|view|view.child(Button::new("codex-cancel-login").small().label("Cancel sign-in").disabled(self.working).on_click(cx.listener(|this,_,window,cx|{
                        this.request("account/login/cancel",json!({"loginId":this.login_id}),window,cx,|this,result,_,_|{this.login_id=None;this.account="Sign-in cancelled".into();if let Err(e)=result{this.error=Some(e.to_string());}});
                    })))))
            )
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("codex-new-chat").small().label("New chat").disabled(busy).on_click(cx.listener(|this,_,_,cx|{this.conversation=Conversation::default();this.history_visible=false;this.error=None;cx.notify();})))
                .child(Button::new("codex-history").small().label("History").disabled(!connected || busy).on_click(cx.listener(|this,_,window,cx|this.load_history(window,cx))))
                .child(Button::new("codex-model").small().label(if self.model.is_empty(){"Default model".to_owned()}else{self.model.clone()}).disabled(!connected || busy).dropdown_menu(move |mut menu,_,_|{
                    for (value,label) in std::iter::once((String::new(),"Default model".into())).chain(models.clone()) {
                        let weak=weak.clone();
                        menu=menu.item(PopupMenuItem::new(label).on_click(move |_,_,cx|{let _=weak.update(cx,|this,cx|{this.model=value.clone();cx.notify();});}));
                    }
                    menu
                })))
            .when(self.history_visible,|view|view.child(v_flex().id("codex-history-list").max_h(px(180.)).overflow_y_scroll().gap_1()
                .when(self.history.is_empty(),|view|view.child(Label::new("No Crab chats for this project yet.").text_sm()))
                .children(self.history.iter().enumerate().map(|(index,thread)|{
                    let id=thread["id"].as_str().unwrap_or("").to_owned();
                    Button::new(("codex-history-entry",index)).ghost().small().label(thread["name"].as_str().or(thread["preview"].as_str()).unwrap_or("Conversation").chars().take(70).collect::<String>()).disabled(busy)
                        .on_click(cx.listener(move |this,_,window,cx|this.resume(id.clone(),window,cx)))
                }))))
            .when_some(self.error.as_ref().or(self.conversation.error.as_ref()),|view,error|view.child(Label::new(error.clone()).id("codex-error").text_sm().text_color(cx.theme().danger)))
            .when(!answering, |view| view.child(v_flex().id("codex-transcript").track_scroll(&self.scroll).overflow_y_scroll().flex_1().min_h_0().gap_3()
                .when(self.conversation.rows.is_empty(),|view|view.child(Label::new("Ask a question or describe a change. Attach a file or selection to include editor context. Codex can edit files in this project unless Read-only is enabled in Settings.").text_sm().text_color(cx.theme().muted_foreground)))
                .children(self.conversation.rows.iter().enumerate().map(|(index,row)|self.transcript_row(index,row,cx)))
                .children(self.approvals.iter().enumerate().map(|(index,approval)|v_flex().id(("codex-approval",index)).gap_2().p_2().border_1().border_color(cx.theme().warning).rounded_md()
                    .child(Label::new("Approval required").text_sm())
                    .child(Label::new(approval.description()).text_sm())
                    .child(h_flex().gap_2()
                        .child(Button::new(("codex-approve",index)).small().label("Allow once").on_click(cx.listener(move |this,_,_,cx|this.approve(index,true,cx))))
                        .child(Button::new(("codex-decline",index)).small().label("Deny").on_click(cx.listener(move |this,_,_,cx|this.approve(index,false,cx)))))))
            ))
            .when_some(self.questions.first(), |view, question| view.child(self.question_form(question, cx)))
            .when(!answering, |view| view
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("codex-attach-file").small().label("Attach file").disabled(busy).on_click(cx.listener(|this,_,window,cx|this.attach_file(window,cx))))
                .child(Button::new("codex-attach").small().label("Attach selection / file").disabled(busy).on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Attach))))
                .child(Button::new("codex-latest").ghost().small().label("Latest").on_click(cx.listener(|this,_,_,cx|{this.scroll.scroll_to_bottom();cx.notify();})))
                .when(!self.conversation.diff.is_empty(),|view|view.child(Button::new("codex-review").small().label("Review changes").on_click(cx.listener(|this,_,_,cx|cx.emit(PanelEvent::Review(this.conversation.diff.clone())))))))
            .when_some(self.attachment.as_ref(),|view,text|view.child(h_flex().gap_2().child(Label::new(format!("Attached: {}",text.lines().next().unwrap_or("Editor context"))).id("codex-attachment").text_xs().flex_1().truncate())
                .child(Button::new("codex-remove-attachment").ghost().xsmall().label("Remove").disabled(busy).on_click(cx.listener(|this,_,_,cx|{this.attachment=None;cx.notify();})))))
            .child(Textarea::new(&self.prompt).aria_label("Message Codex").disabled(busy)))
            .child(h_flex().gap_2().flex_shrink_0().min_w_0().child(Label::new(if answering{"Waiting for your answer"}else if self.conversation.running{"Working · project editors are read-only"}else if self.working{"Please wait…"}else{"Ready"}).id("codex-status").text_xs().flex_1().min_w_0().truncate())
                .child(Button::new("codex-stop").small().flex_shrink_0().icon(IconName::Square).accessibility_label("Stop").tooltip("Stop").disabled(!self.conversation.running).on_click(cx.listener(|this,_,window,cx|this.stop(window,cx))))
                .when(!answering, |view| view.child(Button::new("codex-send").primary().small().flex_shrink_0().icon(IconName::ArrowUp).accessibility_label("Send").tooltip("Send").disabled(!connected || busy).on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Send))))))
    }
}
