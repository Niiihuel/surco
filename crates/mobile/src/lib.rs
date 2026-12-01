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
    surco_app::set_haptic(|| {
        let _ = gpui_mobile::packages::vibration::haptic_feedback(gpui_mobile::packages::vibration::HapticFeedback::Light);
    });
    surco_app::surco_engine::backend::set_pick_picture(pick_picture);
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
