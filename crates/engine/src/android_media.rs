//! Android system playback: a Media3 session in the app's Java half shows what the Rust player plays.

use image::codecs::jpeg::JpegEncoder;

/// Artwork crosses Binder to System UI with every metadata update, so covers stay small.
pub fn cover_for_session(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    if img.width() <= 512 && img.height() <= 512 && bytes.len() <= 256 * 1024 {
        return Some(bytes.to_vec());
    }
    let mut out = Vec::new();
    img.thumbnail(512, 512)
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, 85))
        .ok()?;
    Some(out)
}

#[cfg(target_os = "android")]
mod native {
    use super::cover_for_session;
    use crate::media_keys::{Key, MediaEvent};
    use crate::now_playing::MetadataDiff;
    use crate::player::PlayerView;
    use jni::objects::{JClass, JObject, JValue};
    use jni::{Env, JavaVM};
    use std::mem::ManuallyDrop;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;

    const CLASS: &str = "io.github.niiihuel.surco.SurcoMedia";

    type Handler = Box<dyn Fn(MediaEvent) + Send>;
    static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);
    static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();

    fn deliver(event: MediaEvent) -> bool {
        let handler = HANDLER
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(handler) = &*handler {
            handler(event);
            true
        } else {
            false
        }
    }

    /// Java calls this on its own thread with the kinds the Media3 session reports.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_niiihuel_surco_SurcoMedia_nativeEvent(
        _env: *mut jni::sys::JNIEnv,
        _class: jni::sys::jclass,
        kind: jni::sys::jint,
        value: jni::sys::jdouble,
    ) {
        let event = match kind {
            1 => MediaEvent::Key(Key::Play),
            2 => MediaEvent::Key(Key::Pause),
            3 => MediaEvent::Key(Key::Toggle),
            4 => MediaEvent::Key(Key::Next),
            5 => MediaEvent::Key(Key::Previous),
            6 if value.is_finite() => MediaEvent::Key(Key::Seek(value)),
            _ => return,
        };
        deliver(event);
    }

    /// Runs `run` with the app's class and its Context on an attached thread.
    /// Errors are logged and the pending Java exception cleared; nothing panics.
    fn with_class(run: impl FnOnce(&mut Env, &JClass, &JObject) -> jni::errors::Result<()>) {
        if let Err(error) = with_app_class(CLASS, run) {
            eprintln!("Surco media: {error}");
        }
    }

    /// Runs `run` with the app's class `name` and its Context on an attached thread, clearing
    /// a pending Java exception so it reaches the caller as an error, not a crash.
    pub(crate) fn with_app_class<T>(
        name: &str,
        run: impl FnOnce(&mut Env, &JClass, &JObject) -> jni::errors::Result<T>,
    ) -> jni::errors::Result<T> {
        let context = ndk_context::android_context();
        let vm = JAVA_VM.get_or_init(|| unsafe { JavaVM::from_raw(context.vm().cast()) });
        let result = vm.attach_current_thread(|env: &mut Env| -> jni::errors::Result<T> {
            // The Context is a process-lifetime global ref: wrapping it must not delete it.
            let context = ManuallyDrop::new(unsafe {
                JObject::from_raw(env, context.context() as jni::sys::jobject)
            });
            let outcome =
                app_class(env, &context, name).and_then(|class| run(env, &class, &context));
            if outcome.is_err() {
                env.exception_clear();
            }
            outcome
        });
        result
    }

    /// The app's class, found through the Context's class loader: a native thread's
    /// `FindClass` only sees the system loader.
    fn app_class<'local>(
        env: &mut Env<'local>,
        context: &JObject,
        name: &str,
    ) -> jni::errors::Result<JClass<'local>> {
        let loader = env
            .call_method(
                context,
                jni::jni_str!("getClassLoader"),
                jni::jni_sig!("()Ljava/lang/ClassLoader;"),
                &[],
            )?
            .l()?;
        let name = env.new_string(name)?;
        let loaded = ManuallyDrop::new(
            env.call_method(
                &loader,
                jni::jni_str!("loadClass"),
                jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                &[JValue::Object(&name)],
            )?
            .l()?,
        );
        Ok(unsafe { JClass::from_raw(env, loaded.as_raw()) })
    }

    pub struct Controls {
        metadata: MetadataDiff,
        artwork: Option<(String, String)>,
        started: Instant,
    }

    impl Controls {
        pub fn start(handler: impl Fn(MediaEvent) + Send + 'static) -> Self {
            *HANDLER
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Box::new(handler));
            with_class(|env, class, context| {
                env.call_static_method(
                    class,
                    jni::jni_str!("start"),
                    jni::jni_sig!("(Landroid/content/Context;)V"),
                    &[JValue::Object(context)],
                )?;
                Ok(())
            });
            Self {
                metadata: MetadataDiff::default(),
                artwork: None,
                started: Instant::now(),
            }
        }

        pub fn show(&mut self, view: &PlayerView) {
            let Some(snapshot) = self
                .metadata
                .changed(view, self.started.elapsed().as_secs_f64())
            else {
                return;
            };
            match serde_json::to_string(&snapshot) {
                Ok(json) => with_class(|env, class, _| {
                    let json = env.new_string(&json)?;
                    env.call_static_method(
                        class,
                        jni::jni_str!("publish"),
                        jni::jni_sig!("(Ljava/lang/String;)V"),
                        &[JValue::Object(&json)],
                    )?;
                    Ok(())
                }),
                Err(error) => eprintln!("Surco could not publish Now Playing: {error}"),
            }
            let artwork = snapshot
                .track
                .and_then(|track| track.artwork_url.map(|url| (track.id, url)));
            if artwork != self.artwork {
                self.artwork = artwork.clone();
                if let Some((track_id, url)) = artwork {
                    deliver(MediaEvent::Artwork { track_id, url });
                }
            }
        }
    }

    impl Drop for Controls {
        fn drop(&mut self) {
            *HANDLER
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
            with_class(|env, class, _| {
                env.call_static_method(class, jni::jni_str!("stop"), jni::jni_sig!("()V"), &[])?;
                Ok(())
            });
        }
    }

    pub fn artwork(track: &str, url: &str, bytes: &[u8]) {
        let Some(cover) = cover_for_session(bytes) else {
            return;
        };
        with_class(|env, class, _| {
            let track = env.new_string(track)?;
            let url = env.new_string(url)?;
            let cover = env.byte_array_from_slice(&cover)?;
            env.call_static_method(
                class,
                jni::jni_str!("artwork"),
                jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;[B)V"),
                &[
                    JValue::Object(&track),
                    JValue::Object(&url),
                    JValue::Object(&cover),
                ],
            )?;
            Ok(())
        });
    }
}

#[cfg(target_os = "android")]
pub use native::{artwork, Controls};
#[cfg(target_os = "android")]
pub(crate) use native::with_app_class;

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};
    use std::io::Cursor;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbImage::new(width, height)
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_large_cover_comes_back_scaled_down() {
        let cover = cover_for_session(&png(1024, 768)).expect("a decodable cover");
        let decoded = image::load_from_memory(&cover).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (512, 384));
    }

    #[test]
    fn a_small_cover_is_passed_through_untouched() {
        let small = png(64, 64);
        assert_eq!(cover_for_session(&small), Some(small));
    }

    #[test]
    fn bytes_that_are_not_an_image_give_no_cover() {
        assert_eq!(cover_for_session(b"not an image"), None);
    }
}
