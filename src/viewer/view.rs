use std::path::{Path, PathBuf};

use gpui_kit::base::StyledExt;
use gpui_kit::component::input::Editor;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, IndexPath, Sizable, ThemeStyled, TitleBar, WindowExt as _,
    button::{Button, ButtonVariants},
    dialog::DialogFooter,
    h_resizable,
    label::Label,
    resizable_panel,
    text::TextView,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::config::{DEFAULT_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE};
use crate::{
    has_non_drive_uri_scheme, is_unc_or_device_path, is_unc_or_device_raw, parse_file_uri,
    percent_decode_utf8,
};

use super::{MarkdownViewer, Save};

const GEAR_ICON: &[u8] = include_bytes!("../icons/gear.svg");
const HOME_ICON: &[u8] = include_bytes!("../icons/home.svg");
const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const BLOCKED_IMAGE_URI: &str = "mdpane-blocked://invalid";

fn sanitize_external_url(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_ascii_control() || c.is_whitespace())
    {
        return None;
    }

    let rest = if let Some(prefix) = trimmed.get(..8)
        && prefix.eq_ignore_ascii_case("https://")
    {
        &trimmed[8..]
    } else if let Some(prefix) = trimmed.get(..7)
        && prefix.eq_ignore_ascii_case("http://")
    {
        &trimmed[7..]
    } else {
        return None;
    };

    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    Some(trimmed)
}

fn strip_query_and_fragment(raw: &str) -> &str {
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment)
}

fn is_restricted_system_path(path: &Path) -> bool {
    if is_unc_or_device_path(path) {
        return true;
    }
    #[cfg(unix)]
    {
        if path.starts_with("/dev") || path.starts_with("/proc") || path.starts_with("/sys") {
            return true;
        }
    }
    false
}

fn validate_local_image_file(path: &Path) -> Option<PathBuf> {
    if is_restricted_system_path(path) {
        return None;
    }

    // Inspect symlink target before following it so a local symlink cannot redirect to a UNC share.
    if let Ok(link_meta) = std::fs::symlink_metadata(path)
        && link_meta.file_type().is_symlink()
    {
        let link_target = std::fs::read_link(path).ok()?;
        if is_restricted_system_path(&link_target) {
            return None;
        }
    }

    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }

    let canonical = std::fs::canonicalize(path).ok()?;
    if is_restricted_system_path(&canonical) {
        return None;
    }
    let canonical_meta = std::fs::metadata(&canonical).ok()?;
    if !canonical_meta.is_file() || canonical_meta.len() > MAX_IMAGE_BYTES {
        return None;
    }

    Some(canonical)
}

fn join_base_dir(base_dir: Option<&Path>, raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || is_unc_or_device_raw(raw) {
        return None;
    }
    let candidate = Path::new(raw);
    if is_unc_or_device_path(candidate) {
        return None;
    }
    if candidate.is_absolute() {
        Some(candidate.to_path_buf())
    } else {
        base_dir.map(|base| base.join(candidate))
    }
}

fn resolve_local_image_path(raw: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(candidate) = join_base_dir(base_dir, raw)
        && let Some(valid) = validate_local_image_file(&candidate)
    {
        return Some(valid);
    }

    if let Some(decoded) = percent_decode_utf8(raw)
        && decoded != raw
        && let Some(candidate) = join_base_dir(base_dir, &decoded)
        && let Some(valid) = validate_local_image_file(&candidate)
    {
        return Some(valid);
    }

    let stripped = strip_query_and_fragment(raw);
    if stripped != raw {
        if let Some(candidate) = join_base_dir(base_dir, stripped)
            && let Some(valid) = validate_local_image_file(&candidate)
        {
            return Some(valid);
        }
        if let Some(decoded) = percent_decode_utf8(stripped)
            && let Some(candidate) = join_base_dir(base_dir, &decoded)
            && let Some(valid) = validate_local_image_file(&candidate)
        {
            return Some(valid);
        }
    }

    None
}

fn blocked_image_source() -> ImageSource {
    ImageSource::Resource(Resource::Uri(SharedUri::from(BLOCKED_IMAGE_URI)))
}

fn resolve_markdown_image_source(uri: &SharedUri, base_dir: Option<&Path>) -> ImageSource {
    let raw = uri.as_ref().trim();
    if raw.is_empty() || raw.contains('\0') || is_unc_or_device_raw(raw) {
        return blocked_image_source();
    }

    if raw
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        if let Some(path) = parse_file_uri(raw)
            && let Some(valid) = validate_local_image_file(&path)
        {
            return ImageSource::from(valid);
        }
        let stripped = strip_query_and_fragment(raw);
        if stripped != raw
            && let Some(path) = parse_file_uri(stripped)
            && let Some(valid) = validate_local_image_file(&path)
        {
            return ImageSource::from(valid);
        }
        return blocked_image_source();
    }

    if has_non_drive_uri_scheme(raw) {
        return blocked_image_source();
    }

    match resolve_local_image_path(raw, base_dir) {
        Some(valid) => ImageSource::from(valid),
        None => blocked_image_source(),
    }
}

impl MarkdownViewer {
    fn render_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.file_generation = this.file_generation.wrapping_add(1);
                                        this.edit_generation = this.edit_generation.wrapping_add(1);
                                        this.content = None;
                                        this.file_path = None;
                                        this.dirty = false;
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

