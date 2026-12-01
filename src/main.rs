#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod paths;
mod recent_files;
mod storage;
mod viewer;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry, TitleBar};
use gpui_kit::*;

use paths::parse_open_target;
use storage::resolve_app_paths;
use viewer::{MarkdownViewer, Save};

struct OpenRouter {
    pending: Option<PathBuf>,
    dispatch: Option<Box<dyn Fn(PathBuf)>>,
}

fn main() {
    let (recent_files_path, config_path) = resolve_app_paths();
    let cli_file = std::env::args_os()
        .nth(1)
        .and_then(|arg| parse_open_target(&arg));
    let router = Rc::new(RefCell::new(OpenRouter {
        pending: cli_file,
        dispatch: None,
    }));

    let app = application().with_assets(assets::Assets);
    {
        let router = Rc::clone(&router);
        app.on_open_urls(move |urls| {
            if let Some(path) = urls.first().and_then(|u| parse_open_target(u.as_ref())) {
                let mut state = router.borrow_mut();
                if let Some(dispatch) = state.dispatch.as_ref() {
                    dispatch(path);
                } else {
                    state.pending = Some(path);
                }
            }
        });
    }

    app.run(move |cx| {
        init(cx);

        #[cfg(target_os = "macos")]
        cx.bind_keys([KeyBinding::new("cmd-s", Save, None)]);
        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([KeyBinding::new("ctrl-s", Save, None)]);

        {
            let registry = ThemeRegistry::global_mut(cx);
            registry
                .load_themes_from_str(include_str!("./themes/charcoal.json"))
                .expect("Bundled theme should be valid");
        }
        let theme_config = ThemeRegistry::global(cx)
            .themes()
            .values()
            .find(|t| t.name == "Charcoal Dark")
            .cloned()
            .expect("Bundled theme should be registered");
        let initial = size(px(1440.), px(900.));
        Theme::update(cx, |theme| theme.dark_theme = theme_config);
        Theme::change(ThemeMode::Dark, None, cx);

        let (window_handle, viewer) = open_window(
            WindowOptions {
                app_id: Some("mdpane".into()),
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    initial,
                ))),
                window_background: WindowBackgroundAppearance::Transparent,
                ..TitleBar::window_options()
            },
            cx,
            |window, cx| {
                cx.new(|cx| MarkdownViewer::new(window, cx, recent_files_path, config_path))
            },
        )
        .expect("Failed to open window");

        let async_cx = cx.to_async();
        let open_now = {
            let mut state = router.borrow_mut();
            state.dispatch = Some(Box::new(move |path| {
                let viewer = viewer.clone();
                async_cx
                    .spawn(async move |cx| {
                        cx.update(|cx| {
                            _ = window_handle.update(cx, |_, window, cx| {
                                viewer.update(cx, |this, cx| this.load_file(path, window, cx));
                            });
                        });
                    })
                    .detach();
            }));
            state.pending.take()
        };

        if let Some(path) = open_now
            && let Some(dispatch) = router.borrow().dispatch.as_ref()
        {
            dispatch(path);
        }
    });
}
