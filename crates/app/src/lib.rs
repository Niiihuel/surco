//! Surco's native GPUI host, for the desktop and, given their platform, the phones.

pub mod host;
mod icons;
mod theme;
mod ui;
pub mod video_surface;

pub use surco_engine;

use gpui_kit::{AppContext, Application, QuitMode, WindowOptions};
use std::{path::PathBuf, sync::OnceLock};
use surco_engine::storage::FileStorage;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use surco_engine::{paths::data_dir, storage::APP_ID};

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    run_with(gpui_kit::application(), data_dir(APP_ID)?)
}

static SAFE_AREA: OnceLock<fn() -> (f32, f32)> = OnceLock::new();

/// The phone's platform layer says how much its status and gesture bars cover, top and bottom.
pub fn set_safe_area(insets: fn() -> (f32, f32)) {
    let _ = SAFE_AREA.set(insets);
}

pub(crate) fn safe_area() -> (f32, f32) {
    SAFE_AREA.get().map_or((0., 0.), |insets| insets())
}

#[cfg(target_os = "ios")]
static KEYBOARD_BOTTOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The iOS host reports the part of the window covered by a docked keyboard.
#[cfg(target_os = "ios")]
pub fn set_keyboard_bottom_inset(inset: f32) {
    KEYBOARD_BOTTOM.store(inset.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn keyboard_bottom_inset() -> f32 {
    #[cfg(target_os = "ios")]
    {
        f32::from_bits(KEYBOARD_BOTTOM.load(std::sync::atomic::Ordering::Relaxed))
    }
    #[cfg(not(target_os = "ios"))]
    {
        0.
    }
}

static SHARE: OnceLock<fn(&str) -> Result<(), String>> = OnceLock::new();

/// The phone's platform layer opens its own share sheet with a text.
pub fn set_share(share: fn(&str) -> Result<(), String>) {
    let _ = SHARE.set(share);
}

/// Hands `text` to the system's share sheet; false where there is none, as on the desktop.
pub(crate) fn share(text: &str) -> bool {
    SHARE.get().is_some_and(|share| {
        share(text)
            .map_err(|error| eprintln!("share: {error}"))
            .is_ok()
    })
}

type ShareImage = fn(&[u8]) -> Result<(), String>;
static SHARE_IMAGE: OnceLock<ShareImage> = OnceLock::new();

/// Registers the platform share sheet for a PNG image.
pub fn set_share_image(share: ShareImage) {
    let _ = SHARE_IMAGE.set(share);
}

/// Hands a PNG to the system's share sheet; false where there is none, as on the desktop.
pub(crate) fn share_image(png: &[u8]) -> bool {
    SHARE_IMAGE.get().is_some_and(|share| {
        share(png)
            .map_err(|error| eprintln!("share image: {error}"))
            .is_ok()
    })
}

static HAPTIC: OnceLock<fn()> = OnceLock::new();

/// The phone's platform layer gives a short tick, as on a long press.
pub fn set_haptic(tick: fn()) {
    let _ = HAPTIC.set(tick);
}

pub(crate) fn haptic() {
    if let Some(tick) = HAPTIC.get() {
        tick()
    }
}

fn launch(cx: &mut gpui_kit::App, dir: PathBuf) -> gpui_kit::Result<()> {
    gpui_kit::init(cx);
    theme::install(cx)?;
    gpui_kit::open_window(window_options(cx), cx, |window, cx| {
        let mut bridge =
            host::HostBridge::restore(FileStorage::open(surco_engine::paths::storage_path(&dir)));
        bridge.state.mobile = ui::mobile_layout();
        let app = cx.new(|cx| host::SurcoApp::new(bridge, dir.join("offline"), window, cx));
        #[cfg(debug_assertions)]
        app.update(cx, |app, cx| ui::modals::wrapped::open_demo(app, &dir, window, cx));
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            // The window close button minimizes instead of quitting when the setting is on.
            let weak = app.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let minimize = weak
                    .read_with(cx, |app, _| app.bridge.state.settings.close_minimizes)
                    .unwrap_or(false);
                if minimize {
                    window.minimize_window();
                }
                !minimize
            });
            // Autostart passes `--minimized` so the window opens in the background.
            if std::env::args().any(|arg| arg == "--minimized") {
                window.minimize_window();
            }
        }
        app
    })?;
    cx.activate(true);
    Ok(())
}

/// Starts Surco for a host that drives its own run loop (iOS / UIKit), returning the handle
/// that keeps GPUI's application state alive after the launch callback returns.
#[cfg(target_os = "ios")]
pub fn start_embedded(application: Application, dir: PathBuf) -> gpui_kit::ApplicationHandle {
    application
        .with_assets(icons::SurcoAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run_embedded(move |cx| {
            if let Err(error) = launch(cx, dir) {
                eprintln!("surco: {error}");
            }
        })
}

/// Runs Surco on `application`, keeping its files in `dir`. The phones pass the application
/// their platform layer built; on them the window fills the screen.
pub fn run_with(application: Application, dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let result = std::rc::Rc::new(std::cell::RefCell::new(Ok(())));
    let startup = result.clone();
    application
        .with_assets(icons::SurcoAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            *startup.borrow_mut() = launch(cx, dir);
            if startup.borrow().is_err() {
                cx.quit();
            }
        });
    result.replace(Ok(()))?;
    Ok(())
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn window_options(cx: &mut gpui_kit::App) -> WindowOptions {
    use gpui_kit::{px, size, Bounds, TitlebarOptions, WindowBounds};
    // SURCO_MOBILE=1 opens a phone-sized window, to work on the phones' layout here.
    let (window, least) = if ui::mobile_layout() {
        ((412., 892.), (320., 480.))
    } else {
        ((1180., 780.), (720., 480.))
    };
    let bounds = Bounds::centered(None, size(px(window.0), px(window.1)), cx);
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Surco".into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(least.0), px(least.1))),
        ..Default::default()
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn window_options(_: &mut gpui_kit::App) -> WindowOptions {
    WindowOptions::default()
}
