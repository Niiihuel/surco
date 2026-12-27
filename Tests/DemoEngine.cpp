// MusicEngine.h without Rust, a network or an account: made-up songs that play in silence. For trying the
// interface, and what it does with each state.
#include "MusicEngine.h"
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <fstream>
#include <iterator>
#include <sstream>
#include <string>
#include <vector>

namespace {
using Clock = std::chrono::steady_clock;

struct Song {
    std::string address;
    std::string name;
    std::string artist;
    std::string cover;
    uint64_t length;
};

const char *const names[] = {
    "Good Kisses", "Slow Tide", "Paper Lanterns", "The Red Apple", "Northern Line", "Afterglow",
    "A Very Long Name for a Song That Does Not Fit in One Line", "Glasshouse", "Sundial", "Ámbar", "雨の街", "Encore",
};
const char *const artists[] = {"Mira Vale", "The Harbours", "Ola & June", "Kestrel"};

const std::vector<Song> &songs() {
    static const auto result = [] {
        std::vector<Song> list;
        for (size_t i = 0; i < std::size(names); ++i) {
            list.push_back(
                {"demo:track:" + std::to_string(i), names[i], artists[i % 4], "demo:cover:" + std::to_string(i),
                 150'000 + i * 7'000}
            );
        }
        return list;
    }();
    return result;
}
} // namespace

struct Music {
    MusicConfiguration configuration{};
    std::string data;
    size_t now = SIZE_MAX;
    std::vector<size_t> next;
    bool playing = false;
    bool shuffle = false;
    bool repeat = false;
    bool autoplay = true;
    bool favorite = false;
    bool signedIn = true;
    float volume = 0.6f;
    uint64_t position = 0;
    Clock::time_point since = Clock::now();
    std::string error;

    uint64_t at() const {
        const auto passed = std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now() - since).count();
        return position + (playing ? uint64_t(passed) : 0);
    }

    void set(uint64_t milliseconds, bool plays) {
        position = milliseconds;
        since = Clock::now();
        playing = plays;
    }

    void start(size_t index) {
        now = index % songs().size();
        next.clear();
        for (size_t i = 1; i < 9; ++i) {
            next.push_back((now + i) % songs().size());
        }
        favorite = false;
        set(0, true);
        sound();
        publish();
    }

    // Silence for the player of a phone, so that its system shows the song.
    void sound() const {
        if (!configuration.load) {
            return;
        }
        const auto path = data + "/demo.wav";
        const uint32_t rate = 8000;
        const uint32_t length = rate * 160;
        std::ofstream file(path, std::ios::binary);
        const auto number = [&file](uint32_t value, int bytes) {
            for (; bytes > 0; --bytes, value >>= 8) {
                file.put(char(value));
            }
        };
        file << "RIFF";
        number(36 + length, 4);
        file << "WAVEfmt ";
        number(16, 4);
        number(1, 2);
        number(1, 2);
        number(rate, 4);
        number(rate, 4);
        number(1, 2);
        number(8, 2);
        file << "data";
        number(length, 4);
        file << std::string(length, char(128));
        file.close();
        const auto &song = songs()[now];
        const auto url = "file://" + path;
        const auto cover = "file://" + data + "/covers/" + std::to_string(now) + ".jpg";
        const MusicSong loaded{int64_t(now) + 1, false, true, 0, url.c_str(), "", "", "", song.name.c_str(),
                               song.artist.c_str(), "Paper Lanterns", cover.c_str()};
        configuration.load(configuration.context, &loaded);
    }

    void order(int32_t what, int64_t number) const {
        if (configuration.order) {
            configuration.order(configuration.context, what, number);
        }
    }

    uint64_t queue() const {
        uint64_t hash = 1;
        for (const size_t index : next) {
            hash = hash * 31 + index;
        }
        return hash;
    }

    void publish() {
        static const Song none{};
        const auto &song = now < songs().size() ? songs()[now] : none;
        const MusicState state{
            song.address.c_str(), song.name.c_str(), song.artist.c_str(), song.cover.c_str(), error.c_str(), "",
            at(), song.length, queue(), "Paper Lanterns", "spotify:album:2", "spotify:artist:0", volume, playing,
            false, shuffle, repeat, autoplay, favorite, signedIn, true,
        };
        configuration.state(configuration.context, &state);
    }
};

