//! Surco on the phones: gpui-mobile's platform layer drives the same GPUI app as the desktop.

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    use gpui_mobile::android::jni as platform;
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("surco"));
    platform::install_panic_hook();
    if let Err(error) = trust_system_certificates(&app) {
        log::error!("certificates: {error}");
    }
    let Some(dir) = app.internal_data_path() else {
        return log::error!("Android gave no data directory");
    };
    let _platform = platform::init_platform(&app);
    surco_app::set_safe_area(|| {
        platform::platform().and_then(|platform| platform.primary_window()).map_or((0., 0.), |window| {
            let insets = window.safe_area_insets_logical();
            (insets.top, insets.bottom)
        })
    });
    surco_app::set_share(|text| gpui_mobile::packages::share::share_text(text, None));
    surco_app::set_share_image(share_image);
    surco_app::set_haptic(|| {
        let _ = gpui_mobile::packages::vibration::haptic_feedback(gpui_mobile::packages::vibration::HapticFeedback::Light);
    });
    surco_app::surco_engine::backend::set_pick_picture(pick_picture);
    surco_app::surco_engine::backend::set_pick_import_file(pick_import_file);
    surco_app::surco_engine::backend::set_scan_code(scan_code);
    gpui_mobile::packages::deeplink::set_deep_link_handler(|link| surco_app::surco_engine::backend::open_link(link.to_owned()));
    if let Ok(Some(link)) = gpui_mobile::packages::deeplink::get_initial_link() {
        surco_app::surco_engine::backend::open_link(link);
    }
    let Some(shared) = platform::shared_platform() else {
        return log::error!("gpui-mobile gave no platform");
    };
    if let Err(error) = surco_app::run_with(gpui_kit::Application::with_platform(shared.into_rc()), dir) {
        log::error!("surco: {error}");
    }
    // The activity is gone but Android may keep the process. A later launch would start GPUI
    // again on another thread, which it refuses, so the process ends with its activity.
    // shortcut: playing on after the activity closes needs a media service; end there then.
    std::process::exit(0);
}

#[cfg(target_os = "android")]
fn share_image(png: &[u8]) -> Result<(), String> {
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    use jni::objects::JValue;
    with_env(|env| {
        let activity = activity(env)?;
        let bridge = find_app_class(env, "io.github.niiihuel.surco.SurcoShare")?;
        let png = env.byte_array_from_slice(png).map_err(|error| error.to_string())?;
        env.call_static_method(
            &bridge,
            jni::jni_str!("replay"),
            jni::jni_sig!("(Landroid/app/Activity;[B)V"),
            &[JValue::Object(&activity), JValue::Object(&png)],
        )
        .map(|_| ())
        .map_err(|error| {
            env.exception_clear();
            error.to_string()
        })
    })
}

/// Every request over TLS checks its certificate with Android, which needs the activity first.
#[cfg(target_os = "android")]
fn trust_system_certificates(app: &android_activity::AndroidApp) -> Result<(), jni::errors::Error> {
    // SAFETY: the pointers are the live VM and activity android-activity was started with.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity = unsafe { jni::objects::JObject::from_raw(env, app.activity_as_ptr().cast()) };
        rustls_platform_verifier::android::init_with_env(env, activity)
    })
}

/// A photo from the phone's own picker, or the camera's, as its bytes.
#[cfg(target_os = "android")]
fn pick_picture(camera: bool) -> Option<Vec<u8>> {
    use gpui_mobile::packages::image_picker::{pick_image, ImagePickerOptions, ImageSource};
    let source = if camera { ImageSource::Camera } else { ImageSource::Gallery };
    let picked = pick_image(&ImagePickerOptions { source, ..Default::default() }).map_err(|error| log::error!("photo: {error}")).ok()??;
    read_uri(&picked.path).map_err(|error| log::error!("photo {}: {error}", picked.path)).ok()
}

/// A CSV file from Android's Storage Access Framework, as its display name and bytes.
#[cfg(target_os = "android")]
fn pick_import_file() -> Option<(String, Vec<u8>)> {
    use gpui_mobile::packages::file_selector::{open_file, OpenFileOptions, TypeGroup};
    let options = OpenFileOptions {
        accept_type_groups: vec![TypeGroup {
            label: "CSV".into(),
            extensions: vec!["csv".into()],
            mime_types: vec![
                "text/csv".into(),
                "text/comma-separated-values".into(),
                "application/csv".into(),
                "text/plain".into(),
            ],
            utis: Vec::new(),
        }],
        initial_directory: None,
    };
    let picked = open_file(&options).map_err(|error| log::error!("csv: {error}")).ok()??;
    let bytes = read_uri(&picked.path).map_err(|error| log::error!("csv {}: {error}", picked.path)).ok()?;
    Some((picked.name, bytes))
}

