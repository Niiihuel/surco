#include "Actions.h"
#include "App.h"
#include "Engine.h"
#include "Updates.h"
// shortcut: Morphglass has no public header for this; use it once there is one.
#include "Platform/Android/Internal/AndroidGraphicsBridge.h"
#include "MorphglassAndroidHost.h"
#include <android/native_window_jni.h>
#include <jni.h>
#include <array>
#include <memory>
#include <cstring>
#include <string>

// Every function here but `said` is for the UI thread. Texts are UTF-8 bytes: JNI's own spells emoji its way.
#define MUSIC_NATIVE(type, name) extern "C" JNIEXPORT type JNICALL Java_io_github_niiihuel_music_Native_##name

namespace {

using morphglass::android::clearJNIException;
using morphglass::android::currentJNIEnv;

// Threads of the engine cannot find the app's classes.
struct Phone {
    JavaVM *vm = nullptr;
    jobject app = nullptr;
    jclass native = nullptr;
    jclass appleDrm = nullptr;
    jmethodID drmOpen = nullptr;
    jmethodID drmProvide = nullptr;
    jmethodID drmBegin = nullptr;
    jmethodID drmPush = nullptr;
    jmethodID drmEnd = nullptr;
    jmethodID drmAbort = nullptr;
    jmethodID run = nullptr;
    jmethodID page = nullptr;
    jmethodID script = nullptr;
    jmethodID state = nullptr;
    jmethodID signIn = nullptr;
    jmethodID pickAvatar = nullptr;
    jmethodID pickLocalFiles = nullptr;
    jmethodID pickLocalFolder = nullptr;
    jmethodID pickWidevineDevice = nullptr;
    jmethodID listen = nullptr;
    jmethodID routes = nullptr;
    jmethodID share = nullptr;
    jmethodID playerShown = nullptr;
    jmethodID install = nullptr;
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

// Calls a method of Native with texts, and with a number before them.
template<size_t count>
void tell(jmethodID method, jlong number, const std::array<const char *, count> &texts) {
    const auto env = currentJNIEnv();
    if (!env) {
        return;
    }
    std::array<jvalue, count + 1> arguments;
    arguments[0].j = number;
    for (size_t i = 0; i < count; ++i) {
        arguments[i + 1].l = bytes(env, texts[i]);
    }
    env->CallStaticVoidMethodA(phone.native, method, arguments.data());
    clearJNIException(env);
    for (size_t i = 0; i < count; ++i) {
        env->DeleteLocalRef(arguments[i + 1].l);
    }
}

void open(void *, const MusicSite *site) {
    // Without a number it closes.
    site ? tell<3>(phone.page, site->page, {site->address, site->script, site->login}) : tell<3>(phone.page, 0, {"", "", ""});
}

void run(void *, const char *code) {
    tell<1>(phone.script, 0, {code});
}

// For the lock screen, and for the service that keeps the music on.
void show() {
    const auto &state = music::Engine::shared().state();
    const auto env = currentJNIEnv();
    if (!env) {
        return;
    }
    const std::array texts{bytes(env, state.address), bytes(env, state.heading()), bytes(env, state.artist), bytes(env, state.album), bytes(env, state.cover)};
    env->CallStaticVoidMethod(
        phone.native, phone.state, texts[0], texts[1], texts[2], texts[3], texts[4],
        static_cast<jlong>(music::Engine::shared().position()), static_cast<jlong>(state.duration),
        static_cast<jboolean>(state.playing), static_cast<jboolean>(state.buffering)
    );
    clearJNIException(env);
    for (const auto text : texts) {
        env->DeleteLocalRef(text);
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
    phone.appleDrm = global("io/github/niiihuel/music/AppleMusicDrm");
    if (!graphics || !phone.native || !phone.appleDrm) {
        return JNI_ERR;
    }
    phone.vm = vm;
    morphglass::android::setJavaGraphicsBridge(vm, graphics);
    phone.run = env->GetStaticMethodID(phone.native, "run", "(J)V");
    phone.page = env->GetStaticMethodID(phone.native, "page", "(J[B[B[B)V");
    phone.script = env->GetStaticMethodID(phone.native, "script", "(J[B)V");
    phone.state = env->GetStaticMethodID(phone.native, "state", "([B[B[B[B[BJJZZ)V");
    phone.signIn = env->GetStaticMethodID(phone.native, "signIn", "(Ljava/lang/String;Ljava/lang/String;)V");
    phone.pickAvatar = env->GetStaticMethodID(phone.native, "pickAvatar", "()V");
    phone.pickLocalFiles = env->GetStaticMethodID(phone.native, "pickLocalFiles", "()V");
    phone.pickLocalFolder = env->GetStaticMethodID(phone.native, "pickLocalFolder", "()V");
    phone.pickWidevineDevice = env->GetStaticMethodID(phone.native, "pickWidevineDevice", "()V");
    phone.listen = env->GetStaticMethodID(phone.native, "listen", "()V");
    phone.routes = env->GetStaticMethodID(phone.native, "routes", "()Z");
    phone.share = env->GetStaticMethodID(phone.native, "share", "([B[B)V");
    phone.playerShown = env->GetStaticMethodID(phone.native, "playerShown", "(Z)V");
    phone.install = env->GetStaticMethodID(phone.native, "install", "([B)V");
    phone.drmOpen = env->GetStaticMethodID(phone.appleDrm, "openSession", "([B)[B");
    phone.drmProvide = env->GetStaticMethodID(phone.appleDrm, "provideLicense", "([B)V");
    phone.drmBegin = env->GetStaticMethodID(phone.appleDrm, "beginTrack", "(Ljava/lang/String;II[B)V");
    phone.drmPush = env->GetStaticMethodID(phone.appleDrm, "pushBatch", "([BIZ)V");
    phone.drmEnd = env->GetStaticMethodID(phone.appleDrm, "endTrack", "()V");
    phone.drmAbort = env->GetStaticMethodID(phone.appleDrm, "abortTrack", "()V");
    return phone.run && phone.page && phone.script && phone.state && phone.signIn && phone.pickAvatar &&
                   phone.pickLocalFiles && phone.pickLocalFolder && phone.pickWidevineDevice && phone.listen &&
                   phone.routes && phone.share && phone.playerShown && phone.install &&
                   phone.drmOpen && phone.drmProvide && phone.drmBegin && phone.drmPush && phone.drmEnd && phone.drmAbort
               ? JNI_VERSION_1_6
               : JNI_ERR;
}

MUSIC_NATIVE(jbyteArray, start)(JNIEnv *env, jclass, jobject appContext, jbyteArray files, jbyteArray language) {
    if (!phone.app && appContext) {
        phone.app = env->NewGlobalRef(appContext);
    }
    if (phone.vm && phone.app) {
        musicAndroidContext(phone.vm, phone.app);
    }
    music::Engine::Options options;
    options.dataDirectory = text(env, files);
    options.translation = text(env, language);
    options.dispatch = dispatch;
    options.open = open;
    options.run = run;
    options.signIn = [](const std::string &service, const std::string &url) {
        if (const auto env = currentJNIEnv()) {
            const auto name = env->NewStringUTF(service.c_str());
            const auto link = env->NewStringUTF(url.c_str());
            env->CallStaticVoidMethod(phone.native, phone.signIn, name, link);
            clearJNIException(env);
            if (name) env->DeleteLocalRef(name);
            if (link) env->DeleteLocalRef(link);
        }
    };
    options.pickAvatar = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.pickAvatar);
            clearJNIException(env);
        }
    };
    options.pickLocalFiles = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.pickLocalFiles);
            clearJNIException(env);
        }
    };
    options.pickLocalFolder = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.pickLocalFolder);
            clearJNIException(env);
        }
    };
    options.pickWidevineDevice = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.pickWidevineDevice);
            clearJNIException(env);
        }
    };
    options.listen = [] {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.listen);
            clearJNIException(env);
        }
    };
    options.routes = [] {
        const auto env = currentJNIEnv();
        const bool shown = env && env->CallStaticBooleanMethod(phone.native, phone.routes) && !env->ExceptionCheck();
        if (env) {
            clearJNIException(env);
        }
        return shown;
    };
    options.share = [](const std::string &title, const std::string &url) {
        if (const auto env = currentJNIEnv()) {
            const auto name = bytes(env, title);
            const auto link = bytes(env, url);
            env->CallStaticVoidMethod(phone.native, phone.share, name, link);
            clearJNIException(env);
            env->DeleteLocalRef(name);
            env->DeleteLocalRef(link);
        }
    };
    options.playerShown = [](bool shown) {
        if (const auto env = currentJNIEnv()) {
            env->CallStaticVoidMethod(phone.native, phone.playerShown, static_cast<jboolean>(shown));
            clearJNIException(env);
        }
    };
    options.restart = [](const std::string &package) {
        if (const auto env = currentJNIEnv()) {
            const auto file = bytes(env, package);
            env->CallStaticVoidMethod(phone.native, phone.install, file);
            clearJNIException(env);
            env->DeleteLocalRef(file);
        }
    };
    static const auto always = std::make_shared<int>();
    music::Engine::shared().observe(always, show);
    return bytes(env, music::Engine::shared().start(std::move(options)));
}

