//! Environ — Linux shell environment manager.
//!
//! UI entry point. The application depends only on `gpui-kit` for its windowing and
//! component layer; all shell and file logic lives in the `environ-*` crates.

use environ_app::EnvironApp;
use environ_services::{AppPaths, WorkspaceService};
use gpui_kit::*;
use tracing_subscriber::EnvFilter;

fn main() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("environ=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

    let paths = AppPaths::from_env();
    let service = WorkspaceService::new(paths);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            init_app(cx);
            let service = service.clone();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1240.), px(820.)), cx)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let service = service.clone();
                cx.new(|cx| EnvironApp::new(service, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

fn init_app(cx: &mut App) {
    gpui_kit::init(cx);
    cx.set_app_identity("dev.environ.Environ", "Environ");
}
