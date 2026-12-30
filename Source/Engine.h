#pragma once

#include "Morphglass/Images/Image.h"
#include "Morphglass/Traits/TraitCollection.h"
#include "MusicEngine.h"
#include <chrono>
#include <functional>
#include <list>
#include <memory>
#include <string>
#include <unordered_map>
#include <vector>

namespace music {

// The engine's, and those that only the interface makes.
enum class Look { Shelf, Songs, Grid, Categories, Mixed, Queries, Feature, Links, Header, Add, Suggested };

struct Item {
    std::string address;
    std::string name;
    std::string subtitle;
    // Of a link, the name of its symbol.
    std::string cover;
    // Of a song, the name of its album, and the addresses of its album and its artist.
    std::string detail;
    std::string albumAddress;
    std::string artistAddress;
    MusicKind kind = MusicKindOther;
    uint32_t color = 0;
    uint64_t milliseconds = 0;
    bool enabled = true;
    bool favorite = false;
    bool isExplicit = false;
    bool offline = false;
    bool externalFile = false;
    // A collection page with songs from the listener's imported files.
    bool hasLocalSongs = false;

    bool isSong() const {
        return kind == MusicKindTrack;
    }
};

// Whether an address is of one of the services, and not of a page that only this app has.
inline bool isCatalog(const std::string &address) {
    return address.starts_with("deezer:") || address.starts_with("spotify:") || address.starts_with("apple-music:") ||
           address.starts_with("tidal:") || address.starts_with("qobuz:");
}

// The URI scheme prefix ("deezer:", "tidal:"…) of the service with this display name.
inline std::string servicePrefix(const std::string &service) {
    if (service == "Spotify") return "spotify:";
    if (service == "Apple Music") return "apple-music:";
    if (service == "Tidal") return "tidal:";
    if (service == "Qobuz") return "qobuz:";
    return "deezer:";
}

// Whether an address belongs to the offline local music library.
inline bool isLocal(const std::string &address) {
    return address.starts_with("local:");
}

// Whether it is one of Deezer's radios, which are others each time: there is nothing to keep or to share.
inline bool isPassing(const std::string &address) {
    return address.starts_with("deezer:flow:") || address.starts_with("deezer:mix:");
}

struct Section {
    std::string title;
    Look look = Look::Shelf;
    std::vector<Item> items;
};

struct Page {
    std::string error;
    std::string title;
    std::string subtitle;
    std::string detail;
    std::string description;
    std::string cover;
    std::vector<Section> sections;
    bool saved = false;
};

struct State {
    // Empty while nothing plays.
    std::string address;
    std::string title;
    std::string artist;
    std::string cover;
    std::string error;
    uint64_t position = 0;
    uint64_t duration = 0;
    // Changes with what follows.
    uint64_t queue = 0;
    std::string album;
    std::string albumAddress;
    std::string artistAddress;
    double volume = 1;
    bool playing = false;
    bool buffering = false;
    bool shuffle = false;
    bool repeat = false;
    bool autoplay = false;
    bool favorite = false;
    // Whether there is a library: somebody signed in.
    bool library = false;
    // How much of the version that is downloading is here, from 0 to 1.
    double update = 0;
    // The picture of whoever signed in. Empty without one.
    std::string avatar;
    // Whose music it is, "Deezer" or "Spotify".
    std::string service = "Deezer";
    // Changes with what the page downloads has.
    uint64_t downloads = 0;
    bool canDownload = false;
    std::string format;
    MusicQuality quality = MusicQualityHigh;

    bool isSpotify() const {
        return service == "Spotify";
    }

    bool isAppleMusic() const {
        return service == "Apple Music";
    }

    bool isTidal() const {
        return service == "Tidal";
    }

    bool isQobuz() const {
        return service == "Qobuz";
    }