MUSIC_NATIVE(void, perform)(JNIEnv *, jclass, jlong work) {
    const std::unique_ptr<std::function<void()>> held(reinterpret_cast<std::function<void()> *>(work));
    (*held)();
}

MUSIC_NATIVE(void, said)(JNIEnv *env, jclass, jlong page, jbyteArray what) {
    music::Engine::shared().said(page, what ? text(env, what).c_str() : nullptr);
}

MUSIC_NATIVE(void, order)(JNIEnv *, jclass, jint action, jdouble number) {
    music::Engine::shared().perform(static_cast<MusicAction>(action), number);
}

MUSIC_NATIVE(void, signedIn)(JNIEnv *env, jclass, jbyteArray login) {
    music::Engine::shared().signIn(text(env, login));
}

MUSIC_NATIVE(void, picked)(JNIEnv *env, jclass, jbyteArray file) {
    music::pickedPicture(text(env, file));
}

MUSIC_NATIVE(void, importedLocal)(JNIEnv *env, jclass, jbyteArray joined) {
    const std::string all = text(env, joined);
    std::vector<std::string> paths;
    size_t start = 0;
    while (start < all.size()) {
        const size_t end = all.find('\n', start);
        const auto line = all.substr(start, end == std::string::npos ? std::string::npos : end - start);
        if (!line.empty()) {
            paths.push_back(line);
        }
        if (end == std::string::npos) {
            break;
        }
        start = end + 1;
    }
    music::importLocal(paths);
}

