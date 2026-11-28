#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod recent_files;
mod viewer;

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry, TitleBar};
use gpui_kit::*;

use viewer::{MarkdownViewer, Save};

struct OpenRouter {
    pending: Option<std::path::PathBuf>,
    dispatch: Option<Box<dyn Fn(std::path::PathBuf)>>,
}

fn resolve_app_paths() -> (Option<std::path::PathBuf>, Option<std::path::PathBuf>) {
    let Some(config_dir) = dirs::config_dir() else {
        eprintln!("Warning: No config directory found; running without persistence.");
        return (None, None);
    };
    let app_dir = config_dir.join("mdpane");
    if let Err(err) = std::fs::create_dir_all(&app_dir) {
        eprintln!(
            "Warning: Failed to create config directory {}: {err}; running without persistence.",
            app_dir.display()
        );
        return (None, None);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&app_dir, std::fs::Permissions::from_mode(0o700));
    }

    (
        Some(app_dir.join("recent_files.json")),
        Some(app_dir.join("config.json")),
    )
}

fn parse_open_target(raw: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    let text = raw.to_string_lossy();
    let path = if let Some(rest) = text.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        let mut decoded = Vec::with_capacity(rest.len());
        let bytes = rest.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%'
                && i + 2 < bytes.len()
                && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(byte) = u8::from_str_radix(hex, 16)
            {
                decoded.push(byte);
                i += 3;
                continue;
            }
            decoded.push(bytes[i]);
            i += 1;
        }
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut decoded = String::from_utf8(decoded).ok()?;
        #[cfg(windows)]
        if decoded.starts_with('/') && decoded.as_bytes().get(2) == Some(&b':') {
            decoded.remove(0);
        }
        std::path::PathBuf::from(decoded)
    } else {
        std::path::PathBuf::from(raw)
    };

    std::path::absolute(path).ok()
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