    // What plays, as a page would have it.
    Item song() const;
    // The song title or the label for an empty player.
    std::string heading() const;
    // Its artist, and whether it is one's own file.
    std::string byline() const;
    // The quality that came, such as "MP3 320 kbps". Empty for one's own file, and until it is known.
    std::string streamFormat() const;
};

// What was chosen for the app. It outlives it.
struct Settings {
    // Unspecified is the system's.
    morphglass::UserInterfaceStyle appearance = morphglass::UserInterfaceStyle::Unspecified;
    bool autoplay = true;
    bool checksForUpdates = true;
    // Whether it says when the artists of the library have a new album.
    bool tellsAlbums = true;
    bool translatesLyrics = false;
    // Behind a song and an artist, or only their pictures.
    bool showsVideos = true;
    // Whether the first screens were seen.
    bool welcomed = false;
};

// The Rust engine on the thread of the interface, which every function here belongs to.
class Engine {
    public:
    struct Options {
        std::string dataDirectory;
        // The language of the system, such as "es-AR", which the app speaks if it can and lyrics are translated to.
        std::string translation;
        // Runs it later on the thread of the interface. Called from any thread.
        std::function<void(std::function<void()>)> dispatch;
        // The web view of a phone where the songs play. Without it the engine opens a Chromium.
        void (*open)(void *context, const MusicSite *site) = nullptr;
        void (*run)(void *context, const char *code) = nullptr;
        // Shows the login page of a service (service name and web login URL with PKCE where needed). Without it the engine opens a browser.
        std::function<void(const std::string &service, const std::string &url)> signIn;
        // Lets the user choose a picture for the account, whose file goes to `pickedPicture` of the actions.
        std::function<void()> pickAvatar;
        // Lets the user choose audio files or folders to import into the offline local library.
        std::function<void()> pickLocalFiles;
        std::function<void()> pickLocalFolder;
        // Lets the user choose a Widevine device (.wvd) file for offline downloads.
        std::function<void()> pickWidevineDevice;
        // Hears what somebody says, which goes to `heard`. Only a television shows a button for it.
        std::function<void()> listen;
        // Shows where it can sound, as the system does. False when it cannot: then the app shows its own.
        std::function<bool()> routes;
        // The full-screen player came or went. A phone can have it over its lock screen.
        std::function<void(bool shown)> playerShown;
        // Offers a link to the other apps, as the system does. Not every one has a way.
        std::function<void(const std::string &title, const std::string &url)> share;
        // Closes the app and opens what is there, a later version of it. Android installs it, and only closes. An
        // iPhone has none: its store does that.
        std::function<void(const std::string &program)> restart;
        // For what the system draws around the app, such as the title of its window.
        std::function<void(morphglass::UserInterfaceStyle style)> appearance;
    };

    static Engine &shared();

    // Why it did not start, or nothing.
    std::string start(Options options);
    void stop();

    void page(const std::string &address, std::function<void(Page)> completion);
    // Null when it failed.
    void picture(const std::string &url, std::function<void(std::shared_ptr<const morphglass::Image>)> completion);
    // Plays an address from one of its songs, or from the first one.
    void play(const std::string &address, const std::string &song = {}, bool shuffled = false);
    void perform(MusicAction action, double number = 0, const std::string &text = {});
    // Gets why it was not done, or nothing, and what it made.
    using Done = std::function<void(const std::string &error, const std::string &answer)>;
    void perform(MusicAction action, double number, const std::string &text, Done done);
    // With the login of the service's page, or without it where that page is still to show.
    void signIn(const std::string &login = {});
    // Shows that somebody is signing in, with the login or, without it, in a window of the browser.
    void setSigningIn(std::function<void(const std::string &login)> handler) {
        signingIn_ = std::move(handler);
    }
    void pickAvatar() {
        options_.pickAvatar();
    }
    bool canPickLocalFiles() const {
        return bool(options_.pickLocalFiles);
    }
    bool canPickLocalFolder() const {
        return bool(options_.pickLocalFolder);
    }
    void pickLocalFiles() {
        if (options_.pickLocalFiles) {
            options_.pickLocalFiles();
        }
    }
    void pickLocalFolder() {
        if (options_.pickLocalFolder) {
            options_.pickLocalFolder();
        }
    }
    bool canPickWidevineDevice() const {
        return bool(options_.pickWidevineDevice);
    }
    void pickWidevineDevice() {
        if (options_.pickWidevineDevice) {
            options_.pickWidevineDevice();
        }
    }
    bool canListen() const {
        return bool(options_.listen);
    }
    void listen(std::function<void(const std::string &text)> then) {
        listening_ = std::move(then);
        options_.listen();
    }
    void heard(const std::string &text) {
        if (const auto then = std::exchange(listening_, nullptr)) {
            then(text);
        }
    }
    bool showRoutes() const {
        return options_.routes && options_.routes();
    }
    const std::function<void(const std::string &title, const std::string &url)> &systemShare() const {
        return options_.share;
    }
    const std::string &dataDirectory() const {
        return options_.dataDirectory;
    }
    bool canRestart() const {
        return bool(options_.restart);
    }
    void restart(const std::string &program) {
        options_.restart(program);
    }
    void setPlayerShown(bool shown) {
        isPlayerShown_ = shown;
        if (options_.playerShown) {
            options_.playerShown(shown);
        }
        notify();
    }
    // Then nobody sees the page below it.
    bool isPlayerShown() const {
        return isPlayerShown_;
    }

