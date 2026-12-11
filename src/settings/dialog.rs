use super::{
    Config, Service, Settings,
    paths::{self, PathKind},
};
use gpui_kit::{
    component::{
        ActiveTheme, IconName, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState},
        label::Label,
        menu::{DropdownMenu, PopupMenuItem},
        switch::Switch,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Service,
    Codex,
    Claude,
}

struct SettingsDialog {
    config: Config,
    expanded: bool,
    selected: Service,
    page: Page,
    codex_executable: Entity<InputState>,
    codex_model: Entity<InputState>,
    claude_executable: Entity<InputState>,
    claude_model: Entity<InputState>,
    commands: Vec<Entity<InputState>>,
    node: Entity<InputState>,
    typescript_sdk: Entity<InputState>,
    candidates: Vec<(PathKind, Vec<PathBuf>)>,
    error: Option<String>,
}

pub(crate) fn open(project: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    open_service(Service::TypeScript, project, window, cx);
}

pub(crate) fn open_service(
    service: Service,
    project: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    open_page(Page::Service, service, project, window, cx);
}

pub(crate) fn open_codex(project: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    open_page(Page::Codex, Service::TypeScript, project, window, cx);
}

pub(crate) fn open_claude(project: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    open_page(Page::Claude, Service::TypeScript, project, window, cx);
}

