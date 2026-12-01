use std::path::Path;

use gpui_kit::component::input::Editor;
use gpui_kit::component::{h_resizable, resizable_panel, text::TextView};
use gpui_kit::*;

use super::MarkdownViewer;
use super::media::{resolve_markdown_image_source, sanitize_external_url};

impl MarkdownViewer {
    pub(super) fn render_workspace(
        &self,
        content: &SharedString,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let base_dir = self
            .file_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);

        h_resizable("editor-preview-split")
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
            .into_any_element()
    }
}
