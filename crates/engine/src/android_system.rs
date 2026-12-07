//! System services the engine asks Android for.

use std::path::Path;

use jni::objects::JValue;

use crate::i18n::t;

const UPDATER: &str = "io.github.niiihuel.surco.SurcoUpdater";

// shortcut: no-op until the mobile app wires its Java helpers; wire it with the lock-screen work.
pub fn notify(_title: &str, _body: &str) {}

/// Hands a checked release to Android's installer through SurcoUpdater. Ok means the system
/// took it and may still ask the user to confirm; an error says what the user must do.
pub fn install_package(path: &Path) -> Result<(), String> {
    let path = path.to_string_lossy().into_owned();
    let outcome = crate::android_media::with_app_class(UPDATER, |env, class, context| {
        let path = env.new_string(&path)?;
        env.call_static_method(
            class,
            jni::jni_str!("install"),
            jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;)I"),
            &[JValue::Object(context), JValue::Object(&path)],
        )?
        .i()
    });
    match outcome {
        // STARTED: the system's installer has it, and may still ask the user to confirm.
        Ok(0) => Ok(()),
        // NEEDS_PERMISSION: the setting that allows it is open.
        Ok(1) => Err(t!("backend-update-allow").into_owned()),
        // OTHER_KEY: the package is in Downloads and the uninstall prompt is open.
        Ok(2) => Err(t!("backend-update-other-key").into_owned()),
        Ok(other) => Err(format!("SurcoUpdater: {other}")),
        Err(error) => {
            Err(t!("backend-update-replace-failed", error = error.to_string()).into_owned())
        }
    }
}