    fn render_body(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let base_dir = self
            .file_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);

        let content = match &self.content {
            Some(content) => h_resizable("editor-preview-split")
                .child(
                    resizable_panel().size_range(px(200.)..Pixels::MAX).child(
                        Editor::new(&self.editor)
                            .h(relative(1.))
                            .bordered(false)
                            .font_family(SharedString::from(self.config.editor.font_family.clone()))
                            .text_size(px(self.config.editor.font_size)),
                    ),
                )
                .child(
                    resizable_panel().size_range(px(200.)..Pixels::MAX).child(
                        div().size_full().p_4().child(
                            TextView::markdown("markdown-content", content.clone())
                                .image_source(move |uri| {
                                    resolve_markdown_image_source(uri, base_dir.as_deref())
                                })
                                .inline_code_style(StyleRefinement::default().py(px(1.)))
                                .scrollable(true)
                                .on_link_click(|url, _, _, cx| {
                                    if let Some(safe_url) = sanitize_external_url(url.as_ref()) {
                                        cx.open_url(safe_url);
                                    }
                                }),
                        ),
                    ),
                )
                .into_any_element(),

            None => div()
                .flex_1()
                .h_full()
                .flex()
                .flex_row()
                .w_full()
                .text_color(cx.theme().muted_foreground)
                .when(!self.history.entries.is_empty(), |el| {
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
                            .child(div().flex().flex_col().gap_5().children(
                                self.history.entries.iter().map(|path| {
                                    let name = path
                                        .file_name()
                                        .map(|name| name.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| path.display().to_string());
                                    let group_id: SharedString =
                                        format!("recent-row-{}", path.display()).into();
                                    let open_path = path.clone();
                                    let remove_path = path.clone();

                                    div()
                                        .relative()
                                        .w_full()
                                        .group(group_id.clone())
                                        .child(
                                            Button::new(format!("recent-{}", path.display()))
                                                .ghost()
                                                .icon(IconName::FileText)
                                                .w_full()
                                                .child(Label::new(name).text_lg())
                                                .tooltip(format!("{}", path.to_string_lossy()))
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
                                        )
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
                .into_any_element(),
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

    fn open_config_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

#[cfg(test)]
mod tests {
    use gpui_kit::{ImageSource, Resource, SharedUri};

    use super::{BLOCKED_IMAGE_URI, resolve_markdown_image_source, sanitize_external_url};

    #[::core::prelude::rust_2024::test]
    fn resolves_relative_image_paths_against_document_dir() {
        let temp_root =
            std::env::temp_dir().join(format!("mdpane-img-rel-test-{}", std::process::id()));
        let assets_dir = temp_root.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        let file = assets_dir.join("banner.png");
        std::fs::write(&file, b"png").unwrap();
        let expected = std::fs::canonicalize(&file).unwrap();

        let uri: SharedUri = "assets/banner.png".into();
        match resolve_markdown_image_source(&uri, Some(&temp_root)) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(path.as_ref(), expected.as_path());
            }
            _ => panic!("expected Resource::Path for relative image"),
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[::core::prelude::rust_2024::test]
    fn resolves_percent_encoded_and_fragment_local_images_when_present() {
        let temp_root =
            std::env::temp_dir().join(format!("mdpane-img-frag-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let file = temp_root.join("my banner.png");
        std::fs::write(&file, b"png").unwrap();
        let expected = std::fs::canonicalize(&file).unwrap();

        let uri: SharedUri = "my%20banner.png#gh-dark-mode-only".into();
        match resolve_markdown_image_source(&uri, Some(&temp_root)) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(path.as_ref(), expected.as_path());
            }
            _ => panic!("expected Resource::Path for existing local image"),
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[::core::prelude::rust_2024::test]
    fn blocks_external_unc_and_non_regular_image_sources() {
        for bad in [
            "https://example.com/logo.png",
            "http://example.com/logo.png",
            "data:image/png;base64,iVBORw0KGgo=",
            "//attacker.com/share/leak.png",
            "\\\\attacker.com\\share\\leak.png",
            "file://attacker.com/share/leak.png",
            "file:///dev/zero",
            "/dev/null",
            "missing.png",
        ] {
            let uri: SharedUri = bad.into();
            match resolve_markdown_image_source(&uri, None) {
                ImageSource::Resource(Resource::Uri(resolved)) => {
                    assert_eq!(resolved.as_ref(), BLOCKED_IMAGE_URI, "for input {bad}");
                }
                _ => panic!("expected blocked Resource::Uri for {bad}"),
            }
        }
    }

    #[::core::prelude::rust_2024::test]
    fn sanitizes_external_urls() {
        assert_eq!(
            sanitize_external_url("  https://example.com/a?b=1#c  "),
            Some("https://example.com/a?b=1#c")
        );
        assert_eq!(sanitize_external_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_external_url("file:///etc/passwd"), None);
        assert_eq!(sanitize_external_url("https://"), None);
        assert_eq!(sanitize_external_url("https:///path"), None);
        assert_eq!(sanitize_external_url("https://example.com/a\nb"), None);
        assert_eq!(sanitize_external_url("https://example.com/a\0b"), None);
    }
}
