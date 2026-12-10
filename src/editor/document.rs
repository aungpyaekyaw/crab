use gpui_kit::{
    component::{
        ActiveTheme,
        input::{Editor, EditorState, GutterStyle, InputEvent},
        label::Label,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::file::TextFile;

pub(super) struct Document {
    pub(super) file: TextFile,
    pub(super) input: Entity<EditorState>,
    pub(super) dirty: bool,
    pub(super) error: Option<String>,
    _subscription: Subscription,
}

impl Document {
    pub(super) fn new(file: TextFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(super::appearance::language(&file.path))
                .default_value(file.text.clone())
                .line_number(true)
        });
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.dirty = this.input.read(cx).value().as_ref() != this.file.text;
                cx.notify();
            }
            InputEvent::Blur => {
                this.save(cx);
            }
            _ => {}
        });
        Self {
            file,
            input,
            dirty: false,
            error: None,
            _subscription: subscription,
        }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.input.read(cx).value();
        match self.file.save(&text) {
            Ok(()) => {
                self.dirty = false;
                self.error = None;
            }
            Err(error) => {
                self.dirty = true;
                self.error = Some(format!(
                    "Could not save {}: {error}",
                    self.file.path.display()
                ));
            }
        }
        cx.notify();
        self.error.is_none()
    }
}

impl Render for Document {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .min_h_0()
            .when_some(self.error.as_ref(), |view, error| {
                view.child(
                    Label::new(error.clone())
                        .id("save-error")
                        .p_2()
                        .text_color(cx.theme().danger),
                )
            })
            .child(
                Editor::new(&self.input)
                    .aria_label("File contents")
                    .font_family("JetBrains Mono")
                    .text_size(px(14.))
                    .line_height(relative(1.2))
                    .text_color(rgb(0xbcbec4))
                    .gutter_style(
                        GutterStyle::default()
                            .with_line_number_color(rgb(0x4b5059).into())
                            .with_active_line_number_color(rgb(0xa1a3ab).into()),
                    )
                    .bordered(false)
                    .size_full(),
            )
    }
}
