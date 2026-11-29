//! Surco's native GPUI desktop host.

pub mod host;
mod icons;
mod theme;
mod ui;
pub mod video_surface;

pub use surco_engine;

use gpui_kit::{px, size, AppContext, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions};
use surco_engine::{paths::{data_dir, storage_path}, storage::{FileStorage, APP_ID}};

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let dir = data_dir(APP_ID)?;
    let result = std::rc::Rc::new(std::cell::RefCell::new(Ok(())));
    let startup = result.clone();
    gpui_kit::application()
        .with_assets(icons::SurcoAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            *startup.borrow_mut() = (|| -> gpui_kit::Result<()> {
                theme::install(cx)?;
                let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
                let options = WindowOptions {
                    titlebar: Some(TitlebarOptions { title: Some("Surco".into()), ..Default::default() }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(720.), px(480.))),
                    ..Default::default()
                };
                gpui_kit::open_window(options, cx, |window, cx| {
                    let bridge = host::HostBridge::restore(FileStorage::open(storage_path(&dir)));
                    let app = cx.new(|cx| host::SurcoApp::new(bridge, dir.join("offline"), window, cx));
                    // The window close button minimizes instead of quitting when the setting is on.
                    let weak = app.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        let minimize = weak.read_with(cx, |app, _| app.bridge.state.settings.close_minimizes).unwrap_or(false);
                        if minimize {
                            window.minimize_window();
                        }
                        !minimize
                    });
                    // Autostart passes `--minimized` so the window opens in the background.
                    if std::env::args().any(|arg| arg == "--minimized") {
                        window.minimize_window();
                    }
                    app
                })?;
                cx.activate(true);
                Ok(())
            })();
            if startup.borrow().is_err() {
                cx.quit();
            }
        });
    result.replace(Ok(()))?;
    Ok(())
}
