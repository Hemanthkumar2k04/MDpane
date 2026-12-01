use gpui_kit::base::StyledExt;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{
    Icon, IconName, Sizable, TitleBar,
    button::{Button, ButtonVariants},
    label::Label,
};
use gpui_kit::*;

use super::MarkdownViewer;

const GEAR_ICON: &[u8] = include_bytes!("../icons/gear.svg");
const HOME_ICON: &[u8] = include_bytes!("../icons/home.svg");

impl MarkdownViewer {
    pub(super) fn render_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let weak_this = cx.weak_entity();

        div()
            .relative()
            .w_full()
            .child(
                TitleBar::new().h(px(44.)).child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Popover::new("burger-menu")
                                .anchor(Anchor::TopLeft)
                                .p_1p5()
                                .trigger(
                                    Button::new("burger")
                                        .ghost()
                                        .icon(IconName::Menu)
                                        .tooltip("Menu"),
                                )
                                .content(move |_, _, cx| {
                                    let weak_this_file = weak_this.clone();
                                    let weak_this_cfg = weak_this.clone();
                                    let popover = cx.weak_entity();
                                    let popover_cfg = popover.clone();

                                    div()
                                        .v_flex()
                                        .gap(px(5.))
                                        .min_w(px(140.))
                                        .child(
                                            Button::new("menu-file")
                                                .ghost()
                                                .w_full()
                                                .child(
                                                    div()
                                                        .h_flex()
                                                        .w_full()
                                                        .items_center()
                                                        .justify_start()
                                                        .gap_2()
                                                        .child(Icon::new(IconName::File).size_4())
                                                        .child(Label::new("File").text_base()),
                                                )
                                                .on_click(move |_, window, cx| {
                                                    _ = popover.update(cx, |state, cx| {
                                                        state.dismiss(window, cx)
                                                    });
                                                    _ = weak_this_file.update(cx, |this, cx| {
                                                        this.pick_file(window, cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new("menu-config")
                                                .ghost()
                                                .w_full()
                                                .child(
                                                    div()
                                                        .h_flex()
                                                        .w_full()
                                                        .items_center()
                                                        .justify_start()
                                                        .gap_2()
                                                        .child(
                                                            Icon::empty().data(GEAR_ICON).size_4(),
                                                        )
                                                        .child(Label::new("Config").text_base()),
                                                )
                                                .on_click(move |_, window, cx| {
                                                    _ = popover_cfg.update(cx, |state, cx| {
                                                        state.dismiss(window, cx)
                                                    });
                                                    _ = weak_this_cfg.update(cx, |this, cx| {
                                                        this.open_config_dialog(window, cx);
                                                    });
                                                }),
                                        )
                                }),
                        )
                        .child(
                            div().child(
                                Button::new("home-btn")
                                    .tooltip("Home")
                                    .icon(Icon::empty().data(HOME_ICON).large())
                                    .ghost()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.file_generation = this.file_generation.wrapping_add(1);
                                        this.edit_generation = this.edit_generation.wrapping_add(1);
                                        this.content = None;
                                        this.file_path = None;
                                        this.dirty = false;
                                        this.refresh_recent_metadata(window, cx);
                                        cx.notify();
                                    })),
                            ),
                        ),
                ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Label::new("MDpane").text_sm()),
            )
    }
}
