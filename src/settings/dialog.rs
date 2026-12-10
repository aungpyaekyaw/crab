use super::{Config, Service, Settings};
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState},
        label::Label,
        switch::Switch,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

struct SettingsDialog {
    config: Config,
    expanded: bool,
    selected: Service,
    codex_selected: bool,
    codex_executable: Entity<InputState>,
    codex_model: Entity<InputState>,
    commands: Vec<Entity<InputState>>,
    node: Entity<InputState>,
    error: Option<String>,
}

pub(crate) fn open(window: &mut Window, cx: &mut App) {
    open_page(false, window, cx);
}

pub(crate) fn open_codex(window: &mut Window, cx: &mut App) {
    open_page(true, window, cx);
}

fn open_page(codex_selected: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let settings = cx.try_global::<Settings>();
        let config = settings.map(|s| s.config.clone()).unwrap_or_default();
        let error = settings.and_then(|s| s.error.clone());
        let commands = Service::ALL
            .iter()
            .map(|s| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(config.tool(*s).command.clone())
                        .placeholder(format!("Automatic ({})", s.command()))
                })
            })
            .collect();
        let node = cx.new(|cx| InputState::new(window, cx).default_value(config.node.clone()));
        let codex_executable =
            cx.new(|cx| InputState::new(window, cx).default_value(config.codex.executable.clone()));
        let codex_model = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.codex.model.clone())
                .placeholder("Default configured Codex model")
        });
        SettingsDialog {
            codex_selected,
            codex_executable,
            codex_model,
            config,
            expanded: true,
            selected: Service::TypeScript,
            commands,
            node,
            error,
        }
    });
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .title("Settings")
            .width((window.viewport_size().width - px(32.)).min(px(820.)))
            .overlay_closable(false)
            .child(view.clone())
    });
}
impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let index = Service::ALL.iter().position(|s| *s == selected).unwrap();
        v_flex().id("settings-dialog").test_support().gap_3().child(
            h_flex().items_start().h((window.viewport_size().height - px(210.)).clamp(px(150.), px(410.))).gap_4()
                .child(v_flex().w(px(180.)).flex_shrink_0().h_full().gap_1().child(
                    Button::new("language-services-toggle").ghost().small()
                        .icon(if self.expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                        .label("Language Services")
                        .on_click(cx.listener(|this, _, _, cx| { this.expanded = !this.expanded; cx.notify(); }))
                ).when(self.expanded, |view| view.children(Service::ALL.into_iter().enumerate().map(|(ix, service)| {
                    Button::new(("service-setting", ix)).ghost().small().label(service.name()).selected(!self.codex_selected && selected == service)
                        .on_click(cx.listener(move |this, _, _, cx| { this.selected = service; this.codex_selected=false; cx.notify(); }))
                }))).child(Button::new("codex-setting").ghost().small().label("Codex").selected(self.codex_selected).on_click(cx.listener(|this,_,_,cx|{this.codex_selected=true;cx.notify();}))))
                .child(if self.codex_selected {
                    v_flex().id("codex-settings-content").flex_1().min_w_0().h_full().overflow_y_scroll().gap_3()
                        .child(Label::new("Codex").id("service-settings-title").text_lg())
                        .child(Label::new("Use a locally installed Codex CLI through App Server. Open View → Codex to connect, sign in, and start a conversation.").text_sm())
                        .child(Label::new("Codex executable").text_sm())
                        .child(Input::new(&self.codex_executable).aria_label("Codex executable"))
                        .child(Label::new("Use codex from PATH or an absolute executable path, without arguments. Credentials remain managed by Codex; existing CLI sign-in is reused.").text_sm().text_color(cx.theme().muted_foreground))
                        .child(Label::new("Default model (optional)").text_sm())
                        .child(Input::new(&self.codex_model).aria_label("Codex default model"))
                        .child(Switch::new("codex-read-only").label("Read-only workspace").checked(self.config.codex.read_only).on_click(cx.listener(|this,checked,_,cx|{this.config.codex.read_only = *checked;cx.notify();})))
                        .child(Label::new("By default Codex can edit the project; broader access asks for approval. During a task, project editors are read-only. Reconnect after changing the executable or default model; permission settings apply to the next task.").text_sm().text_color(cx.theme().muted_foreground))
                } else { v_flex().id("service-settings-content").flex_1().min_w_0().h_full().overflow_y_scroll().gap_3()
                    .child(Label::new(selected.name()).id("service-settings-title").text_lg())
                    .child(Label::new(selected.description()).text_sm())
                    .child(Label::new(crate::language_services::status(selected, cx)).id("service-settings-status").text_sm().text_color(cx.theme().muted_foreground))
                    .child(Switch::new("service-enabled").label(format!("Enable {}", selected.name())).checked(self.config.tool(selected).enabled)
                        .on_click(cx.listener(move |this, checked, _, cx| { this.config.tool_mut(selected).enabled = *checked; cx.notify(); })))
                    .child(Label::new("Executable path (optional)").text_sm())
                    .child(Input::new(&self.commands[index]).aria_label(format!("{} executable", selected.name())))
                    .child(Label::new("Leave empty to use project node_modules, then PATH. Use an executable or a JavaScript entry file, without arguments.").text_sm().text_color(cx.theme().muted_foreground))
                    .child(Label::new("Node.js executable (shared)").text_sm())
                    .child(Input::new(&self.node).aria_label("Node.js executable"))
                    .child(Label::new("Save applies changes and restarts services for open files. Project configurations and plugins run locally.").text_sm().text_color(cx.theme().muted_foreground))
                })
        ).when_some(self.error.as_ref(), |view, error| view.child(Label::new(error.clone()).id("settings-error").text_sm().text_color(cx.theme().danger)))
        .child(h_flex().justify_end().gap_2()
            .child(Button::new("cancel-settings").label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
            .child(Button::new("save-settings").primary().label("Save").on_click(cx.listener(|this, _, window, cx| {
                let mut config = this.config.clone();
                config.node = this.node.read(cx).value().trim().to_owned();
                config.codex.executable=this.codex_executable.read(cx).value().trim().to_owned();
                config.codex.model=this.codex_model.read(cx).value().trim().to_owned();
                for (index, service) in Service::ALL.iter().enumerate() { config.tool_mut(*service).command = this.commands[index].read(cx).value().trim().to_owned(); }
                if cx.try_global::<Settings>().is_none() { this.error = Some("No settings directory is available.".into()); cx.notify(); return; }
                let result = cx.update_global::<Settings, _>(|settings, _| settings.save(config));
                match result { Ok(()) => { crate::language_services::restart(cx); window.close_dialog(cx); }, Err(error) => { this.error = Some(error.to_string()); cx.notify(); } }
            })))
        )
    }
}
