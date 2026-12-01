use std::time::SystemTime;

use gpui_kit::base::StyledExt;
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable,
    button::{Button, ButtonVariants},
    label::Label,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::MarkdownViewer;

fn format_relative_time(modified: SystemTime, now: SystemTime) -> String {
    let Ok(elapsed) = now.duration_since(modified) else {
        return "just now".to_string();
    };
    let secs = elapsed.as_secs();
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 86_400 * 30 {
        format!("{}d ago", secs / 86_400)
    } else if secs < 86_400 * 365 {
        format!("{}mo ago", secs / (86_400 * 30))
    } else {
        format!("{}y ago", secs / (86_400 * 365))
    }
}

impl MarkdownViewer {
    pub(super) fn render_home(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_row()
            .w_full()
            .text_color(cx.theme().muted_foreground)
            .when(!self.history.entries.is_empty(), |el| {
                let now = SystemTime::now();
                el.child(
                    div()
                        .min_w(px(300.))
                        .flex_none()
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_start()
                        .gap_8()
                        .p_10()
                        .child(Label::new("Recent files").text_2xl())
                        .child(div().flex().flex_col().items_start().gap_5().children(
                            self.history.entries.iter().enumerate().map(|(idx, entry)| {
                                let path = &entry.path;
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| path.display().to_string());
                                let edited_text = entry
                                    .modified
                                    .map(|modified| format_relative_time(modified, now));
                                let tooltip = match &edited_text {
                                    Some(age) => {
                                        format!("{} (edited {age})", path.to_string_lossy())
                                    }
                                    None => format!("{}", path.to_string_lossy()),
                                };
                                let group_id: SharedString =
                                    format!("recent-row-{}", path.display()).into();
                                let open_path = path.clone();
                                let remove_path = path.clone();

                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap_2()
                                    .group(group_id.clone())
                                    .child(Label::new(format!("{}.", idx + 1)).text_lg())
                                    .child(
                                        div()
                                            .relative()
                                            .child(
                                                Button::new(format!("recent-{}", path.display()))
                                                    .ghost()
                                                    .icon(IconName::FileText)
                                                    .child(Label::new(name).text_lg())
                                                    .tooltip(tooltip)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.load_file(
                                                                open_path.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(-6.))
                                                    .right(px(-6.))
                                                    .occlude()
                                                    .invisible()
                                                    .group_hover(group_id, |el| el.visible())
                                                    .hover(|el| el.visible())
                                                    .child(
                                                        Button::new(format!(
                                                            "remove-recent-{}",
                                                            path.display()
                                                        ))
                                                        .secondary()
                                                        .xsmall()
                                                        .icon(IconName::Close)
                                                        .tooltip("Remove from recent")
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.remove_recent(
                                                                    &remove_path,
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                    ),
                                            ),
                                    )
                                    .when_some(edited_text, |el, age| {
                                        el.child(Label::new("•").mr(px(-2.))).child(
                                            Label::new(age)
                                                .text_xs()
                                                .ml(px(-4.))
                                                .text_color(cx.theme().muted_foreground),
                                        )
                                    })
                            }),
                        )),
                )
                .child(div().w(px(1.)).h_full().bg(cx.theme().border))
            })
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_5()
                    .child(
                        Label::new("Open a file to view")
                            .text_3xl()
                            .mt(px(-100.))
                            .mb(px(50.)),
                    )
                    .child(
                        Button::new("open-file-btn")
                            .child(Label::new("Open a file").text_xl())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_file(window, cx);
                            }))
                            .tooltip("Select a file to open"),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::format_relative_time;

    #[::core::prelude::rust_2024::test]
    fn formats_relative_modified_timestamps() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        assert_eq!(format_relative_time(now, now), "just now");
        assert_eq!(
            format_relative_time(now + Duration::from_secs(30), now),
            "just now"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(59), now),
            "just now"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(300), now),
            "5m ago"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(7_200), now),
            "2h ago"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(3 * 86_400), now),
            "3d ago"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(65 * 86_400), now),
            "2mo ago"
        );
        assert_eq!(
            format_relative_time(now - Duration::from_secs(400 * 86_400), now),
            "1y ago"
        );
    }
}
