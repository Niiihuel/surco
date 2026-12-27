#include "App.h"
#include "Engine.h"
#include "Morphglass/Application/Pasteboard.h"
// shortcut: Morphglass has no public header for this; use it once there is one.
#include "Platform/Android/Internal/AndroidGraphicsBridge.h"
#include "MorphglassAndroidHost.h"
#include <android/native_window_jni.h>
#include <jni.h>
#include <array>
#include <memory>
#include <string>

// Every function here but `heard` is for the UI thread. Texts are UTF-8 bytes: JNI's own spells emoji its way.
#define MUSIC_NATIVE(type, name) extern "C" JNIEXPORT type JNICALL Java_io_github_niiihuel_music_Native_##name

namespace {

using morphglass::android::clearJNIException;
using morphglass::android::currentJNIEnv;

// Threads of the engine cannot find the app's classes.
struct Phone {
    jclass native = nullptr;
    jclass bytes = nullptr;
    jmethodID run = nullptr;
    jmethodID load = nullptr;
    jmethodID order = nullptr;
    jmethodID signIn = nullptr;
    jmethodID share = nullptr;
    jmethodID copy = nullptr;
    jmethodID paste = nullptr;
    jmethodID playerShown = nullptr;
};
Phone phone;

struct Session {
    std::shared_ptr<morphglass::AndroidHost> host;
    jobject view = nullptr;

    ~Session() {
        host.reset();
        if (const auto env = currentJNIEnv(); env && view) {
            env->DeleteGlobalRef(view);
        }
    }

    template<typename... Arguments>
    void call(jmethodID method, Arguments... arguments) const {
        if (const auto env = currentJNIEnv(); env && method) {
            env->CallVoidMethod(view, method, arguments...);
            clearJNIException(env);
        }
    }
};

morphglass::AndroidHost *hostOf(jlong handle) {
    const auto session = reinterpret_cast<Session *>(handle);
    return session ? session->host.get() : nullptr;
}

std::string text(JNIEnv *env, jbyteArray bytes) {
    if (!bytes) {
        return {};
    }
    std::string result(static_cast<size_t>(env->GetArrayLength(bytes)), 0);
    env->GetByteArrayRegion(bytes, 0, static_cast<jsize>(result.size()), reinterpret_cast<jbyte *>(result.data()));
    return result;
}

jbyteArray bytes(JNIEnv *env, std::string_view text) {
    const auto result = env->NewByteArray(static_cast<jsize>(text.size()));
    if (result) {
        env->SetByteArrayRegion(
            result, 0, static_cast<jsize>(text.size()), reinterpret_cast<const jbyte *>(text.data())
        );
    }
    return result;
}

void dispatch(std::function<void()> work) {
    const auto env = currentJNIEnv();
    if (!env) {
        return;
    }
    auto *moved = new std::function<void()>(std::move(work));
    env->CallStaticVoidMethod(phone.native, phone.run, reinterpret_cast<jlong>(moved));
    clearJNIException(env);
}

void load(void *, const MusicSong *song) {
    const auto env = currentJNIEnv();
    if (!env) {
        return;
    }
    const std::array texts{song->url,    song->licenseUrl, song->licenseHeaders, song->title,
                           song->artist, song->album,      song->cover};
    const auto array = env->NewObjectArray(texts.size(), phone.bytes, nullptr);
    for (jsize i = 0; i < static_cast<jsize>(texts.size()); ++i) {
        const auto each = bytes(env, texts[static_cast<size_t>(i)] ? texts[static_cast<size_t>(i)] : "");
        env->SetObjectArrayElement(array, i, each);
        env->DeleteLocalRef(each);
    }
    env->CallStaticVoidMethod(
        phone.native, phone.load, static_cast<jlong>(song->song), static_cast<jboolean>(song->next), array,
        static_cast<jlong>(song->position), static_cast<jboolean>(song->play)
    );
    clearJNIException(env);
    env->DeleteLocalRef(array);
}

void order(void *, int32_t what, int64_t number) {
    if (const auto env = currentJNIEnv()) {
        env->CallStaticVoidMethod(phone.native, phone.order, static_cast<jint>(what), static_cast<jlong>(number));
        clearJNIException(env);
    }
}

} // namespace

