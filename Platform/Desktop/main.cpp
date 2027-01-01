#include "Actions.h"
#include "App.h"
#include "Engine.h"
#include "MorphglassSDLHost.h"
#include "Morphglass/Menus/Menu/Menu.h"
#include <SDL3/SDL.h>
#include <SDL3/SDL_main.h>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <string_view>
#ifdef _WIN32
#include "TitleBar.h"
#include <windows.h>
#endif

namespace {

// MUSIC_SIZE=402x874 opens the window as large as a phone.
lightmorph::Size windowSize() {
    lightmorph::Size size{1244, 760};
    if (const char *text = std::getenv("MUSIC_SIZE")) {
        double width = 0;
        double height = 0;
        if (std::sscanf(text, "%lfx%lf", &width, &height) == 2 && width >= 320 && height >= 320) {
            size = {width, height};
        }
    }
    return size;
}

void dispatch(std::function<void()> work) {
    auto *moved = new std::function<void()>(std::move(work));
    const auto run = [](void *data) {
        const std::unique_ptr<std::function<void()>> held(static_cast<std::function<void()> *>(data));
        (*held)();
    };
    if (!SDL_RunOnMainThread(run, moved, false)) {
        delete moved;
    }
}

void pickAvatar() {
    static constexpr SDL_DialogFileFilter kinds[] = {{"JPEG, PNG", "jpg;jpeg;png"}};
    // On any thread.
    const auto picked = [](void *, const char *const *files, int) {
        if (files && files[0]) {
            dispatch([file = std::string(files[0])] { music::pickedPicture(file); });
        } else if (!files) {
            std::fprintf(stderr, "Surco cannot show the files: %s\n", SDL_GetError());
        }
    };
    SDL_ShowOpenFileDialog(picked, nullptr, SDL_GetKeyboardFocus(), kinds, 1, SDL_GetUserFolder(SDL_FOLDER_PICTURES), false);
}

void dispatchLocalPaths(const char *const *files) {
    if (!files) {
        std::fprintf(stderr, "Surco cannot show the files: %s\n", SDL_GetError());
        return;
    }
    std::vector<std::string> paths;
    for (size_t i = 0; files[i]; ++i) {
        paths.emplace_back(files[i]);
    }
    if (!paths.empty()) {
        dispatch([paths = std::move(paths)] { music::importLocal(paths); });
    }
}

void pickLocalFiles() {
    static constexpr SDL_DialogFileFilter kinds[] = {
        {"Audio, M3U, M3U8", "flac;mp3;m4a;mp4;aac;ogg;oga;opus;wav;aiff;aif;webm;mka;caf;m3u;m3u8"}
    };
    const auto picked = [](void *, const char *const *files, int) { dispatchLocalPaths(files); };
    SDL_ShowOpenFileDialog(picked, nullptr, SDL_GetKeyboardFocus(), kinds, 1, SDL_GetUserFolder(SDL_FOLDER_MUSIC), true);
}

void pickLocalFolder() {
    const auto picked = [](void *, const char *const *files, int) { dispatchLocalPaths(files); };
    SDL_ShowOpenFolderDialog(picked, nullptr, SDL_GetKeyboardFocus(), SDL_GetUserFolder(SDL_FOLDER_MUSIC), true);
}

void pickWidevineDevice() {
    static constexpr SDL_DialogFileFilter kinds[] = {{"Widevine Device", "wvd"}};
    const auto picked = [](void *, const char *const *files, int) {
        const std::string path = files && files[0] ? files[0] : "";
        dispatch([path] { music::pickedWidevine(path); });
    };
    SDL_ShowOpenFileDialog(picked, nullptr, SDL_GetKeyboardFocus(), kinds, 1, SDL_GetUserFolder(SDL_FOLDER_MUSIC), false);
}

// Another program, that stays when this one ends.
void open(const std::string &program) {
    const char *arguments[] = {program.c_str(), nullptr};
    const auto properties = SDL_CreateProperties();
    SDL_SetPointerProperty(properties, SDL_PROP_PROCESS_CREATE_ARGS_POINTER, arguments);
    SDL_SetBooleanProperty(properties, SDL_PROP_PROCESS_CREATE_BACKGROUND_BOOLEAN, true);
    if (SDL_Process *process = SDL_CreateProcessWithProperties(properties)) {
        SDL_DestroyProcess(process);
    } else {
        std::fprintf(stderr, "Surco cannot open again: %s\n", SDL_GetError());
    }
    SDL_DestroyProperties(properties);
}

} // namespace