namespace {
// Keeps what the page points to.
struct Builder {
    std::deque<std::string> texts;
    std::deque<std::vector<MusicItem>> items;
    std::vector<MusicSection> sections;

    const char *keep(std::string text) {
        return texts.emplace_back(std::move(text)).c_str();
    }

    void add(const char *title, MusicLook look, MusicKind kind, const char *address, size_t first, size_t count) {
        auto &list = items.emplace_back();
        for (size_t i = first; i < first + count; ++i) {
            const auto &song = songs()[i % songs().size()];
            const bool plays = kind == MusicKindTrack;
            const bool artist = kind == MusicKindArtist;
            list.push_back(
                {plays ? song.address.c_str() : keep(address + std::to_string(i)),
                 artist ? artists[i % 4] : song.name.c_str(), artist ? "" : song.artist.c_str(), song.cover.c_str(),
                 plays ? "Paper Lanterns" : "", plays ? "spotify:album:2" : "", plays ? "spotify:artist:0" : "",
                 uint32_t(kind), uint32_t(0x2040a0 * (i + 3) & 0xffffff), song.length, i % 11 != 10, i == 1}
            );
        }
        sections.push_back({title, uint32_t(look), list.data(), list.size()});
    }
};

// A square of two colors with a disc, as a PNG that is not compressed.
std::vector<uint8_t> picture(size_t seed) {
    constexpr uint32_t side = 200;
    constexpr uint32_t row = side * 3 + 1;
    std::vector<uint8_t> png{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'};
    const auto put = [](std::vector<uint8_t> &to, uint32_t value) {
        for (int shift = 24; shift >= 0; shift -= 8) {
            to.push_back(uint8_t(value >> shift));
        }
    };
    const auto chunk = [&](const char *type, const std::vector<uint8_t> &data) {
        put(png, uint32_t(data.size()));
        std::vector<uint8_t> body(type, type + 4);
        body.insert(body.end(), data.begin(), data.end());
        uint32_t crc = ~0u;
        for (const uint8_t byte : body) {
            crc ^= byte;
            for (int i = 0; i < 8; ++i) {
                crc = crc >> 1 ^ (crc & 1 ? 0xedb88320u : 0);
            }
        }
        png.insert(png.end(), body.begin(), body.end());
        put(png, ~crc);
    };
    std::vector<uint8_t> header;
    put(header, side);
    put(header, side);
    header.insert(header.end(), {8, 2, 0, 0, 0});
    chunk("IHDR", header);
    const uint8_t from[] = {uint8_t(seed * 67 + 40), uint8_t(seed * 131 + 90), uint8_t(seed * 29 + 160)};
    const uint8_t to[] = {uint8_t(seed * 83 + 200), uint8_t(seed * 37 + 30), uint8_t(seed * 101 + 60)};
    std::vector<uint8_t> data{0x78, 1};
    uint32_t low = 1;
    uint32_t high = 0;
    for (uint32_t y = 0; y < side; ++y) {
        // A stored block for each row.
        data.insert(data.end(), {uint8_t(y + 1 == side), row & 0xff, row >> 8, uint8_t(~row), uint8_t(~row >> 8)});
        for (uint32_t i = 0; i < row; ++i) {
            const int x = int(i - 1) / 3 - 100;
            const int c = int(i - 1) % 3;
            const bool disc = x * x + (int(y) - 100) * (int(y) - 100) < 3600;
            const uint8_t value = i == 0 ? 0 : disc ? uint8_t(255 - from[c]) : uint8_t((from[c] * (side - y) + to[c] * y) / side);
            data.push_back(value);
            low = (low + value) % 65521;
            high = (high + low) % 65521;
        }
    }
    put(data, high << 16 | low);
    chunk("IDAT", data);
    chunk("IEND", {});
    return png;
}
} // namespace

extern "C" {
Music *musicOpen(const MusicConfiguration *configuration, void (*)(void *, const char *)) {
    auto *music = new Music;
    music->configuration = *configuration;
    music->data = configuration->dataDirectory;
    music->publish();
    return music;
}

void musicClose(Music *music) {
    delete music;
}

void musicPage(Music *music, uint64_t request, const char *text) {
    const std::string address = text;
    Builder page;
    const char *error = "";
    const char *title = "";
    const char *subtitle = "";
    const char *detail = "";
    const char *cover = "";
    if (address == "home") {
        page.add("Top Picks for You", MusicLookShelf, MusicKindPlaylist, "spotify:playlist:", 0, 6);
        page.add("Recently Played", MusicLookShelf, MusicKindAlbum, "spotify:album:", 4, 10);
        page.add("Artists", MusicLookShelf, MusicKindArtist, "spotify:artist:", 1, 4);
    } else if (address == "browse") {
        page.add("Browse Categories", MusicLookCategories, MusicKindCategory, "spotify:page:", 0, 16);
    } else if (address == "library:playlists") {
        page.add("", MusicLookGrid, MusicKindPlaylist, "spotify:playlist:", 2, 5);
    } else if (address == "library" || address == "library:albums" || address == "library:podcasts") {
        page.add(address == "library" ? "Recently Added" : "", MusicLookGrid, MusicKindAlbum, "spotify:album:", 0, 12);
    } else if (address == "library:artists") {
        page.add("", MusicLookGrid, MusicKindArtist, "spotify:artist:", 0, 4);
    } else if (address == "liked" || address == "recent") {
        page.add("", MusicLookSongs, MusicKindTrack, "", 0, songs().size());
    } else if (address == "queue") {
        for (const size_t index : music->next) {
            page.add("", MusicLookSongs, MusicKindTrack, "", index, 1);
        }
        // One section with all of them.
        if (!page.items.empty()) {
            std::vector<MusicItem> all;
            for (const auto &one : page.items) {
                all.push_back(one[0]);
            }
            page.items.emplace_back(std::move(all));
            page.sections = {{"", MusicLookSongs, page.items.back().data(), page.items.back().size()}};
        }
    } else if (address == "devices") {
        auto &list = page.items.emplace_back();
        list.push_back({"this", "This Device", "computer", "", "", "", "", MusicKindDevice, 0, 0, true, false});
        list.push_back({"phone", "Phone", "smartphone", "", "", "", "", MusicKindDevice, 0, 0, false, false});
        list.push_back({"kitchen", "Kitchen", "speaker", "", "", "", "", MusicKindDevice, 0, 0, false, false});
        page.sections.push_back({"", MusicLookSongs, list.data(), list.size()});
    } else if (address == "lyrics:demo:track:1") {
        error = "Not found";
    } else if (address.starts_with("lyrics:")) {
        auto &list = page.items.emplace_back();
        const std::string lines[] = {
            "", "We left the porch light on for you", "To burn away the dark", "", "And every street we ever knew is quiet now",
            "Hold on", "Hold on", "It is a long way home", "But I can see the lanterns from the hill",
        };
        uint64_t time = 0;
        for (const auto &line : lines) {
            std::string times;
            const uint64_t start = time;
            std::istringstream words(line);
            for (std::string word; words >> word;) {
                // A longer word is held longer.
                const uint64_t end = time + 90 * word.size() + 60;
                times += std::to_string(time) + " " + std::to_string(end) + " " + std::to_string(word.size()) + " ";
                time = end + 40;
            }
            time += line.empty() ? 5000 : 500;
            list.push_back(
                {"", page.keep(line), "", "", page.keep(times), "", "", MusicKindLine, 0, start, true, false}
            );
        }
        subtitle = "Mira Vale, Ola June";
        detail = "synced";
        page.sections.push_back({"", MusicLookSongs, list.data(), list.size()});
    } else if (address == "search:error") {
        error = "The network is unreachable";
    } else if (address == "search:nothing") {
    } else if (address.starts_with("find:")) {
        page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 2);
    } else if (address.starts_with("search:") || address == "new" || address == "radio" || address.starts_with("spotify:page")) {
        page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 5);
        page.add("Albums", MusicLookShelf, MusicKindAlbum, "spotify:album:", 3, 8);
    } else if (address.find(":artist:") != std::string::npos) {
        title = "Mira Vale";
        detail = "1,234,567 monthly listeners";
        cover = "demo:cover:2";
        page.add("Top Songs", MusicLookSongs, MusicKindTrack, "", 0, 5);
        page.add("Albums", MusicLookShelf, MusicKindAlbum, "spotify:album:", 3, 8);
    } else {
        title = address.find("album") != std::string::npos ? "Paper Lanterns" : "Late Night Drive and Other Very Long Names";
        subtitle = "Mira Vale";
        detail = "2026";
        cover = "demo:cover:2";
        page.add("", MusicLookSongs, MusicKindTrack, "", 0, songs().size());
    }
    const MusicPage shown{error, title, subtitle, detail, cover, page.sections.data(), page.sections.size(), false};
    music->configuration.page(music->configuration.context, request, &shown);
}