extern "C" JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *) {
    JNIEnv *env = nullptr;
    if (vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6) != JNI_OK) {
        return JNI_ERR;
    }
    const auto global = [env](const char *name) {
        const auto local = env->FindClass(name);
        return local ? static_cast<jclass>(env->NewGlobalRef(local)) : nullptr;
    };
    const auto graphics = global("io/github/niiihuel/morphglass/AndroidPlatformGraphics");
    phone.native = global("io/github/niiihuel/music/Native");
    phone.bytes = global("[B");
    if (!graphics || !phone.native || !phone.bytes) {
        return JNI_ERR;
    }
    morphglass::android::setJavaGraphicsBridge(vm, graphics);
    phone.run = env->GetStaticMethodID(phone.native, "run", "(J)V");
    phone.load = env->GetStaticMethodID(phone.native, "load", "(JZ[[BJZ)V");
    phone.order = env->GetStaticMethodID(phone.native, "order", "(IJ)V");
    phone.signIn = env->GetStaticMethodID(phone.native, "signIn", "()V");
    phone.share = env->GetStaticMethodID(phone.native, "share", "([B)V");
    phone.copy = env->GetStaticMethodID(phone.native, "copy", "([B)V");
    phone.paste = env->GetStaticMethodID(phone.native, "paste", "()[B");
    phone.playerShown = env->GetStaticMethodID(phone.native, "playerShown", "(Z)V");
    return phone.run && phone.load && phone.order && phone.signIn && phone.share && phone.copy &&
                   phone.paste && phone.playerShown
               ? JNI_VERSION_1_6
               : JNI_ERR;
}

MUSIC_NATIVE(jbyteArray, start)(JNIEnv *env, jclass, jbyteArray files, jbyteArray name, jbyteArray zone, jbyteArray language) {
    music::Engine::Options options;
    options.dataDirectory = text(env, files);
    options.deviceName = text(env, name);
    options.timeZone = text(env, zone);
    options.translation = text(env, language);
    options.dispatch = dispatch;
    options.load = load;
    options.order = order;
    options.signIn = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.signIn);
            clearJNIException(env);
        }
    };
    options.share = [](const std::string &shared) {
        if (const auto env = currentJNIEnv()) {
            const auto text = bytes(env, shared);
            env->CallStaticVoidMethod(phone.native, phone.share, text);
            clearJNIException(env);
            env->DeleteLocalRef(text);
        }
    };
    options.playerShown = [](bool shown) {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.playerShown, static_cast<jboolean>(shown));
            clearJNIException(env);
        }
    };
    morphglass::Pasteboard::general().setSystem(
        [](const std::string &copied) {
            if (const auto env = currentJNIEnv()) {
                const auto text = bytes(env, copied);
                env->CallStaticVoidMethod(phone.native, phone.copy, text);
                clearJNIException(env);
                env->DeleteLocalRef(text);
            }
        },
        [](const morphglass::Pasteboard::Completion &done) {
            std::string copied;
            if (const auto env = currentJNIEnv()) {
                const auto got = static_cast<jbyteArray>(env->CallStaticObjectMethod(phone.native, phone.paste));
                if (clearJNIException(env); got) {
                    copied = text(env, got);
                    env->DeleteLocalRef(got);
                }
            }
            done(std::move(copied));
        }
    );
    return bytes(env, music::Engine::shared().start(std::move(options)));
}

MUSIC_NATIVE(void, perform)(JNIEnv *, jclass, jlong work) {
    const std::unique_ptr<std::function<void()>> held(reinterpret_cast<std::function<void()> *>(work));
    (*held)();
}

MUSIC_NATIVE(void, heard)(JNIEnv *env, jclass, jlong song, jint what, jlong number, jbyteArray reason) {
    music::Engine::shared().heard(song, what, number, text(env, reason).c_str());
}

MUSIC_NATIVE(void, signedIn)(JNIEnv *env, jclass, jbyteArray cookies) {
    music::Engine::shared().signIn(text(env, cookies));
}

MUSIC_NATIVE(jlong, open)(JNIEnv *env, jclass, jobject view, jbyteArray cache) {
    auto session = std::make_unique<Session>();
    session->view = env->NewGlobalRef(view);
    morphglass::AndroidHost::Options options;
    options.pipelineCacheDirectory = text(env, cache);
    session->host = morphglass::AndroidHost::create(options, nullptr, [] { return music::makeApp(); });
    if (!session->host) {
        return 0;
    }
    const auto type = env->GetObjectClass(view);
    const auto method = [&](const char *name, const char *signature) {
        const auto found = env->GetMethodID(type, name, signature);
        clearJNIException(env);
        return found;
    };
    // The host is the session's, so these do not outlive it.
    const auto raw = session.get();
    auto &host = *session->host;
    host.connectAccessibility(env, view);
    host.setWakeCallback([raw, frame = method("scheduleFrame", "()V")] { raw->call(frame); });
    host.setHapticCallback([raw, haptic = method("performMorphglassHaptic", "(ID)V")](int kind, double intensity) {
        raw->call(haptic, static_cast<jint>(kind), static_cast<jdouble>(intensity));
    });
    host.setTextInputCallback([raw, input = method("setTextInputFromNative", "(ZZ)V")](bool active, bool secure) {
        raw->call(input, static_cast<jboolean>(active), static_cast<jboolean>(secure));
    });
    host.setStatusBarStyleCallback(
        [raw, style = method("onStatusBarStyleFromNative", "(I)V")](morphglass::StatusBarStyle value) {
            raw->call(style, static_cast<jint>(value));
        }
    );
    host.windowScene()->setDrawnPointerRequestHandler([raw, draw = method("setDrawsPointer", "(Z)V")](bool draws) {
        raw->call(draw, static_cast<jboolean>(draws));
        raw->host->windowScene()->setDrawsPointer(draws);
    });
    return reinterpret_cast<jlong>(session.release());
}