    // What the app says, with the service that was chosen where the text names Deezer.
    std::string named(const char *english) const;

    bool isFavorite(const Item &song) const;
    // It shows at once, and goes back if it was not done.
    void setFavorite(const Item &song, bool favorite, Done done = {});

    // The playlists of the library, and those that songs can be added to, which are enabled.
    const std::vector<Item> &playlists() const {
        return playlists_;
    }
    void setPlaylists(std::vector<Item> playlists);
    bool isOwn(const std::string &playlist) const;
    // A song on the disk, or on its way there.
    enum class Download { None, Coming, Here };
    Download downloadOf(const std::string &song) const;
    // How far a song on its way is, from 0 to 1. Negative when it is not downloading.
    float downloadProgress(const std::string &song) const;
    // Something of the library is not as it was read. What is gone has no page any more.
    struct Change {
        unsigned count = 0;
        std::string address;
        bool gone = false;
    };
    const Change &change() const {
        return change_;
    }
    void changed(const std::string &address, bool gone = false);

    // What was opened from a search in the service that was chosen, the last first. It outlives the app.
    std::vector<Item> searches() const;
    void rememberSearch(const Item &item);
    void forgetSearches();

    const Settings &settings() const {
        return settings_;
    }
    void setSettings(const Settings &settings);
    // Those that observe look again.
    void notify();

    // From any thread: what musicSaid says.
    void said(int64_t page, const char *text);

    const State &state() const {
        return state_;
    }
    // In milliseconds, now.
    uint64_t position() const;
    // Calls `changed` with each new state while `owner` lives.
    void observe(const std::shared_ptr<void> &owner, std::function<void()> changed);

    private:
    Engine() = default;
    void take(State state);
    void keep(const std::string &url, std::shared_ptr<const morphglass::Image> image);
    void readSearches();
    void readDownloads();
    void writeSearches() const;
    void readSettings();

    Options options_;
    Music *music_ = nullptr;
    State state_;
    std::chrono::steady_clock::time_point stateTime_;
    uint64_t requests_ = 0;
    // Those changed here, which the pages that were read before do not know.
    std::unordered_map<std::string, bool> favorites_;
    std::unordered_map<std::string, Download> downloads_;
    std::vector<Item> playlists_;
    Change change_;
    std::function<void(const std::string &)> signingIn_;
    std::function<void(const std::string &)> listening_;
    std::unordered_map<uint64_t, Done> done_;
    std::vector<Item> searches_;
    Settings settings_;
    std::unordered_map<uint64_t, std::function<void(Page)>> pages_;
    std::unordered_map<uint64_t, std::string> pictures_;
    std::unordered_map<std::string, std::vector<std::function<void(std::shared_ptr<const morphglass::Image>)>>>
        waiting_;
    // The covers used last go first.
    std::list<std::pair<std::string, std::shared_ptr<const morphglass::Image>>> images_;
    std::unordered_map<std::string, decltype(images_)::iterator> imagePlaces_;
    size_t imageBytes_ = 0;
    std::vector<std::pair<std::weak_ptr<void>, std::function<void()>>> observers_;
    bool isPlayerShown_ = false;
};

} // namespace music