void musicPicture(Music *music, uint64_t request, const char *url) {
    const auto number = std::string(url).substr(std::strlen("demo:cover:"));
    auto bytes = picture(std::stoul(number));
    // Those of a folder in place of the made up ones, 0.jpg to 11.jpg.
    const char *folder = std::getenv("MUSIC_COVERS");
    std::ifstream file((folder ? std::string(folder) : music->data + "/covers") + "/" + number + ".jpg", std::ios::binary);
    if (file) {
        bytes.assign(std::istreambuf_iterator<char>(file), {});
    }
    music->configuration.picture(music->configuration.context, request, bytes.data(), bytes.size());
}

void musicPlay(Music *music, const char *, const char *song, bool shuffled) {
    size_t index = 0;
    for (size_t i = 0; i < songs().size(); ++i) {
        if (songs()[i].address == song) {
            index = i;
        }
    }
    music->shuffle = shuffled;
    music->start(index);
}

void musicPerform(Music *music, uint32_t action, double number, const char *text) {
    auto &next = music->next;
    const auto at = next.begin() + std::ptrdiff_t(std::min(size_t(number), next.size()));
    const bool any = music->now != SIZE_MAX;
    switch (action) {
        case MusicActionToggle:
            music->set(music->at(), any && !music->playing);
            music->order(music->playing ? 1 : 2, 0);
            break;
        case MusicActionNext: music->start(any ? music->now + 1 : 0); return;
        case MusicActionPrevious: music->start(any ? music->now + songs().size() - 1 : 0); return;
        case MusicActionSeek:
            music->set(uint64_t(number), music->playing);
            music->order(3, int64_t(number));
            break;
        case MusicActionVolume: music->volume = float(number); break;
        case MusicActionShuffle: music->shuffle = number != 0; break;
        case MusicActionRepeat: music->repeat = number != 0; break;
        case MusicActionFavorite: music->favorite = number != 0; break;
        case MusicActionSkipTo: music->start(next.at(size_t(number))); return;
        case MusicActionPlayNext: next.insert(next.begin(), std::stoul(std::string(text).substr(11))); break;
        case MusicActionEnqueue: next.push_back(std::stoul(std::string(text).substr(11))); break;
        case MusicActionRemoveUpcoming: next.erase(at); break;
        case MusicActionClearUpcoming: next.clear(); break;
        case MusicActionAutoplay: music->autoplay = number != 0; break;
        case MusicActionMoveUpcoming: {
            const size_t moved = *at;
            next.erase(at);
            next.insert(next.begin() + std::stol(text), moved);
            break;
        }
        case MusicActionDevice: music->error = "The device does not answer"; break;
        case MusicActionSignIn: music->signedIn = true; break;
        case MusicActionSignOut: music->signedIn = false; break;
        default: break;
    }
    music->publish();
}

// The buttons of the system.
void musicHeard(Music *music, int64_t, int32_t what, int64_t, const char *) {
    if (what == 2 || what == 3) {
        music->set(music->at(), what == 2);
        music->publish();
    } else if (what == 8 || what == 9) {
        musicPerform(music, what == 8 ? MusicActionNext : MusicActionPrevious, 0, "");
    }
}
}