MUSIC_NATIVE(void, close)(JNIEnv *, jclass, jlong handle) {
    delete reinterpret_cast<Session *>(handle);
}

MUSIC_NATIVE(void, attach)(JNIEnv *env, jclass, jlong handle, jobject surface, jint width, jint height) {
    const auto host = hostOf(handle);
    const auto window = host && surface ? ANativeWindow_fromSurface(env, surface) : nullptr;
    if (window) {
        host->attachSurface(window, width, height);
        ANativeWindow_release(window);
    }
}

MUSIC_NATIVE(void, resize)(JNIEnv *, jclass, jlong handle, jint width, jint height) {
    if (const auto host = hostOf(handle)) {
        host->resizeSurface(width, height);
    }
}

MUSIC_NATIVE(void, detach)(JNIEnv *, jclass, jlong handle) {
    if (const auto host = hostOf(handle)) {
        host->detachSurface();
    }
}

MUSIC_NATIVE(void, trim)(JNIEnv *, jclass, jlong handle) {
    if (const auto host = hostOf(handle)) {
        host->trimMemory();
    }
}

MUSIC_NATIVE(jdouble, tick)(JNIEnv *, jclass, jlong handle, jdouble time) {
    const auto host = hostOf(handle);
    return host ? host->tick(time) : -1;
}

MUSIC_NATIVE(void, environment)(
    JNIEnv *, jclass, jlong handle, jdouble scale, jboolean dark, jboolean rightToLeft, jdouble top, jdouble left,
    jdouble bottom, jdouble right, jdouble cornerRadius
) {
    if (const auto host = hostOf(handle)) {
        host->updateEnvironment(scale, dark, rightToLeft, {top, left, bottom, right}, cornerRadius);
    }
}

MUSIC_NATIVE(void, camera)(JNIEnv *, jclass, jdouble x, jdouble y, jdouble width, jdouble height) {
    music::shell().camera = lightmorph::Rect{x, y, width, height};
}

MUSIC_NATIVE(void, pointer)(
    JNIEnv *, jclass, jlong handle, jint phase, jint pointer, jint kind, jdouble x, jdouble y, jdouble pressure,
    jint buttons, jint modifiers, jdouble time
) {
    const auto host = hostOf(handle);
    if (!host || phase < 0 || phase > 3) {
        return;
    }
    const auto what = kind == 1   ? morphglass::PointerKind::Touch
                      : kind == 2 ? morphglass::PointerKind::Pen
                                  : morphglass::PointerKind::Mouse;
    host->pointerEvent(
        static_cast<morphglass::PointerPhase>(phase), pointer, what, {x, y}, pressure, buttons, modifiers, time
    );
}

MUSIC_NATIVE(void, hover)(
    JNIEnv *, jclass, jlong handle, jdouble x, jdouble y, jboolean exited, jint modifiers, jdouble time
) {
    if (const auto host = hostOf(handle)) {
        host->hoverEvent({x, y}, exited, modifiers, time);
    }
}

MUSIC_NATIVE(void, scroll)(
    JNIEnv *, jclass, jlong handle, jdouble x, jdouble y, jdouble deltaX, jdouble deltaY, jint modifiers, jdouble time
) {
    if (const auto host = hostOf(handle)) {
        host->scrollWheelEvent({x, y}, {deltaX, deltaY}, modifiers, time);
    }
}

MUSIC_NATIVE(void, key)(
    JNIEnv *env, jclass, jlong handle, jint key, jboolean pressed, jboolean repeats, jint modifiers,
    jbyteArray characters
) {
    const auto host = hostOf(handle);
    if (host && key >= 0 && key <= static_cast<jint>(morphglass::Key::End)) {
        host->keyEvent(
            {static_cast<morphglass::Key>(key), pressed == JNI_TRUE, repeats == JNI_TRUE,
             static_cast<uint32_t>(modifiers), text(env, characters)}
        );
    }
}

MUSIC_NATIVE(void, insert)(JNIEnv *env, jclass, jlong handle, jbyteArray typed) {
    if (const auto host = hostOf(handle)) {
        host->insertText(text(env, typed));
    }
}

MUSIC_NATIVE(void, mark)(JNIEnv *env, jclass, jlong handle, jbyteArray marked, jint caret) {
    if (const auto host = hostOf(handle); host && caret >= 0) {
        host->setMarkedText(text(env, marked), {static_cast<size_t>(caret), 0});
    }
}

MUSIC_NATIVE(void, unmark)(JNIEnv *, jclass, jlong handle) {
    if (const auto host = hostOf(handle)) {
        host->unmarkText();
    }
}

MUSIC_NATIVE(jboolean, back)(JNIEnv *, jclass, jlong handle) {
    const auto host = hostOf(handle);
    return host && host->handleBackPressed();
}