// With the arguments, or Windows does not find it.
int main(int, char **) {
#ifdef _WIN32
    // Until it ends: with it, what installs and uninstalls Surco knows that it is open (Surco.iss).
    CreateMutexW(nullptr, FALSE, L"io.github.niiihuel.surco");
#endif
    morphglass::Menu::tabletSizeOnComputers = true;
    music::Engine::Options options;
    // MUSIC_DATA keeps the session somewhere else.
    if (const char *data = std::getenv("MUSIC_DATA")) {
        options.dataDirectory = data;
    } else if (char *path = SDL_GetPrefPath("Morphglass", "Music")) {
        options.dataDirectory = path;
        SDL_free(path);
    }
    // MUSIC_LANGUAGE=es, instead of the system's.
    if (const char *language = std::getenv("MUSIC_LANGUAGE")) {
        options.translation = language;
    } else if (SDL_Locale **locales = SDL_GetPreferredLocales(nullptr)) {
        options.translation = !locales[0] ? "" : locales[0]->country ? std::string(locales[0]->language) + "-" + locales[0]->country : locales[0]->language;
        SDL_free(locales);
    }
    options.dispatch = dispatch;
    options.pickAvatar = pickAvatar;
    options.pickLocalFiles = pickLocalFiles;
    options.pickLocalFolder = pickLocalFolder;
    options.pickWidevineDevice = pickWidevineDevice;
    music::shell().showPointer = [](bool shows) { shows ? SDL_ShowCursor() : SDL_HideCursor(); };
    std::weak_ptr<morphglass::SDLHost> shown;
    std::string next;
    options.restart = [&](const std::string &program) {
        next = program;
        if (const auto host = shown.lock()) {
            host->close();
        }
    };

    // The window first: what the engine says goes through SDL's loop.
    morphglass::SDLHost::Options window;
    window.title = "Surco";
    window.size = windowSize();
    // The buttons at the top touch neither the title bar nor the edge of the sidebar, which begins at 10.
    window.safeAreaInsets = {20, 0, 0, 0};
#ifdef _WIN32
    window.safeAreaInsets.top = music::titleBarHeight + 8;
#endif
    // MUSIC_CAMERA=126x37 has the hole of a phone's camera as large as that, and the space that it takes.
    if (const char *text = std::getenv("MUSIC_CAMERA")) {
        double width = 0;
        double height = 0;
        if (std::sscanf(text, "%lfx%lf", &width, &height) == 2 && width > 0 && height > 0) {
            window.safeAreaInsets = {height + 25, 0, 34, 0};
            music::shell().camera = lightmorph::Rect{(window.size.width - width) / 2, 14, width, height};
        }
    }
    // MUSIC_TV=1 is what a television shows, where the arrows of the keyboard are those of its remote.
    window.isTelevision = std::getenv("MUSIC_TV") != nullptr;
    // MUSIC_APPEARANCE=light or dark, instead of the system's.
    if (const char *appearance = std::getenv("MUSIC_APPEARANCE")) {
        window.appearanceOverride = std::string_view(appearance) == "dark" ? morphglass::UserInterfaceStyle::Dark
                                                                           : morphglass::UserInterfaceStyle::Light;
    }
    std::string failure;
    const auto host = morphglass::SDLHost::create(window, [&] {
#ifdef _WIN32
        // The only one, which does not show yet.
        if (SDL_Window **windows = SDL_GetWindows(nullptr)) {
            music::extendIntoTitleBar(windows[0]);
            SDL_free(windows);
        }
#endif
        failure = music::Engine::shared().start(options);
        return failure.empty() ? music::makeApp() : std::make_shared<morphglass::ViewController>();
    });
    if (!host || !failure.empty()) {
        const auto why = "Surco cannot start: " + (failure.empty() ? SDL_GetError() : failure);
        std::fprintf(stderr, "%s\n", why.c_str());
#ifdef _WIN32
        // Nobody sees what it writes there.
        SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, "Surco", why.c_str(), nullptr);
#endif
        return 1;
    }
    shown = host;
#ifdef _WIN32
    music::addTitleBarButtons(*host);
#endif
    host->run();
    music::Engine::shared().stop();
    if (!next.empty()) {
        open(next);
    }
    // In Windows this is not `main`, which would return it by itself.
    return 0;
}