/// Opens the phone's code scanner; the code read comes back as a link.
#[cfg(target_os = "android")]
fn scan_code() {
    use gpui_mobile::android::jni::{activity, find_app_class, with_env};
    use jni::objects::JValue;
    let result = with_env(|env| {
        let activity = activity(env)?;
        // Off the main thread FindClass only sees the system's classes: the app's own class
        // is looked up through the activity's class loader.
        let scanner = find_app_class(env, "io.github.niiihuel.surco.SurcoScanner")?;
        env.call_static_method(
            &scanner,
            jni::jni_str!("scan"),
            jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&activity)],
        )
        .map(|_| ())
        .map_err(|error| {
            env.exception_clear();
            error.to_string()
        })
    });
    if let Err(error) = result {
        log::error!("scan code: {error}");
    }
}

/// The bytes behind a picker's answer: a `content://` address is opened through the content
/// resolver, whose file descriptor is read here; anything else is a path.
#[cfg(target_os = "android")]
fn read_uri(uri: &str) -> Result<Vec<u8>, String> {
    use std::{io::Read, os::fd::FromRawFd};
    use gpui_mobile::android::jni::{activity, with_env};
    use jni::objects::JValue;
    if !uri.starts_with("content:") {
        return std::fs::read(uri.trim_start_matches("file://")).map_err(|error| error.to_string());
    }
    let fd = with_env(|env| {
        let fd = (|| {
            let activity = activity(env).map_err(jni::errors::Error::ParseFailed)?;
            let resolver = env
                .call_method(&activity, jni::jni_str!("getContentResolver"), jni::jni_sig!("()Landroid/content/ContentResolver;"), &[])?
                .l()?;
            let text = env.new_string(uri)?;
            let parsed = env
                .call_static_method(jni::jni_str!("android/net/Uri"), jni::jni_str!("parse"), jni::jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&text)])?
                .l()?;
            let mode = env.new_string("r")?;
            let descriptor = env
                .call_method(
                    &resolver,
                    jni::jni_str!("openFileDescriptor"),
                    jni::jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"),
                    &[JValue::Object(&parsed), JValue::Object(&mode)],
                )?
                .l()?;
            env.call_method(&descriptor, jni::jni_str!("detachFd"), jni::jni_sig!("()I"), &[])?.i()
        })();
        fd.map_err(|error| {
            env.exception_clear();
            error.to_string()
        })
    })?;
    let mut bytes = Vec::new();
    unsafe { std::fs::File::from_raw_fd(fd) }.read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes)
}

#[cfg(target_os = "ios")]
extern crate gpui_mobile;

#[cfg(target_os = "ios")]
mod ios {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::path::PathBuf;

    extern "C" {
        fn surco_ios_log(message: *const c_char);
        fn surco_ios_share(text: *const c_char) -> i32;
        fn surco_ios_share_image(bytes: *const u8, length: usize) -> i32;
        fn surco_ios_pick_picture(camera: i32, length: *mut usize) -> *mut u8;
        fn surco_ios_scan_code();
        fn surco_ios_free(ptr: *mut u8);
    }

    static LOGGER: NsLogLogger = NsLogLogger;

    struct NsLogLogger;

