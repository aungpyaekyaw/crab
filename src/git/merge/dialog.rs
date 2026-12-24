use super::{Conflict, GitAction, Operation, Progress, Session};
use crate::git::RepositoryChanged;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Editor, EditorState, GutterColumn, InputEvent, InputHitArea, Position},
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use std::path::PathBuf;

struct Resolver {
    conflict: Conflict,
    ours: Entity<EditorState>,
    result: Entity<EditorState>,
    theirs: Entity<EditorState>,
    block: usize,
    locations: Vec<[usize; 3]>,
    delete: bool,
    _subscription: Subscription,
    highlights: super::highlight::Highlights,
}

pub(in crate::git) struct MergeDialog {
    directory: PathBuf,
    incoming_label: String,
    operation: Operation,
    session: Option<Session>,
    files: Vec<String>,
    resolver: Option<Resolver>,
    busy: bool,
    loaded: bool,
    error: Option<String>,
}

impl EventEmitter<RepositoryChanged> for MergeDialog {}

impl MergeDialog {
    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn new(directory: PathBuf, incoming_label: String, operation: Operation) -> Self {
        Self {
            directory,
            incoming_label,
            operation,
            session: None,
            files: vec![],
            resolver: None,
            busy: false,
            loaded: false,
            error: None,
        }
    }

