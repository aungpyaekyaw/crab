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
        text::TextView,
        v_flex,
    },
    prelude::FluentBuilder,
};

impl ClaudePanel {
    fn transcript_row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let container = v_flex()
            .id(("claude-message", index))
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
                        SharedString::from(format!("claude-reply-{}", row.id)),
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
                let label = if row.title.contains(" · ") {
                    row.title.clone()
                } else {
                    format!("{} · {preview}", row.title)
                };
                container
                    .child(
                        Button::new(("claude-activity-toggle", index))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .icon(if row.expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(label)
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
                                .id(("claude-activity-details", index))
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

impl Render for ClaudePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.client.is_some();
        let busy = self.busy();
        let weak = cx.entity().downgrade();
        let models = self.models.clone();
        let model_label = if self.model.is_empty() {
            "Default model".to_owned()
        } else {
            self.models
                .iter()
                .find(|(value, _)| *value == self.model)
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| self.model.clone())
        };
        v_flex().id("claude-panel").test_support().size_full().min_h_0().gap_2().p_3().bg(cx.theme().background)
            .child(h_flex().gap_2().child(Label::new("Claude").text_lg().flex_1())
                .child(Button::new("claude-settings").ghost().small().icon(IconName::Settings).accessibility_label("Settings").tooltip("Settings").on_click(cx.listener(|this,_,window,cx|crate::settings::open_claude(this.root.clone(),window,cx))))
                .child(Button::new("claude-close").ghost().small().icon(IconName::PanelRightClose).accessibility_label("Hide").tooltip("Hide").on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Close)))))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("claude-connect").small().label(if connected{"Disconnect"}else if self.working{"Cancel"}else{"Connect"}).on_click(cx.listener(|this,_,window,cx|if this.client.is_some() || this.working{this.disconnect(cx)}else{this.connect(window,cx)})))
                .when(self.signed_out && !connected && self.login.is_none(),|view|view.child(Button::new("claude-sign-in").small().primary().label("Sign in").disabled(busy).on_click(cx.listener(|this,_,window,cx|this.sign_in(window,cx)))))
                .when(self.login.is_some(),|view|view.child(Button::new("claude-cancel-sign-in").small().label("Cancel sign-in").on_click(cx.listener(|this,_,_,cx|this.cancel_sign_in(cx)))))
                .child(Label::new(self.account.clone()).id("claude-account").text_xs().text_color(cx.theme().muted_foreground).truncate()))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("claude-new-chat").small().label("New chat").disabled(busy).on_click(cx.listener(|this,_,window,cx|this.new_chat(window,cx))))
                .child(Button::new("claude-model").small().label(model_label).disabled(!connected || busy).dropdown_menu(move |mut menu,_,_|{
                    for (value,label) in std::iter::once((String::new(),"Default model".into())).chain(models.clone()) {
                        let weak=weak.clone();
                        menu=menu.item(PopupMenuItem::new(label).on_click(move |_,_,cx|{let _=weak.update(cx,|this,cx|{this.model=value.clone();cx.notify();});}));
                    }
                    menu
                })))
            .when_some(self.error.as_ref().or(self.conversation.error.as_ref()),|view,error|view.child(Label::new(error.clone()).id("claude-error").text_sm().text_color(cx.theme().danger)))
            .child(v_flex().id("claude-transcript").track_scroll(&self.scroll).overflow_y_scroll().flex_1().min_h_0().gap_3()
                .when(self.conversation.rows.is_empty(),|view|view.child(Label::new("Ask a question or describe a change. Attach a file or selection to include editor context. Claude can edit files in this project unless Read-only is enabled in Settings; commands ask for approval.").text_sm().text_color(cx.theme().muted_foreground)))
                .children(self.conversation.rows.iter().enumerate().map(|(index,row)|self.transcript_row(index,row,cx)))
                .children(self.approvals.iter().enumerate().map(|(index,approval)|v_flex().id(("claude-approval",index)).test_support().gap_2().p_2().border_1().border_color(cx.theme().warning).rounded_md()
                    .child(Label::new(approval.title()).text_sm())
                    .child(div().id(("claude-approval-details",index)).max_h(px(240.)).overflow_y_scroll().font_family(cx.theme().mono_font_family.clone()).child(Label::new(approval.description()).text_xs()))
                    .child(h_flex().gap_2()
                        .child(Button::new(("claude-approve",index)).small().label("Allow once").on_click(cx.listener(move |this,_,_,cx|this.approve(index,true,cx))))
                        .child(Button::new(("claude-decline",index)).small().label("Deny").on_click(cx.listener(move |this,_,_,cx|this.approve(index,false,cx)))))))
                .when_some(self.question.as_ref(),|view,question|view.child(v_flex().id("claude-question").gap_2().p_2().border_1().border_color(cx.theme().warning).rounded_md()
                    .child(Label::new("Claude has a question").text_sm())
                    .children(question.fields.iter().map(|(_,label,input)|v_flex().gap_1().child(Label::new(label.clone()).text_sm()).child(Input::new(input).aria_label(label.clone()))))
                    .child(h_flex().gap_2()
                        .child(Button::new("claude-answer").small().label("Submit answers").on_click(cx.listener(|this,_,_,cx|this.answer(true,cx))))
                        .child(Button::new("claude-skip-question").small().label("Decline").on_click(cx.listener(|this,_,_,cx|this.answer(false,cx)))))))
            )
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("claude-attach-file").small().label("Attach file").disabled(busy).on_click(cx.listener(|this,_,window,cx|this.attach_file(window,cx))))
                .child(Button::new("claude-attach").small().label("Attach selection / file").disabled(busy).on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Attach))))
                .child(Button::new("claude-latest").ghost().small().label("Latest").on_click(cx.listener(|this,_,_,cx|{this.scroll.scroll_to_bottom();cx.notify();}))))
            .when_some(self.attachment.as_ref(),|view,text|view.child(h_flex().gap_2().child(Label::new(format!("Attached: {}",text.lines().next().unwrap_or("Editor context"))).id("claude-attachment").text_xs().flex_1().truncate())
                .child(Button::new("claude-remove-attachment").ghost().xsmall().label("Remove").disabled(busy).on_click(cx.listener(|this,_,_,cx|{this.attachment=None;cx.notify();})))))
            .child(Textarea::new(&self.prompt).aria_label("Message Claude").disabled(busy))
            .child(h_flex().gap_2().child(Label::new(match self.quiet_for() {
                    Some(seconds) => format!("No response from Claude for {seconds}s · it may be retrying a failed request"),
                    None if self.conversation.running => "Working · project editors are read-only".into(),
                    None if self.working => "Please wait…".into(),
                    None => "Ready".into(),
                }).id("claude-status").text_xs().flex_1())
                .child(Button::new("claude-stop").small().icon(IconName::Square).accessibility_label("Stop").tooltip("Stop").disabled(!self.conversation.running).on_click(cx.listener(|this,_,window,cx|this.stop(window,cx))))
                .child(Button::new("claude-send").primary().small().icon(IconName::ArrowUp).accessibility_label("Send").tooltip("Send").disabled(!connected || busy).on_click(cx.listener(|_,_,_,cx|cx.emit(PanelEvent::Send)))))
    }
}
