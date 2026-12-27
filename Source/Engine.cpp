#include "Engine.h"
#include <algorithm>
#include <array>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace music {
namespace {
// shortcut: all of them go when there are more, instead of the oldest; count bytes if covers flash.
constexpr size_t mostImages = 400;
constexpr size_t mostSearches = 30;

Page copy(const MusicPage &page) {
    Page result{page.error, page.title, page.subtitle, page.detail, page.cover, {}, page.saved};
    for (size_t i = 0; i < page.count; ++i) {
        const auto &from = page.sections[i];
        Section section{from.title, static_cast<Look>(from.look), {}};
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
                 item.favorite}
            );
        }
        result.sections.push_back(std::move(section));
    }
    return result;
}

State copy(const MusicState &state) {
    return {
        state.address,      state.title,         state.artist,  state.cover,    state.error,
        state.device,       state.position,      state.duration, state.queue,   state.album,
        state.albumAddress, state.artistAddress, state.volume,  state.playing,  state.buffering,
        state.shuffle,      state.repeat,        state.autoplay, state.favorite, state.signedIn,
        state.plays
    };
}
} // namespace

Item State::song() const {
    Item item;
    item.address = address;
    item.name = title;
    item.subtitle = artist;
    item.cover = cover;
    item.detail = album;
    item.albumAddress = albumAddress;
    item.artistAddress = artistAddress;
    item.kind = address.find(":episode:") == std::string::npos ? MusicKindTrack : MusicKindEpisode;
    item.milliseconds = duration;
    item.favorite = favorite;
    return item;
}

Engine &Engine::shared() {
    static Engine engine;
    return engine;
}

std::string Engine::start(Options options) {
    options_ = std::move(options);
    readSearches();
    MusicConfiguration configuration{};
    configuration.dataDirectory = options_.dataDirectory.c_str();
    configuration.deviceName = options_.deviceName.c_str();
    configuration.language = options_.language.c_str();
    configuration.timeZone = options_.timeZone.c_str();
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
        self->options_.dispatch([self, request, data = std::vector<uint8_t>(bytes, bytes + length)] {
            const auto url = self->pictures_.extract(request);
            auto waiting = url ? self->waiting_.extract(url.mapped()) : decltype(self->waiting_.extract("")){};
            if (!waiting) {
                return;
            }
            // shortcut: decodes on the thread of the interface; move it if scrolling drops frames.
            const auto image = data.empty() ? nullptr : morphglass::Image::fromData(data);
            if (image) {
                if (self->images_.size() >= mostImages) {
                    self->images_.clear();
                }
                self->images_[url.mapped()] = image;
            }
            for (const auto &completion : waiting.mapped()) {
                completion(image);
            }
        });
    };
    configuration.state = [](void *context, const MusicState *state) {
        const auto self = static_cast<Engine *>(context);
        self->options_.dispatch([self, state = copy(*state)]() mutable { self->take(std::move(state)); });
    };
    configuration.load = options_.load;
    configuration.order = options_.order;
    // Called before musicOpen returns.
    static std::string reason;
    reason.clear();
    music_ = musicOpen(&configuration, [](void *, const char *text) { reason = text; });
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
    if (const auto found = images_.find(url); found != images_.end()) {
        completion(found->second);
        return;
    }
    auto &waiting = waiting_[url];
    waiting.push_back(std::move(completion));
    if (waiting.size() == 1) {
        pictures_[++requests_] = url;
        musicPicture(music_, requests_, url.c_str());
    }
}

void Engine::play(const std::string &address, const std::string &song, bool shuffled) {
    musicPlay(music_, address.c_str(), song.c_str(), shuffled);
}

void Engine::perform(MusicAction action, double number, const std::string &text) {
    musicPerform(music_, action, number, text.c_str());
}

void Engine::signIn() {
    options_.signIn ? options_.signIn() : perform(MusicActionSignIn);
}

bool Engine::isFavorite(const Item &song) const {
    if (song.address == state_.address) {
        return state_.favorite;
    }
    const auto changed = favorites_.find(song.address);
    return changed == favorites_.end() ? song.favorite : changed->second;
}

void Engine::setFavorite(const Item &song, bool favorite) {
    favorites_[song.address] = favorite;
    perform(MusicActionFavorite, favorite, song.address);
}

// MARK: Searches

// One in each line, with a tab between its parts.
static constexpr std::array searchParts{&Item::address, &Item::name,         &Item::subtitle,     &Item::cover,
                                        &Item::detail,  &Item::albumAddress, &Item::artistAddress};

void Engine::rememberSearch(const Item &item) {
    std::erase_if(searches_, [&](const Item &other) { return other.address == item.address; });
    searches_.insert(searches_.begin(), item);
    searches_.resize(std::min(searches_.size(), mostSearches));
    writeSearches();
}

void Engine::forgetSearches() {
    searches_.clear();
    writeSearches();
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
        if (kind >= MusicKindTrack && kind <= MusicKindShow && !item.address.empty()) {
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
        file << '\n';
    }
}

void Engine::heard(int64_t song, int32_t what, int64_t number, const char *text) {
    if (music_) {
        musicHeard(music_, song, what, number, text);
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
    if (state.signedIn != state_.signedIn || (!state.error.empty() && state.error != state_.error)) {
        // Another account, or one of them may not have been done.
        favorites_.clear();
    }
    state_ = std::move(state);
    stateTime_ = std::chrono::steady_clock::now();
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