    pub fn open(view: &Entity<Self>, request: GitAction, window: &mut Window, cx: &mut App) {
        let content = view.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            dialog
                .title(content.read(cx).operation.title())
                .width((window.viewport_size().width - px(32.)).min(px(1240.)))
                .overlay_closable(false)
                .keyboard(false)
                .close_button(false)
                .child(content.clone())
        });
        view.update(cx, |this, cx| {
            let directory = this.directory.clone();
            this.run(
                move || match request {
                    GitAction::Merge(request) => super::start(&request),
                    GitAction::MergeFastForward(_) | GitAction::DeleteBranch(_) => unreachable!(),
                    GitAction::CherryPick(request) => crate::git::cherry_pick::start(&request),
                    GitAction::Resume => super::inspect(&directory),
                },
                window,
                cx,
            );
        });
    }

    fn run(
        &mut self,
        operation: impl FnOnce() -> Result<Progress, String> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { operation() })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let first_load = !this.loaded;
                this.busy = false;
                this.loaded = true;
                match result {
                    Ok(progress) => {
                        this.directory = progress.root;
                        if this.incoming_label == "pending operation"
                            && let Some(session) = &progress.session
                        {
                            this.incoming_label = session.incoming.chars().take(8).collect();
                        }
                        if let Some(session) = &progress.session {
                            this.operation = session.operation;
                        }
                        this.session = progress.session;
                        this.files = progress.files;
                        this.error = progress.message;
                        this.resolver = None;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.emit(RepositoryChanged(
                    this.session
                        .as_ref()
                        .map_or_else(|| this.directory.clone(), |s| s.root.clone()),
                ));
                // Auto-close if the initial merge/cherry-pick completed without conflicts.
                if first_load
                    && this.session.is_none()
                    && this.files.is_empty()
                    && this.error.is_none()
                {
                    window.close_dialog(cx);
                    return;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self.directory.clone();
        self.run(move || super::inspect(&directory), window, cx);
    }

    fn open_file(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { super::read_conflict(&session, &path) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(conflict) => {
                        let mut input = |text: String| {
                            cx.new(|cx| {
                                EditorState::new(window, cx)
                                    .default_value(text)
                                    .line_number(true)
                            })
                        };
                        let ours = input(conflict.ours.clone().unwrap_or_default());
                        let theirs = input(conflict.theirs.clone().unwrap_or_default());
                        let result = input(conflict.working.clone().unwrap_or_default());
                        let highlights =
                            super::highlight::Highlights::new(&ours, &result, &theirs, cx);
                        let subscription =
                            cx.subscribe(&result, |this, _, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Change) {
                                    this.update_highlights(cx);
                                    cx.notify();
                                }
                            });
                        this.resolver = Some(Resolver {
                            conflict,
                            ours,
                            result,
                            theirs,
                            block: 0,
                            locations: Vec::new(),
                            delete: false,
                            _subscription: subscription,
                            highlights,
                        });
                        this.update_highlights(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn update_highlights(&mut self, cx: &mut App) {
        if let Some(resolver) = &mut self.resolver {
            let ours = resolver.ours.read(cx).value();
            let result = resolver.result.read(cx).value();
            let theirs = resolver.theirs.read(cx).value();
            resolver.locations = resolver.highlights.update(
                &ours,
                &result,
                &theirs,
                resolver.conflict.marker_size,
                cx,
            );
            resolver.block = resolver
                .block
                .min(resolver.locations.len().saturating_sub(1));
        }
    }

    fn choose(
        &mut self,
        ours: bool,
        whole_file: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(resolver) = &mut self.resolver else {
            return;
        };
        let value = if whole_file {
            let value = if ours {
                &resolver.conflict.ours
            } else {
                &resolver.conflict.theirs
            };
            resolver.delete = value.is_none();
            value.clone().unwrap_or_default()
        } else {
            let mut value = resolver.result.read(cx).value().to_string();
            let blocks = super::blocks(&value, resolver.conflict.marker_size);
            let Some(block) = blocks.get(resolver.block.min(blocks.len().saturating_sub(1))) else {
                return;
            };
            value.replace_range(
                block.range.clone(),
                if ours { &block.ours } else { &block.theirs },
            );
            resolver.delete = false;
            value
        };
        resolver
            .result
            .update(cx, |input, cx| input.set_value(value, window, cx));
        self.update_highlights(cx);
        cx.notify();
    }

    fn navigate(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resolver) = &mut self.resolver else {
            return;
        };
        if resolver.locations.is_empty() {
            return;
        }
        let block = if next {
            (resolver.block + 1) % resolver.locations.len()
        } else {
            resolver
                .block
                .checked_sub(1)
                .unwrap_or(resolver.locations.len() - 1)
        };
        self.jump_to_conflict(block, 1, window, cx);
    }

    fn jump_to_conflict(
        &mut self,
        block: usize,
        pane: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(resolver) = &mut self.resolver else {
            return;
        };
        let Some(&rows) = resolver.locations.get(block) else {
            return;
        };
        resolver.block = block;
        for (index, input) in [&resolver.ours, &resolver.result, &resolver.theirs]
            .into_iter()
            .enumerate()
        {
            input.update(cx, |input, cx| {
                input.set_cursor_position(Position::new(rows[index] as u32, 0), window, cx);
            });
        }
        [&resolver.ours, &resolver.result, &resolver.theirs][pane]
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn conflict_marker_click(
        &mut self,
        pane: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || event.button != MouseButton::Left {
            return;
        }
        let Some(resolver) = &self.resolver else {
            return;
        };
        let input = [&resolver.ours, &resolver.result, &resolver.theirs][pane];
        let Some(hit) = input.read(cx).hit_test(event.position) else {
            return;
        };
        if hit.spacer
            || !matches!(
                hit.area,
                InputHitArea::Gutter {
                    column: Some(GutterColumn::Icons),
                    ..
                }
            )
        {
            return;
        }
        let Some(block) = resolver
            .locations
            .iter()
            .position(|rows| Some(rows[pane]) == hit.row)
        else {
            return;
        };
        self.jump_to_conflict(block, pane, window, cx);
        cx.stop_propagation();
        window.prevent_default();
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(resolver) = &self.resolver else {
            return;
        };
        let conflict = resolver.conflict.clone();
        let result = (!resolver.delete).then(|| resolver.result.read(cx).value().to_string());
        self.run(
            move || {
                super::apply(&session, &conflict, result.as_deref())?;
                super::inspect(&session.root)
            },
            window,
            cx,
        );
    }

    fn resolver_view(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let resolver = self.resolver.as_ref().unwrap();
        let value = resolver.result.read(cx).value();
        let blocks = super::blocks(&value, resolver.conflict.marker_size);
        let current = resolver.block.min(blocks.len().saturating_sub(1));
        let status = if resolver.delete {
            "Result: delete this file".into()
        } else if let Some(block) = blocks.get(current) {
            let line = value[..block.range.start]
                .bytes()
                .filter(|b| *b == b'\n')
                .count()
                + 1;
            format!(
                "Conflict {} of {} · result line {line}",
                current + 1,
                blocks.len()
            )
        } else {
            "Review the result, then Apply & Stage".into()
        };
        let current_branch = self
            .session
            .as_ref()
            .map_or("Current", |s| s.current.as_str());
        v_flex()
            .id("conflict-resolver")
            .test_support()
            .gap_2()
            .child(
                Label::new(resolver.conflict.path.clone())
                    .id("resolving-path")
                    .text_sm(),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("previous-conflict")
                            .small()
                            .label("Previous")
                            .disabled(self.busy || blocks.is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.navigate(false, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("next-conflict")
                            .small()
                            .label("Next")
                            .disabled(self.busy || blocks.is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.navigate(true, window, cx)),
                            ),
                    )
                    .child(Label::new(status).id("conflict-status").text_xs()),
            )
            .child(
                h_flex()
                    .id("merge-panes")
                    .h((window.viewport_size().height - px(310.)).clamp(px(120.), px(520.)))
                    .overflow_x_scroll()
                    .child(
                        v_flex()
                            .id("ours-pane")
                            .flex_1()
                            .min_w(px(240.))
                            .h_full()
                            .gap_1()
                            .child(
                                Label::new(format!("Current · {current_branch}"))
                                    .px_2()
                                    .text_sm()
                                    .text_color(rgb(0x6ea8fe)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("accept-ours")
                                            .small()
                                            .label(if resolver.conflict.ours.is_some() {
                                                "Accept Left →"
                                            } else {
                                                "Accept Deletion →"
                                            })
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.choose(true, true, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("use-ours-block")
                                            .small()
                                            .label("Use Block →")
                                            .disabled(self.busy || blocks.is_empty())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.choose(true, false, window, cx)
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .capture_any_mouse_down(cx.listener(
                                        |this, event, window, cx| {
                                            this.conflict_marker_click(0, event, window, cx)
                                        },
                                    ))
                                    .child(
                                        Editor::new(&resolver.ours)
                                            .aria_label("Current branch version")
                                            .readonly(true)
                                            .size_full(),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("result-pane")
                            .flex_1()
                            .min_w(px(260.))
                            .h_full()
                            .gap_1()
                            .child(
                                Label::new("Result · editable")
                                    .px_2()
                                    .text_sm()
                                    .text_color(rgb(0x5ec9a5)),
                            )
                            .child(
                                Label::new("Non-conflicting changes are already included")
                                    .h(px(28.))
                                    .text_xs()
                                    .truncate(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .capture_any_mouse_down(cx.listener(
                                        |this, event, window, cx| {
                                            this.conflict_marker_click(1, event, window, cx)
                                        },
                                    ))
                                    .child(
                                        Editor::new(&resolver.result)
                                            .aria_label(
                                                if self.operation == Operation::CherryPick {
                                                    "Cherry-pick result"
                                                } else {
                                                    "Merge result"
                                                },
                                            )
                                            .readonly(self.busy || resolver.delete)
                                            .size_full(),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("theirs-pane")
                            .flex_1()
                            .min_w(px(240.))
                            .h_full()
                            .gap_1()
                            .child(
                                Label::new(format!("Incoming · {}", self.incoming_label))
                                    .px_2()
                                    .text_sm()
                                    .text_color(rgb(0xc28aef)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("use-theirs-block")
                                            .small()
                                            .label("← Use Block")
                                            .disabled(self.busy || blocks.is_empty())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.choose(false, false, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("accept-theirs")
                                            .small()
                                            .label(if resolver.conflict.theirs.is_some() {
                                                "← Accept Right"
                                            } else {
                                                "← Accept Deletion"
                                            })
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.choose(false, true, window, cx)
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .capture_any_mouse_down(cx.listener(
                                        |this, event, window, cx| {
                                            this.conflict_marker_click(2, event, window, cx)
                                        },
                                    ))
                                    .child(
                                        Editor::new(&resolver.theirs)
                                            .aria_label(
                                                if self.operation == Operation::CherryPick {
                                                    "Picked commit version"
                                                } else {
                                                    "Incoming branch version"
                                                },
                                            )
                                            .readonly(true)
                                            .size_full(),
                                    ),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Button::new("cancel-file-resolution")
                            .small()
                            .label("Cancel file edits")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.resolver = None;
                                this.error = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("apply-resolution")
                            .primary()
                            .small()
                            .label("Apply & Stage")
                            .disabled(
                                self.busy
                                    || (!resolver.delete
                                        && super::has_markers(
                                            &value,
                                            resolver.conflict.marker_size,
                                        )),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }
}

impl Render for MergeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("merge-dialog")
            .test_support()
            .gap_3()
            .text_color(cx.theme().foreground)
            .when(self.busy, |view| {
                view.child(Label::new("Working…").text_sm())
            })
            .when_some(self.error.as_ref(), |view, error| {
                view.child(
                    Label::new(error.clone())
                        .id("merge-error")
                        .text_sm()
                        .text_color(cx.theme().danger),
                )
            })
            .when(self.resolver.is_some(), |view| {
                view.child(self.resolver_view(window, cx))
            })
            .when(self.resolver.is_none(), |view| {
                view.child(
                    Label::new(if self.session.is_some() {
                        if self.files.is_empty() {
                            format!(
                                "All conflicts resolved · ready to complete the {}",
                                self.operation.name()
                            )
                        } else {
                            format!(
                                "{} conflicted {} · click a file to resolve it",
                                self.files.len(),
                                if self.files.len() == 1 {
                                    "file"
                                } else {
                                    "files"
                                }
                            )
                        }
                    } else if self.loaded && self.error.is_none() {
                        format!(
                            "No {} in progress. No unresolved conflicts.",
                            self.operation.name()
                        )
                    } else {
                        format!("{} · {}", self.operation.title(), self.incoming_label)
                    })
                    .id("merge-summary")
                    .text_sm(),
                )
                .child(
                    v_flex()
                        .id("conflicted-files")
                        .max_h(px(300.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(self.files.iter().enumerate().map(|(index, path)| {
                            let path = path.clone();
                            Button::new(("resolve-file", index))
                                .ghost()
                                .label(path.clone())
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_file(path.clone(), window, cx)
                                }))
                        })),
                )
                .when(self.session.is_some(), |view| {
                    view.child(
                        Label::new(format!(
                            "Apply & Stage each file, then {}. Closing leaves the {} in progress.",
                            self.operation.complete_label(),
                            self.operation.name()
                        ))
                        .text_xs(),
                    )
                })
                .child(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("close-merge")
                                .small()
                                .icon(IconName::Close)
                                .accessibility_label("Close")
                                .tooltip("Close")
                                .disabled(self.busy)
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("refresh-conflicts")
                                .small()
                                .icon(IconName::RefreshCw)
                                .accessibility_label("Refresh")
                                .tooltip("Refresh")
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.refresh(window, cx)),
                                ),
                        )
                        .when(self.session.is_some(), |row| {
                            row.child(
                                Button::new("complete-merge")
                                    .primary()
                                    .small()
                                    .label(self.operation.complete_label())
                                    .disabled(self.busy || !self.files.is_empty())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(session) = this.session.clone() else {
                                            return;
                                        };
                                        this.run(
                                            move || {
                                                super::finish(&session)?;
                                                super::inspect(&session.root)
                                            },
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests;