MUSIC_NATIVE(void, pickedWidevine)(JNIEnv *env, jclass, jbyteArray file) {
    music::pickedWidevine(text(env, file));
}

MUSIC_NATIVE(void, heard)(JNIEnv *env, jclass, jbyteArray what) {
    music::Engine::shared().heard(text(env, what));
}

MUSIC_NATIVE(void, notInstalled)(JNIEnv *env, jclass, jbyteArray reason) {
    music::failUpdate(text(env, reason));
}

MUSIC_NATIVE(jlong, open)(JNIEnv *env, jclass, jobject view, jbyteArray cache) {
    auto session = std::make_unique<Session>();
    session->view = env->NewGlobalRef(view);
    morphglass::AndroidHost::Options options;
    options.pipelineCacheDirectory = text(env, cache);
    const auto type = env->GetObjectClass(view);
    music::shell().television = env->CallBooleanMethod(view, env->GetMethodID(type, "isTelevision", "()Z")) == JNI_TRUE;
    session->host = morphglass::AndroidHost::create(options, nullptr, [] { return music::makeApp(); });
    if (!session->host) {
        return 0;
    }
    const auto method = [&](const char *name, const char *signature) {
        const auto found = env->GetMethodID(type, name, signature);
        clearJNIException(env);
        return found;
    };
    // The host is the session's, so these do not outlive it.
    const auto raw = session.get();
    auto &host = *session->host;
    host.connectAccessibility(env, view);
    host.connectTextInput(env, view);
    host.setWakeCallback([raw, frame = method("scheduleFrame", "()V")] { raw->call(frame); });
    host.setHapticCallback([raw, haptic = method("performMorphglassHaptic", "(ID)V")](int kind, double intensity) {
        raw->call(haptic, static_cast<jint>(kind), static_cast<jdouble>(intensity));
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

namespace {

std::string drmLastError;

JNIEnv *drmJni() {
    if (phone.vm) {
        JNIEnv *env = nullptr;
        if (phone.vm->GetEnv(reinterpret_cast<void **>(&env), JNI_VERSION_1_6) == JNI_OK && env) return env;
        if (phone.vm->AttachCurrentThread(&env, nullptr) == JNI_OK && env) return env;
    }
    return currentJNIEnv();
}

jbyteArray drmByteArray(JNIEnv *env, const uint8_t *data, size_t len) {
    const auto arr = env->NewByteArray(static_cast<jsize>(len));
    if (arr && len > 0) {
        env->SetByteArrayRegion(arr, 0, static_cast<jsize>(len), reinterpret_cast<const jbyte *>(data));
    }
    return arr;
}

bool drmFailed(JNIEnv *env) {
    if (!env) {
        drmLastError = "no JNIEnv available on this thread";
        return true;
    }
    if (env->ExceptionCheck()) {
        const auto ex = env->ExceptionOccurred();
        env->ExceptionClear();
        if (ex) {
            if (const auto cls = env->GetObjectClass(ex)) {
                if (const auto toString = env->GetMethodID(cls, "toString", "()Ljava/lang/String;")) {
                    if (const auto text = static_cast<jstring>(env->CallObjectMethod(ex, toString))) {
                        if (!env->ExceptionCheck()) {
                            const char *chars = env->GetStringUTFChars(text, nullptr);
                            if (chars) {
                                drmLastError = chars;
                                env->ReleaseStringUTFChars(text, chars);
                            }
                        }
                    }
                    if (env->ExceptionCheck()) env->ExceptionClear();
                }
            }
            env->DeleteLocalRef(ex);
        }
        if (drmLastError.empty()) drmLastError = "Java exception in AppleMusicDrm";
        return true;
    }
    return false;
}

} // namespace

extern "C" int64_t musicDrmOpen(const uint8_t *pssh, size_t psshLen, uint8_t *out, size_t outCap) {
    JNIEnv *env = drmJni();
    if (drmFailed(env)) return -1;
    const auto arr = drmByteArray(env, pssh, psshLen);
    const auto result = static_cast<jbyteArray>(env->CallStaticObjectMethod(phone.appleDrm, phone.drmOpen, arr));
    if (arr) env->DeleteLocalRef(arr);
    if (drmFailed(env)) {
        if (result) env->DeleteLocalRef(result);
        return -1;
    }
    if (!result) {
        drmLastError = "MediaDrm openSession returned no challenge";
        return -1;
    }
    const auto len = env->GetArrayLength(result);
    if (len <= 0 || static_cast<size_t>(len) > outCap) {
        env->DeleteLocalRef(result);
        drmLastError = "MediaDrm challenge size does not fit output buffer";
        return -1;
    }
    env->GetByteArrayRegion(result, 0, len, reinterpret_cast<jbyte *>(out));
    env->DeleteLocalRef(result);
    drmLastError.clear();
    return static_cast<int64_t>(len);
}

extern "C" int64_t musicDrmProvideLicense(const uint8_t *license, size_t licenseLen) {
    JNIEnv *env = drmJni();
    if (drmFailed(env)) return -1;
    const auto arr = drmByteArray(env, license, licenseLen);
    env->CallStaticVoidMethod(phone.appleDrm, phone.drmProvide, arr);
    if (arr) env->DeleteLocalRef(arr);
    if (drmFailed(env)) return -1;
    return 0;
}

extern "C" int64_t musicDrmBegin(const char *outPath, int sampleRate, int channels, const uint8_t *csd, size_t csdLen) {
    JNIEnv *env = drmJni();
    if (drmFailed(env)) return -1;
    const auto path = env->NewStringUTF(outPath ? outPath : "");
    const auto arr = drmByteArray(env, csd, csdLen);
    env->CallStaticVoidMethod(phone.appleDrm, phone.drmBegin, path, static_cast<jint>(sampleRate), static_cast<jint>(channels), arr);
    if (path) env->DeleteLocalRef(path);
    if (arr) env->DeleteLocalRef(arr);
    if (drmFailed(env)) return -1;
    return 0;
}

extern "C" int64_t musicDrmPush(const uint8_t *packed, size_t packedLen, size_t count, int isLast) {
    JNIEnv *env = drmJni();
    if (drmFailed(env)) return -1;
    const auto arr = drmByteArray(env, packed, packedLen);
    env->CallStaticVoidMethod(phone.appleDrm, phone.drmPush, arr, static_cast<jint>(count), isLast != 0 ? JNI_TRUE : JNI_FALSE);
    if (arr) env->DeleteLocalRef(arr);
    if (drmFailed(env)) return -1;
    return 0;
}

extern "C" int64_t musicDrmEnd() {
    JNIEnv *env = drmJni();
    if (drmFailed(env)) return -1;
    env->CallStaticVoidMethod(phone.appleDrm, phone.drmEnd);
    if (drmFailed(env)) return -1;
    return 0;
}

extern "C" void musicDrmAbort() {
    JNIEnv *env = drmJni();
    if (!env) return;
    env->CallStaticVoidMethod(phone.appleDrm, phone.drmAbort);
    clearJNIException(env);
}

extern "C" int64_t musicDrmLastError(uint8_t *out, size_t outCap) {
    if (!out || outCap == 0) return static_cast<int64_t>(drmLastError.size());
    const size_t n = drmLastError.size() < outCap ? drmLastError.size() : outCap;
    memcpy(out, drmLastError.data(), n);
    return static_cast<int64_t>(n);
}
