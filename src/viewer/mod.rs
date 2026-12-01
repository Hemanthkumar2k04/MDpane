mod config_dialog;
mod home;
mod io;
mod media;
mod titlebar;
mod workspace;

use std::path::PathBuf;

use gpui_kit::base::StyledExt;
use gpui_kit::base::input::{EditorState, InputEvent};
use gpui_kit::component::{ActiveTheme, ThemeStyled, label::Label};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::config::AppConfig;
use crate::recent_files::RecentFiles;

actions!(markdown_viewer, [Save]);

pub(crate) struct MarkdownViewer {
    file_path: Option<PathBuf>,
    content: Option<SharedString>,
    editor: Entity<EditorState>,
    _editor_subscription: Subscription,
    edit_generation: u64,
    file_generation: u64,
    dirty: bool,
    history: RecentFiles,
    recent_files_path: Option<PathBuf>,
    history_save_gen: u64,
    config: AppConfig,
    config_path: Option<PathBuf>,
    config_save_gen: u64,
    font_select_subscription: Option<Subscription>,
}

impl MarkdownViewer {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        recent_files_path: Option<PathBuf>,
        config_path: Option<PathBuf>,
    ) -> Self {
        let editor = cx.new(|cx| EditorState::new(window, cx));
        let _editor_subscription = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.edit_generation = this.edit_generation.wrapping_add(1);
                let generation = this.edit_generation;
                let file_generation = this.file_generation;
                let editor = editor.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(150))
                        .await;
                    _ = this.update(cx, |this, cx| {
                        // Only the latest keystroke for the active document wins.
                        if this.file_generation == file_generation
                            && this.edit_generation == generation
                            && this.file_path.is_some()
                        {
                            this.content = Some(editor.read(cx).value());
                            this.dirty = true;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        });
        let history = recent_files_path
            .as_deref()
            .map(RecentFiles::load)
            .unwrap_or_default();
        let config = config_path
            .as_deref()
            .map(AppConfig::load)
            .unwrap_or_default();
        Self {
            content: None,
            editor,
            _editor_subscription,
            edit_generation: 0,
            file_generation: 0,
            dirty: false,
            file_path: None,
            history,
            recent_files_path,
            history_save_gen: 0,
            config,
            config_path,
            config_save_gen: 0,
            font_select_subscription: None,
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = match &self.content {
            Some(content) => self.render_workspace(content, cx),
            None => self.render_home(cx),
        };

        div().flex().flex_1().w_full().min_h_0().child(content)
    }

    fn render_foot(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .min_h(px(30.))
            .flex()
            .flex_row()
            .mx_5()
            .justify_start()
            .items_center()
            .child(div().when_some(self.file_path.as_ref(), |el, path| {
                el.child(Label::new(path.display().to_string()).text_sm())
            }))
            .child(div().when(self.content.is_some(), |el| {
                el.h_flex().w_full().px_3().py_2().gap_4().child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_full_style(cx)
                        .border_1()
                        .when_else(
                            self.dirty,
                            |el| el.border_color(cx.theme().warning.opacity(0.35)),
                            |el| el.border_color(cx.theme().success.opacity(0.35)),
                        )
                        .child(if !self.dirty {
                            Label::new("Saved").text_color(cx.theme().success.opacity(0.7))
                        } else {
                            Label::new("Not Saved").text_color(cx.theme().warning.opacity(0.7))
                        }),
                )
            }))
    }
}

impl Render for MarkdownViewer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("root")
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.save_file(window, cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .text_color(cx.theme().foreground)
            .child(self.render_titlebar(cx))
            .child(self.render_body(cx))
            .child(self.render_foot(cx))
    }
}