fn open_page(
    page: Page,
    selected: Service,
    project: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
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
        let claude_executable = cx
            .new(|cx| InputState::new(window, cx).default_value(config.claude.executable.clone()));
        let claude_model = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.claude.model.clone())
                .placeholder("Default configured Claude model")
        });
        let typescript_sdk = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.typescript_sdk.clone())
                .placeholder("Automatic (project TypeScript)")
        });
        cx.spawn(async move |this, cx| {
            let candidates = cx
                .background_executor()
                .spawn(async move { paths::discover(project) })
                .await;
            let _ = this.update(cx, |this: &mut SettingsDialog, cx| {
                this.candidates = candidates;
                cx.notify();
            });
        })
        .detach();
        SettingsDialog {
            typescript_sdk,
            candidates: vec![],
            page,
            codex_executable,
            codex_model,
            claude_executable,
            claude_model,
            config,
            expanded: true,
            selected,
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
impl SettingsDialog {
    fn path_input(
        &self,
        id: &'static str,
        kind: PathKind,
        input: &Entity<InputState>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let candidates = self
            .candidates
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, paths)| paths.clone())
            .unwrap_or_default();
        let menu_input = input.clone();
        let picker_input = input.clone();
        Input::new(input).aria_label(kind.name()).suffix(
            h_flex()
                .gap_1()
                .child(
                    Button::new((id, 0usize))
                        .ghost()
                        .xsmall()
                        .icon(IconName::ChevronDown)
                        .tooltip(format!("Detected {}", kind.name()))
                        .accessibility_label(format!("Detected {}", kind.name()))
                        .dropdown_menu(move |mut menu, _, _| {
                            let input = menu_input.clone();
                            let default = match kind {
                                PathKind::Node => "node",
                                PathKind::Codex => "codex",
                                PathKind::Claude => "claude",
                                _ => "",
                            };
                            menu = menu.item(
                                PopupMenuItem::new(if default.is_empty() {
                                    "Automatic (project / PATH)"
                                } else {
                                    "Use PATH"
                                })
                                .on_click(move |_, window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.set_value(default, window, cx)
                                    })
                                }),
                            );
                            for path in &candidates {
                                let input = menu_input.clone();
                                let path = path.display().to_string();
                                menu = menu.item(PopupMenuItem::new(path.clone()).on_click(
                                    move |_, window, cx| {
                                        input.update(cx, |input, cx| {
                                            input.set_value(path.clone(), window, cx)
                                        })
                                    },
                                ));
                            }
                            menu
                        }),
                )
                .child(
                    Button::new((id, 1usize))
                        .ghost()
                        .xsmall()
                        .label("…")
                        .tooltip(format!("Browse {}", kind.name()))
                        .accessibility_label(format!("Browse {}", kind.name()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.browse(kind, picker_input.clone(), window, cx)
                        })),
                ),
        )
    }
    fn browse(
        &mut self,
        kind: PathKind,
        input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some(format!("Choose {}", kind.name()).into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let paths = picker
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                cx.background_executor()
                    .spawn(async move { paths::resolve(kind, &path).map(Some) })
                    .await
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Some(path)) => {
                        input.update(cx, |input, cx| {
                            input.set_value(path.display().to_string(), window, cx)
                        });
                        this.error = None;
                    }
                    Ok(None) => {}
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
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
                        .accessibility_label("Language Services").child(Label::new("Language Services").flex_1().text_left())
                        .on_click(cx.listener(|this, _, _, cx| { this.expanded = !this.expanded; cx.notify(); }))
                ).when(self.expanded, |view| view.children(Service::ALL.into_iter().enumerate().map(|(ix, service)| {
                    Button::new(("service-setting", ix)).ghost().small().accessibility_label(service.name()).child(Label::new(service.name()).flex_1().text_left()).selected(self.page == Page::Service && selected == service)
                        .on_click(cx.listener(move |this, _, _, cx| { this.selected = service; this.page=Page::Service; cx.notify(); }))
                }))).child(Button::new("codex-setting").ghost().small().accessibility_label("Codex").child(Label::new("Codex").flex_1().text_left()).selected(self.page == Page::Codex).on_click(cx.listener(|this,_,_,cx|{this.page=Page::Codex;cx.notify();})))
                    .child(Button::new("claude-setting").ghost().small().accessibility_label("Claude").child(Label::new("Claude").flex_1().text_left()).selected(self.page == Page::Claude).on_click(cx.listener(|this,_,_,cx|{this.page=Page::Claude;cx.notify();}))))
                .child(if self.page == Page::Claude {
                    v_flex().id("claude-settings-content").test_support().flex_1().min_w_0().h_full().overflow_y_scroll().gap_3()
                        .child(Label::new("Claude").id("service-settings-title").text_lg())
                        .child(Label::new("Use a locally installed Claude Code CLI over its stream-json protocol. Open View → Claude to connect and start a conversation.").text_sm())
                        .child(Label::new("Claude executable").text_sm())
                        .child(self.path_input("claude-path", PathKind::Claude, &self.claude_executable, cx))
                        .child(Label::new("Use claude from PATH or an absolute executable path, without arguments. Credentials remain managed by Claude Code; use Sign in in the Claude panel if you are not signed in.").text_sm().text_color(cx.theme().muted_foreground))
                        .child(Label::new("Default model (optional)").text_sm())
                        .child(Input::new(&self.claude_model).aria_label("Claude default model"))
                        .child(Switch::new("claude-read-only").label("Read-only workspace (plan mode)").checked(self.config.claude.read_only).on_click(cx.listener(|this,checked,_,cx|{this.config.claude.read_only = *checked;cx.notify();})))
                        .child(Label::new("By default Claude can edit files in the project; commands and other tools ask for approval. In plan mode Claude only reads and proposes a plan, and asks before it starts editing. During a task, project editors are read-only. Reconnect after changing the executable or default model; permission settings apply to the next task.").text_sm().text_color(cx.theme().muted_foreground))
                        .child(Switch::new("claude-cloud-provider").label("Use Bedrock / Vertex / Foundry from the environment").checked(self.config.claude.cloud_provider).on_click(cx.listener(|this,checked,_,cx|{this.config.claude.cloud_provider = *checked;cx.notify();})))
                        .child(Label::new("Off: Claude uses your Anthropic account, ignoring variables such as CLAUDE_CODE_USE_BEDROCK, AWS_BEARER_TOKEN_BEDROCK, and ANTHROPIC_MODEL from the shell that started Crab. On: those variables are passed through. Reconnect after changing this.").text_sm().text_color(cx.theme().muted_foreground))
                } else if self.page == Page::Codex {
                    v_flex().id("codex-settings-content").test_support().flex_1().min_w_0().h_full().overflow_y_scroll().gap_3()
                        .child(Label::new("Codex").id("service-settings-title").text_lg())
                        .child(Label::new("Use a locally installed Codex CLI through App Server. Open View → Codex to connect, sign in, and start a conversation.").text_sm())
                        .child(Label::new("Codex executable").text_sm())
                        .child(self.path_input("codex-path", PathKind::Codex, &self.codex_executable, cx))
                        .child(Label::new("Use codex from PATH or an absolute executable path, without arguments. Credentials remain managed by Codex; existing CLI sign-in is reused.").text_sm().text_color(cx.theme().muted_foreground))
                        .child(Label::new("Default model (optional)").text_sm())
                        .child(Input::new(&self.codex_model).aria_label("Codex default model"))
                        .child(Switch::new("codex-read-only").label("Read-only workspace").checked(self.config.codex.read_only).on_click(cx.listener(|this,checked,_,cx|{this.config.codex.read_only = *checked;cx.notify();})))
                        .child(Label::new("By default Codex can edit the project; broader access asks for approval. During a task, project editors are read-only. Reconnect after changing the executable or default model; permission settings apply to the next task.").text_sm().text_color(cx.theme().muted_foreground))
                } else { v_flex().id("service-settings-content").test_support().flex_1().min_w_0().h_full().overflow_y_scroll().gap_3()
                    .child(Label::new(selected.name()).id("service-settings-title").text_lg())
                    .child(Label::new(selected.description()).text_sm())
                    .child(Label::new(crate::language_services::status(selected, cx)).id("service-settings-status").text_sm().text_color(cx.theme().muted_foreground))
                    .child(Switch::new("service-enabled").label(format!("Enable {}", selected.name())).checked(self.config.tool(selected).enabled)
                        .on_click(cx.listener(move |this, checked, _, cx| { this.config.tool_mut(selected).enabled = *checked; cx.notify(); })))
                    .child(Label::new("Executable path (optional)").text_sm())
                    .child(self.path_input("service-path", PathKind::Service(selected), &self.commands[index], cx))
                    .child(Label::new("Leave empty to use project node_modules, then PATH. Use an executable or a JavaScript entry file, without arguments.").text_sm().text_color(cx.theme().muted_foreground))
                    .when(selected == Service::TypeScript, |view| view
                        .child(Label::new("TypeScript runtime / package").text_sm())
                        .child(self.path_input("typescript-runtime", PathKind::TypeScript, &self.typescript_sdk, cx))
                        .child(Label::new("Choose a TypeScript package directory. TypeScript 5/6 uses typescript-language-server; TypeScript 7+ uses its native server.").text_sm()))
                    .child(Label::new("Node.js executable (shared)").text_sm())
                    .child(self.path_input("node-path", PathKind::Node, &self.node, cx))
                    .child(Label::new("Save applies changes and restarts services for open files. Project configurations and plugins run locally.").text_sm().text_color(cx.theme().muted_foreground))
                })
        ).when_some(self.error.as_ref(), |view, error| view.child(Label::new(error.clone()).id("settings-error").text_sm().text_color(cx.theme().danger)))
        .child(h_flex().justify_end().gap_2()
            .child(Button::new("cancel-settings").label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
            .child(Button::new("save-settings").primary().label("Save").on_click(cx.listener(|this, _, window, cx| {
                let mut config = this.config.clone();
                config.node = this.node.read(cx).value().trim().to_owned();
                config.typescript_sdk = this.typescript_sdk.read(cx).value().trim().to_owned();
                config.codex.executable=this.codex_executable.read(cx).value().trim().to_owned();
                config.codex.model=this.codex_model.read(cx).value().trim().to_owned();
                config.claude.executable=this.claude_executable.read(cx).value().trim().to_owned();
                config.claude.model=this.claude_model.read(cx).value().trim().to_owned();
                for (index, service) in Service::ALL.iter().enumerate() { config.tool_mut(*service).command = this.commands[index].read(cx).value().trim().to_owned(); }
                if cx.try_global::<Settings>().is_none() { this.error = Some("No settings directory is available.".into()); cx.notify(); return; }
                let result = cx.update_global::<Settings, _>(|settings, _| settings.save(config));
                match result { Ok(()) => { crate::language_services::restart(cx); window.close_dialog(cx); }, Err(error) => { this.error = Some(error.to_string()); cx.notify(); } }
            })))
        )
    }
}
