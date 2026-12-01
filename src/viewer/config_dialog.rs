use gpui_kit::base::StyledExt;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{
    ActiveTheme, IndexPath, Sizable, WindowExt as _,
    button::{Button, ButtonVariants},
    dialog::DialogFooter,
    label::Label,
};
use gpui_kit::*;

use crate::config::{DEFAULT_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE};

use super::MarkdownViewer;

impl MarkdownViewer {
    pub(super) fn open_config_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut fonts: Vec<SharedString> = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .map(SharedString::from)
            .collect();
        fonts.sort();
        fonts.dedup();

        let selected = fonts
            .iter()
            .position(|f| f.as_ref() == self.config.editor.font_family)
            .map(IndexPath::new);

        let font_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(fonts), selected, window, cx).searchable(true)
        });

        self.font_select_subscription = Some(cx.subscribe(
            &font_select,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(family)) = event {
                    this.config.editor.font_family = family.to_string();
                    this.persist_config(cx);
                    cx.notify();
                }
            },
        ));

        let weak_this = cx.weak_entity();

        window.open_dialog(cx, move |dialog, _window, cx| {
            let (current_family, current_size) = weak_this
                .upgrade()
                .map(|viewer| {
                    let editor = &viewer.read(cx).config.editor;
                    (editor.font_family.clone(), editor.font_size)
                })
                .unwrap_or_else(|| ("JetBrains Mono".to_string(), DEFAULT_EDITOR_FONT_SIZE));

            let weak_dec = weak_this.clone();
            let weak_inc = weak_this.clone();

            dialog
                .title("Config")
                .centered()
                .w(px(480.))
                .child(
                    div()
                        .v_flex()
                        .gap_4()
                        .py_2()
                        .child(
                            div()
                                .v_flex()
                                .gap_2()
                                .child(
                                    Label::new("Editor")
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                )
                                .child(div().w_full().h(px(1.)).bg(cx.theme().border)),
                        )
                        .child(
                            div()
                                .h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(Label::new("Font Family"))
                                .child(
                                    div().w(px(240.)).child(
                                        Select::new(&font_select)
                                            .placeholder(current_family)
                                            .menu_max_h(px(260.)),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(Label::new("Font Size"))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("editor-font-size-dec")
                                                .small()
                                                .label("-")
                                                .on_click(move |_, _, cx| {
                                                    _ = weak_dec.update(cx, |this, cx| {
                                                        this.config.editor.font_size =
                                                            (this.config.editor.font_size - 1.0)
                                                                .max(MIN_EDITOR_FONT_SIZE);
                                                        this.persist_config(cx);
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(div().min_w(px(56.)).flex().justify_center().child(
                                            Label::new(format!(
                                                "{} px",
                                                current_size.round() as u32
                                            )),
                                        ))
                                        .child(
                                            Button::new("editor-font-size-inc")
                                                .small()
                                                .label("+")
                                                .on_click(move |_, _, cx| {
                                                    _ = weak_inc.update(cx, |this, cx| {
                                                        this.config.editor.font_size =
                                                            (this.config.editor.font_size + 1.0)
                                                                .min(MAX_EDITOR_FONT_SIZE);
                                                        this.persist_config(cx);
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                ),
                        ),
                )
                .footer(
                    DialogFooter::new().child(
                        Button::new("config-done")
                            .secondary()
                            .bg(black())
                            .label("Done")
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    ),
                )
        });
    }
}
