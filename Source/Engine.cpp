#include "Engine.h"
#include "Actions.h"
#include "Words.h"
#include <algorithm>
#include <array>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string_view>

namespace music {
namespace {
// Of the covers that are kept decoded: about 180 small ones. Those in sight are kept by their views as well.
constexpr size_t mostImageBytes = 64 << 20;

size_t bytesOf(const morphglass::Image &image) {
    return size_t(image.pixelSize().width * image.pixelSize().height) * 4;
}
constexpr size_t mostSearches = 30;

Page copy(const MusicPage &page) {
    Page result{tr(std::string(page.error)), page.title, page.subtitle, tr(std::string(page.detail)), page.description, page.cover, {}, page.saved};
    for (size_t i = 0; i < page.count; ++i) {
        const auto &from = page.sections[i];
        Section section{tr(from.title), static_cast<Look>(from.look), {}};
        section.items.reserve(from.count);
        for (size_t j = 0; j < from.count; ++j) {
            const auto &item = from.items[j];
            section.items.push_back(
                {item.address,
                 item.name,
                 item.subtitle,
                 item.cover,
                 item.detail,
                 item.albumAddress,
                 item.artistAddress,
                 static_cast<MusicKind>(item.kind),
                 item.color,
                 item.milliseconds,
                 item.enabled,
                 item.favorite,
                 item.isExplicit,
                 item.offline,
                 item.externalFile}
            );
            // Those that the engine makes are named in English.
            constexpr std::string_view radio = " Radio";
            if (auto &made = section.items.back(); made.address.starts_with("radio:") && made.name.ends_with(radio)) {
                made.name = radioOf(made.name.substr(0, made.name.size() - radio.size()));
                made.subtitle = tr(made.subtitle);
            } else if (made.address.starts_with("local:playlist:")) {
                made.subtitle = tr(made.subtitle);
            }
        }
        result.sections.push_back(std::move(section));
    }
    return result;
}

State copy(const MusicState &state) {
    return {
        state.address,      state.title,         state.artist,  state.cover,    tr(std::string(state.error)),
        state.position,     state.duration,      state.queue,   state.album,
        state.albumAddress, state.artistAddress, state.volume,  state.playing,  state.buffering,
        state.shuffle,      state.repeat,        state.autoplay, state.favorite, state.library,
        state.update,       state.avatar,        state.service, state.downloads, state.canDownload, state.format,
        static_cast<MusicQuality>(state.quality)
    };
}
} // namespace

// How the engine calls a file of the user in place of a format.
static constexpr const char *localFile = "Local File";

Item State::song() const {
    Item item;
    item.address = address;
    item.name = title;
    item.subtitle = artist;
    item.cover = cover;
    item.detail = album;
    item.albumAddress = albumAddress;
    item.artistAddress = artistAddress;
    item.kind = MusicKindTrack;
    item.milliseconds = duration;
    item.favorite = favorite;
    item.offline = isLocal(address);
    return item;
}

std::string State::heading() const {
    return address.empty() ? tr("Not Playing") : title;
}

std::string State::byline() const {
    if (format != localFile) {
        return artist;
    }
    return artist.empty() ? tr(format) : artist + " · " + tr(format);
}

std::string State::streamFormat() const {
    return format == localFile ? std::string() : format;
}

Engine &Engine::shared() {
    static Engine engine;
    return engine;
}

std::string Engine::start(Options options) {
    options_ = std::move(options);
    // What can not be made is told by the engine, which keeps the session in it.
    std::error_code ignored;
    std::filesystem::create_directories(options_.dataDirectory, ignored);
    setLanguage(options_.translation);
    readSearches();
    readSettings();
    MusicConfiguration configuration{};
    configuration.dataDirectory = options_.dataDirectory.c_str();
    configuration.language = catalogLanguage();
    configuration.translation = options_.translation.c_str();
    configuration.context = this;
    configuration.page = [](void *context, uint64_t request, const MusicPage *page) {
        const auto self = static_cast<Engine *>(context);
        self->options_.dispatch([self, request, page = copy(*page)]() mutable {
            if (auto found = self->pages_.extract(request)) {
                found.mapped()(std::move(page));
            }
        });
    };
    configuration.picture = [](void *context, uint64_t request, const uint8_t *bytes, size_t length) {
        const auto self = static_cast<Engine *>(context);
        // Decoded here, on the thread of the engine.
        const auto image = length ? morphglass::Image::fromData({bytes, length}) : nullptr;
        self->options_.dispatch([self, request, image] {
            const auto url = self->pictures_.extract(request);
            auto waiting = url ? self->waiting_.extract(url.mapped()) : decltype(self->waiting_.extract("")){};
            if (!waiting) {
                return;
            }
            if (image) {
                self->keep(url.mapped(), image);
            }
            for (const auto &completion : waiting.mapped()) {
                completion(image);
            }
        });
    };
    configuration.done = [](void *context, uint64_t request, const char *error, const char *answer) {
        const auto self = static_cast<Engine *>(context);
        self->options_.dispatch([self, request, error = tr(std::string(error)), answer = std::string(answer)] {
            if (const auto found = self->done_.extract(request)) {
                found.mapped()(error, answer);
            }
        });
    };
    configuration.state = [](void *context, const MusicState *state) {
        const auto self = static_cast<Engine *>(context);
        self->options_.dispatch([self, state = copy(*state)]() mutable { self->take(std::move(state)); });
    };
    configuration.open = options_.open;
    configuration.run = options_.run;
    // Called before musicOpen returns.
    static std::string reason;
    reason.clear();
    music_ = musicOpen(&configuration, [](void *, const char *text) { reason = text; });
    if (music_ && !settings_.autoplay) {
        // Which begins on.
        musicPerform(music_, 0, MusicActionAutoplay, 0, "");
    }
    return reason;
}

void Engine::stop() {
    if (const auto music = std::exchange(music_, nullptr)) {
        musicClose(music);
    }
}

void Engine::page(const std::string &address, std::function<void(Page)> completion) {
    pages_[++requests_] = std::move(completion);
    musicPage(music_, requests_, address.c_str());
}

void Engine::picture(
    const std::string &url, std::function<void(std::shared_ptr<const morphglass::Image>)> completion
) {
    if (const auto found = imagePlaces_.find(url); found != imagePlaces_.end()) {
        images_.splice(images_.begin(), images_, found->second);
        // It may ask for others, which can take this one away.
        const auto image = found->second->second;
        completion(image);
        return;
    }
    auto &waiting = waiting_[url];
    waiting.push_back(std::move(completion));
    if (waiting.size() == 1) {
        pictures_[++requests_] = url;
        musicPicture(music_, requests_, url.c_str());
    }
}

void Engine::keep(const std::string &url, std::shared_ptr<const morphglass::Image> image) {
    imageBytes_ += bytesOf(*image);
    images_.emplace_front(url, std::move(image));
    imagePlaces_[url] = images_.begin();
    while (imageBytes_ > mostImageBytes && images_.size() > 1) {
        imageBytes_ -= bytesOf(*images_.back().second);
        imagePlaces_.erase(images_.back().first);
        images_.pop_back();
    }
}

void Engine::play(const std::string &address, const std::string &song, bool shuffled) {
    musicPlay(music_, address.c_str(), song.c_str(), shuffled);
}

void Engine::perform(MusicAction action, double number, const std::string &text) {
    if (action == MusicActionAutoplay) {
        // Wherever it was changed.
        auto settings = settings_;
        settings.autoplay = number != 0;
        setSettings(settings);
    }
    musicPerform(music_, 0, action, number, text.c_str());
}

void Engine::perform(MusicAction action, double number, const std::string &text, Done done) {
    done_[++requests_] = std::move(done);
    musicPerform(music_, requests_, action, number, text.c_str());
}

void Engine::signIn(const std::string &login) {
    if (login.empty() && options_.signIn) {
        char url[2048]{};
        if (music_) {
            musicLoginUrl(music_, url, sizeof(url));
        }
        options_.signIn(state_.service, url);
        return;
    }
    signingIn_(login);
}

std::string Engine::named(const char *english) const {
    return trFor(state_.service, english);
}

bool Engine::isFavorite(const Item &song) const {
    if (const auto changed = favorites_.find(song.address); changed != favorites_.end()) {
        return changed->second;
    }
    return song.address == state_.address ? state_.favorite : song.favorite;
}

void Engine::setFavorite(const Item &song, bool favorite, Done done) {
    favorites_[song.address] = favorite;
    notify();
    perform(
        MusicActionFavorite, favorite, song.address,
        [this, address = song.address, favorite, done = std::move(done)](const std::string &error, const auto &answer) {
            if (!error.empty()) {
                favorites_[address] = !favorite;
                notify();
            }
            if (done) {
                done(error, answer);
            }
        }
    );
}

bool Engine::isOwn(const std::string &playlist) const {
    return std::ranges::any_of(playlists_, [&](const Item &item) { return item.enabled && item.address == playlist; });
}

Engine::Download Engine::downloadOf(const std::string &song) const {
    const auto found = downloads_.find(song);
    return found == downloads_.end() ? Download::None : found->second;
}

float Engine::downloadProgress(const std::string &song) const {
    return music_ ? musicDownloadProgress(music_, song.c_str()) : -1;
}

void Engine::readDownloads() {
    // The first state can come before musicOpen returns.
    if (!music_) {
        return;
    }
    page("downloads", [this, service = state_.service, version = state_.downloads](const Page &page) {
        if (service != state_.service || version != state_.downloads) {
            return;
        }
        downloads_.clear();
        for (const auto &section : page.sections) {
            for (const auto &song : section.items) {
                // Those on their way cannot play yet.
                downloads_[song.address] = song.enabled ? Download::Here : Download::Coming;
            }
        }
        changed("downloads");
    });
}

void Engine::setPlaylists(std::vector<Item> playlists) {
    playlists_ = std::move(playlists);
    notify();
}

void Engine::changed(const std::string &address, bool gone) {
    change_ = {change_.count + 1, address, gone};
    notify();
}

// MARK: Searches

// One in each line, with a tab between its parts.
static constexpr std::array searchParts{&Item::address, &Item::name,         &Item::subtitle,     &Item::cover,
                                        &Item::detail,  &Item::albumAddress, &Item::artistAddress};

// Its address says nothing to the service that was chosen.
static bool isOfTheOther(const Item &item) {
    if (!isCatalog(item.address)) {
        return false;
    }
    const auto &service = Engine::shared().state().service;
    return !item.address.starts_with(servicePrefix(service));
}

std::vector<Item> Engine::searches() const {
    auto own = searches_;
    std::erase_if(own, isOfTheOther);
    return own;
}

void Engine::rememberSearch(const Item &item) {
    std::erase_if(searches_, [&](const Item &other) { return other.address == item.address; });
    searches_.insert(searches_.begin(), item);
    searches_.resize(std::min(searches_.size(), mostSearches));
    writeSearches();
    notify();
}

void Engine::forgetSearches() {
    std::erase_if(searches_, [](const Item &item) { return !isOfTheOther(item); });
    writeSearches();
    notify();
}

void Engine::readSearches() {
    searches_.clear();
    std::ifstream file(std::filesystem::path(options_.dataDirectory) / "searches.txt");
    for (std::string line; std::getline(file, line) && searches_.size() < mostSearches;) {
        std::istringstream parts(line);
        Item item;
        int kind = -1;
        parts >> kind;
        parts.ignore();
        for (const auto part : searchParts) {
            std::getline(parts, item.*part, '\t');
        }
        item.isExplicit = parts.get() == '1';
        // Nor what is not known.
        if (kind >= MusicKindTrack && kind <= MusicKindPlaylist && (isCatalog(item.address) || isLocal(item.address))) {
            item.kind = static_cast<MusicKind>(kind);
            searches_.push_back(std::move(item));
        }
    }
}

void Engine::writeSearches() const {
    // Losing them is not worth telling.
    std::ofstream file(std::filesystem::path(options_.dataDirectory) / "searches.txt", std::ios::trunc);
    for (const auto &item : searches_) {
        file << int(item.kind);
        for (const auto part : searchParts) {
            auto text = item.*part;
            std::ranges::replace_if(text, [](char c) { return c == '\t' || c == '\n' || c == '\r'; }, ' ');
            file << '\t' << text;
        }
        file << '\t' << item.isExplicit << '\n';
    }
}

// MARK: Settings

// A name and a number in each line.
void Engine::readSettings() {
    settings_ = {};
    std::ifstream file(std::filesystem::path(options_.dataDirectory) / "settings.txt");
    int number = 0;
    for (std::string name; file >> name >> number;) {
        if (name == "appearance" && number >= 0 && number <= int(morphglass::UserInterfaceStyle::Dark)) {
            settings_.appearance = static_cast<morphglass::UserInterfaceStyle>(number);
        } else if (name == "autoplay") {
            settings_.autoplay = number != 0;
        } else if (name == "updates") {
            settings_.checksForUpdates = number != 0;
        } else if (name == "albums") {
            settings_.tellsAlbums = number != 0;
        } else if (name == "translation") {
            settings_.translatesLyrics = number != 0;
        } else if (name == "videos") {
            settings_.showsVideos = number != 0;
        } else if (name == "welcomed") {
            settings_.welcomed = number != 0;
        }
    }
}

void Engine::setSettings(const Settings &settings) {
    settings_ = settings;
    std::ofstream file(std::filesystem::path(options_.dataDirectory) / "settings.txt", std::ios::trunc);
    file << "appearance " << int(settings.appearance) << "\nautoplay " << settings.autoplay << "\nupdates "
         << settings.checksForUpdates << "\nalbums " << settings.tellsAlbums << "\ntranslation " << settings.translatesLyrics
         << "\nvideos " << settings.showsVideos << "\nwelcomed " << settings.welcomed << '\n';
    if (options_.appearance) {
        options_.appearance(settings.appearance);
    }
    notify();
}

void Engine::said(int64_t page, const char *text) {
    if (music_) {
        musicSaid(music_, page, text);
    }
}

uint64_t Engine::position() const {
    if (!state_.playing || state_.buffering) {
        return state_.position;
    }
    const auto since = std::chrono::steady_clock::now() - stateTime_;
    const auto position =
        state_.position + uint64_t(std::chrono::duration_cast<std::chrono::milliseconds>(since).count());
    return state_.duration ? std::min(position, state_.duration) : position;
}

void Engine::observe(const std::shared_ptr<void> &owner, std::function<void()> changed) {
    observers_.emplace_back(owner, std::move(changed));
}

void Engine::take(State state) {
    if (state.library != state_.library || state.service != state_.service) {
        favorites_.clear();
    } else if (state.address == state_.address && state.favorite != state_.favorite) {
        favorites_[state.address] = state.favorite;
    }
    const bool account = state.service != state_.service || state.library != state_.library;
    if (account) {
        downloads_.clear();
    }
    const bool others = state.downloads != state_.downloads || account;
    // Position interpolates from stateTime_; resetting it when position did not change makes position jump back.
    const bool positionMoved = state.position != state_.position || state.playing != state_.playing ||
                               state.buffering != state_.buffering || state.address != state_.address;
    state_ = std::move(state);
    if (positionMoved) {
        stateTime_ = std::chrono::steady_clock::now();
    }
    if (others) {
        readDownloads();
    }
    notify();
}

void Engine::notify() {
    std::erase_if(observers_, [](const auto &observer) { return observer.first.expired(); });
    // One of them may add another.
    const auto observers = observers_;
    for (const auto &[owner, changed] : observers) {
        if (const auto alive = owner.lock()) {
            changed();
        }
    }
}

} // namespace music