    impl log::Log for NsLogLogger {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Info
        }

        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                log_message(&format!("[{}] {}: {}", record.level(), record.target(), record.args()));
            }
        }

        fn flush(&self) {}
    }

    fn log_message(message: &str) {
        let sanitized;
        let c_str = match CString::new(message) {
            Ok(text) => text,
            Err(_) => {
                sanitized = message.replace('\0', " ");
                CString::new(sanitized).unwrap_or_default()
            }
        };
        // SAFETY: `c_str` is a valid NUL-terminated UTF-8 string for the duration of the call.
        unsafe { surco_ios_log(c_str.as_ptr()) };
    }

    thread_local! {
        // UIKit owns the event loop; keep GPUI's Application alive after startup returns.
        static APP: std::cell::RefCell<Option<gpui_kit::ApplicationHandle>> = const {
            std::cell::RefCell::new(None)
        };
    }

    #[no_mangle]
    pub extern "C" fn surco_ios_keyboard_changed(bottom_inset: f32) {
        surco_app::set_keyboard_bottom_inset(bottom_inset);
        APP.with(|slot| {
            if let Some(app) = slot.borrow().as_ref() {
                app.update(|cx| cx.refresh_windows());
            }
        });
    }

    #[no_mangle]
    pub extern "C" fn surco_ios_start(data_dir: *const c_char) -> *mut c_void {
        let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Info));
        std::panic::set_hook(Box::new(|info| log_message(&format!("surco panic: {info}"))));

        if data_dir.is_null() {
            log::error!("iOS gave no data directory");
            return std::ptr::null_mut();
        }
        // SAFETY: Objective-C passes a valid NUL-terminated filesystem path.
        let dir = PathBuf::from(unsafe { CStr::from_ptr(data_dir) }.to_string_lossy().into_owned());
        if dir.as_os_str().is_empty() {
            log::error!("iOS gave an empty data directory");
            return std::ptr::null_mut();
        }

        let app_ptr = gpui_mobile::ios::ffi::gpui_ios_initialize();
        if app_ptr.is_null() {
            log::error!("gpui_ios_initialize returned null");
            return std::ptr::null_mut();
        }

        surco_app::set_safe_area(|| {
            let (top, bottom, _, _) = gpui_mobile::safe_area_insets();
            (top, bottom)
        });
        surco_app::set_share(share_text);
        surco_app::set_share_image(share_image);
        surco_app::set_haptic(|| {
            let _ = gpui_mobile::packages::vibration::haptic_feedback(
                gpui_mobile::packages::vibration::HapticFeedback::Light,
            );
        });
        surco_app::surco_engine::backend::set_pick_picture(pick_picture);
        surco_app::surco_engine::backend::set_scan_code(scan_code);
        gpui_mobile::packages::deeplink::set_deep_link_handler(|link| surco_app::surco_engine::backend::open_link(link.to_owned()));
        if let Ok(Some(link)) = gpui_mobile::packages::deeplink::get_initial_link() {
            surco_app::surco_engine::backend::open_link(link);
        }

        let platform = gpui_mobile::ios::current_platform(false);
        let handle = surco_app::start_embedded(gpui_kit::Application::with_platform(platform), dir);
        APP.with(|slot| *slot.borrow_mut() = Some(handle));

        gpui_mobile::ios::ffi::gpui_ios_did_finish_launching(app_ptr);
        gpui_mobile::ios::set_status_bar_style(gpui_mobile::StatusBarContentStyle::Light);
        app_ptr
    }

    fn share_text(text: &str) -> Result<(), String> {
        let text = CString::new(text).map_err(|error| error.to_string())?;
        // SAFETY: `text` is a valid NUL-terminated UTF-8 string for the duration of the call.
        if unsafe { surco_ios_share(text.as_ptr()) } != 0 {
            Ok(())
        } else {
            Err("iOS could not open the share sheet".into())
        }
    }

    fn share_image(png: &[u8]) -> Result<(), String> {
        // The bridge copies the image bytes before returning.
        if unsafe { surco_ios_share_image(png.as_ptr(), png.len()) } != 0 {
            Ok(())
        } else {
            Err("iOS could not open the image share sheet".into())
        }
    }

    /// Opens the phone's code scanner; the code read comes back as a link.
    fn scan_code() {
        // SAFETY: the native side takes no arguments and returns once the scanner is open.
        unsafe { surco_ios_scan_code() }
    }

    /// A photo from the phone's own picker, or the camera's, as its bytes.
    fn pick_picture(camera: bool) -> Option<Vec<u8>> {
        let mut length = 0usize;
        // SAFETY: `length` is valid for writes; non-null pointers from `surco_ios_pick_picture`
        // point to `length` bytes allocated with `malloc` and freed via `surco_ios_free`.
        let ptr = unsafe { surco_ios_pick_picture(i32::from(camera), &mut length) };
        if ptr.is_null() {
            return None;
        }
        let bytes = if length > 0 {
            Some(unsafe { std::slice::from_raw_parts(ptr, length) }.to_vec())
        } else {
            None
        };
        unsafe { surco_ios_free(ptr) };
        bytes
    }
}
