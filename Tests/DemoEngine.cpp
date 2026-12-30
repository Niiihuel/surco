// MusicEngine.h without Rust, a network or an account: made-up songs that play in silence. For trying the
// interface, and what it does with each state.
#include "MusicEngine.h"
#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <fstream>
#include <iterator>
#include <mutex>
#include <set>
#include <sstream>
#include <string>
#include <thread>
#include <utility>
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

struct Playlist {
    std::string address;
    std::string name;
    std::string description;
    std::vector<size_t> songs;
    // Of whoever uses the demo.
    bool own = true;
};

// The lines of a text, of which the last one has the rest.
std::vector<std::string> lines(const std::string &text, size_t count) {
    std::vector<std::string> parts;
    size_t from = 0;
    while (parts.size() + 1 < count) {
        const size_t end = text.find('\n', from);
        if (end == std::string::npos) {
            break;
        }
        parts.push_back(text.substr(from, end - from));
        from = end + 1;
    }
    parts.push_back(text.substr(from));
    parts.resize(count);
    return parts;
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
    std::vector<bool> favorites = std::vector<bool>(std::size(names));
    // MUSIC_SIGNED_OUT begins without an account, and the first time nobody signs in.
    std::set<std::string> accounts =
        std::getenv("MUSIC_SIGNED_OUT") ? std::set<std::string>{} : std::set<std::string>{"Deezer", "Spotify"};
    std::string avatar = "demo:cover:2";
    std::string service = "Deezer";
    uint32_t qualities[2]{MusicQualityHigh, MusicQualityHigh};
    bool refuses = accounts.empty();
    float updated = 0;
    std::jthread updating;
    // Whoever signs in takes a while.
    std::jthread signing;
    std::recursive_mutex busy;
    unsigned made = 0;
    std::vector<Playlist> playlists{
        {"deezer:playlist:0", "Late Night Drive", "For the road.", {0, 3, 5, 6, 9}},
        {"deezer:playlist:1", "Kitchen", "", {1, 2, 4}},
        {"deezer:playlist:2", "Paper Lanterns Radio", "", {2, 7, 8, 10, 11}, false},
        {"deezer:playlist:3", "An Empty One", "", {}},
    };

    Playlist *playlist(const std::string &address) {
        for (auto &list : playlists) {
            if (list.address == address) {
                return &list;
            }
        }
        return nullptr;
    }

    void finish(uint64_t request, const std::string &failure, const std::string &answer) const {
        if (request) {
            configuration.done(configuration.context, request, failure.c_str(), answer.c_str());
        }
    }

    void signIn(uint64_t request, bool waits) {
        signing = std::jthread([this, request, waits](const std::stop_token &stop) {
            for (int i = 0; i < (waits ? 30 : 10) && !stop.stop_requested(); ++i) {
                std::this_thread::sleep_for(std::chrono::milliseconds(100));
            }
            const std::scoped_lock lock(busy);
            if (stop.stop_requested() || refuses) {
                refuses = false;
                finish(request, "the window closed before anybody signed in", "");
                return;
            }
            accounts.insert(service);
            publish();
            finish(request, "", "Mira");
        });
    }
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
        set(0, true);
        publish();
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
        const bool any = now < songs().size();
        const bool signedIn = accounts.contains(service);
        const MusicState state{
            song.address.c_str(), song.name.c_str(), song.artist.c_str(), song.cover.c_str(), error.c_str(),
            at(), song.length, queue(), "Paper Lanterns", "deezer:album:2", "deezer:artist:0", volume, playing,
            false, shuffle, repeat, autoplay, now < songs().size() && favorites[now],
            signedIn, updated, signedIn ? avatar.c_str() : "", service.c_str(), 0, signedIn,
            any ? service == "Spotify" ? "AAC 256 kbps" : "MP3 320 kbps" : "", qualities[service == "Spotify"],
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

    void add(const char *title, const std::vector<size_t> &list, const Music &music) {
        if (list.empty()) {
            return;
        }
        auto &rows = items.emplace_back();
        for (const size_t i : list) {
            const auto &song = songs()[i];
            rows.push_back(
                {song.address.c_str(), song.name.c_str(), song.artist.c_str(), song.cover.c_str(), "Paper Lanterns",
                 "deezer:album:2", "deezer:artist:0", MusicKindTrack, 0, song.length, i % 11 != 10, music.favorites[i]}
            );
        }
        sections.push_back({title, MusicLookSongs, rows.data(), rows.size()});
    }

    void add(const std::vector<Playlist> &playlists) {
        auto &rows = items.emplace_back();
        for (const auto &list : playlists) {
            rows.push_back(
                {list.address.c_str(), list.name.c_str(), list.own ? "Mira" : "Deezer",
                 list.songs.empty() ? "" : songs()[list.songs[0]].cover.c_str(), "", "", "", MusicKindPlaylist, 0, 0,
                 list.own, false}
            );
        }
        sections.push_back({"", MusicLookGrid, rows.data(), rows.size()});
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
                 plays ? "Paper Lanterns" : "", plays ? "deezer:album:2" : "", plays ? "deezer:artist:0" : "",
                 uint32_t(kind), uint32_t(0x2040a0 * (i + 3) & 0xffffff), song.length, i % 11 != 10, false,
                 i % 5 == 1 && (plays || kind == MusicKindAlbum)}
            );
        }
        sections.push_back({title, uint32_t(look), list.data(), list.size()});
    }

    // All the sections there are, in one with things of any kind.
    void mix(const char *title) {
        std::vector<MusicItem> all;
        for (const auto &section : sections) {
            all.insert(all.end(), section.items, section.items + section.count);
        }
        auto &list = items.emplace_back(std::move(all));
        sections = {{title, MusicLookMixed, list.data(), list.size()}};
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
    const char *description = "";
    const char *cover = "";
    if (address == "home") {
        page.add("Top Picks for You", MusicLookShelf, MusicKindPlaylist, "deezer:mix:", 0, 6);
        page.add("Recently Played", MusicLookShelf, MusicKindAlbum, "deezer:album:", 4, 10);
        page.add("Artists", MusicLookShelf, MusicKindArtist, "deezer:artist:", 1, 4);
    } else if (address == "browse") {
        page.add("Browse Categories", MusicLookCategories, MusicKindCategory, "deezer:channel:", 0, 16);
    } else if (address == "artists" || address.starts_with("artists:") || address.starts_with("similar:")) {
        // MUSIC_ARTISTS=error, the first time.
        const char *given = std::getenv("MUSIC_ARTISTS");
        static bool fails = given && std::string_view(given) == "error";
        if (address == "artists" && std::exchange(fails, false)) {
            error = "The network is unreachable";
        }
        static const char *const more[] = {"Mira Vale", "The Harbours", "Kestrel", "Ola & June", "Nadia Sol", "Río Bravo",
            "Glass Garden", "Tomás Luz", "Velvet Hours", "Aiko", "Los Faroles", "June & the Long Name", "Orbit", "Sal",
            "North Pier", "Emberline", "Casa Azul", "Violeta", "Dorian Park", "Marea", "Paper Kites", "Lumen", "Ana Ferro", "Halcyon"};
        const bool similar = address.starts_with("similar:");
        const size_t genre = address.starts_with("artists:") ? std::stoul(address.substr(8)) : 0;
        auto &list = page.items.emplace_back();
        for (size_t i = 0; i < (similar ? 5 : std::size(more)) && !*error; ++i) {
            // Those like one are made of its number.
            const size_t number = similar ? 100 + 10 * std::stoul(address.substr(8)) + i : (i * (genre + 1) * 5 + genre) % std::size(more);
            const auto *name = similar ? page.keep("Like It " + std::to_string(i + 1)) : more[number];
            list.push_back({page.keep("deezer:artist:" + std::to_string(number)), name, "", page.keep("demo:cover:" + std::to_string(number % 12)),
                            "", "", "", MusicKindArtist, 0, 0, true, false});
        }
        page.sections.push_back({"", MusicLookGrid, list.data(), list.size()});
        if (address == "artists" && !*error) {
            auto &genres = page.items.emplace_back();
            size_t number = 0;
            for (const char *name : {"Pop", "Rock", "Reggaeton", "Cumbia", "Electro", "R&B", "Jazz", "Metal", "Alternativo", "Rap/Hip Hop",
                                     "Dance", "Folk", "Reggae", "Clásica", "Soul & Funk", "Blues", "Películas/Juegos"}) {
                genres.push_back({page.keep("artists:" + std::to_string(++number)), name, "", "", "", "", "", MusicKindCategory, 0, 0, true, false});
            }
            page.sections.push_back({"", MusicLookCategories, genres.data(), genres.size()});
        }
    } else if (address == "library:playlists") {
        page.add(music->playlists);
    } else if (const auto *list = music->playlist(address)) {
        title = list->name.c_str();
        subtitle = list->own ? "Mira" : "Deezer";
        detail = page.keep(std::to_string(list->songs.size()) + (list->songs.size() == 1 ? " song" : " songs"));
        description = list->description.c_str();
        cover = list->songs.empty() ? "" : songs()[list->songs[0]].cover.c_str();
        page.add("", list->songs, *music);
    } else if (address.starts_with("suggested:")) {
        // Others each time.
        const auto *own = music->playlist(address.substr(10));
        std::vector<size_t> others;
        for (size_t i = 0; i < songs().size() && others.size() < 4; ++i) {
            const size_t song = (i + music->made) % songs().size();
            if (own && std::ranges::find(own->songs, song) == own->songs.end()) {
                others.push_back(song);
            }
        }
        music->made += 4;
        page.add("", others, *music);
    } else if (address == "library" || address == "library:albums") {
        page.add(address == "library" ? "Recently Added" : "", MusicLookGrid, MusicKindAlbum, "deezer:album:", 0, 12);
    } else if (address == "local") {
        page.add("Albums", MusicLookShelf, MusicKindAlbum, "local:album:", 0, 2);
        page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 4);
    } else if (address == "news") {
        // MUSIC_NEWS=3 has as many new albums.
        const char *news = std::getenv("MUSIC_NEWS");
        page.add("", MusicLookGrid, MusicKindAlbum, "deezer:album:", 0, news ? std::stoul(news) : 0);
    } else if (address == "library:artists") {
        // The first to ask is the welcome, about an account that has none yet. MUSIC_ARTISTS=chosen has them.
        const char *given = std::getenv("MUSIC_ARTISTS");
        static bool none = !given || std::string_view(given) != "chosen";
        page.add("", MusicLookGrid, MusicKindArtist, "deezer:artist:", 0, std::exchange(none, false) ? 0 : 4);
    } else if (address == "liked") {
        std::vector<size_t> liked;
        for (size_t i = 0; i < songs().size(); ++i) {
            if (music->favorites[i]) {
                liked.push_back(i);
            }
        }
        page.add("", liked, *music);
    } else if (address == "recent") {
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
    } else if (address == "account") {
        title = "Mira Vale";
        cover = "demo:cover:2";
    } else if (address == "accounts") {
        auto &rows = page.items.emplace_back();
        for (const char *service : {"Deezer", "Spotify", "Apple Music", "Tidal", "Qobuz"}) {
            const bool inside = music->accounts.contains(service);
            rows.push_back(
                {"", service, inside ? "Mira Vale" : "", inside ? page.keep(music->avatar) : "", "", "", "",
                 MusicKindCategory, 0, 0, inside, false}
            );
        }
        page.sections.push_back({"", MusicLookGrid, rows.data(), rows.size()});
    } else if (address == "lyrics:demo:track:1") {
        error = "Not found";
    } else if (address.starts_with("lyrics:") || address.starts_with("translated:")) {
        auto &list = page.items.emplace_back();
        const std::pair<std::string, const char *> lines[] = {
            {"", ""},
            {"We left the porch light on for you", "Te dejamos encendida la luz del porche"},
            {"To burn away the dark", "Para quemar la oscuridad"},
            {"", ""},
            {"And every street we ever knew is quiet now", "Y cada calle que conocimos ahora está en silencio"},
            {"Hold on", "Aguanta"},
            {"Hold on", "Aguanta"},
            {"It is a long way home", "El camino a casa es largo"},
            {"But I can see the lanterns from the hill", "Pero veo los faroles desde la colina"},
        };
        uint64_t time = 0;
        // One of the songs has none until it is asked for.
        const bool translated = address != "lyrics:demo:track:2";
        description = translated ? "" : "translatable";
        for (const auto &[line, translation] : lines) {
            std::string times;
            const uint64_t start = time;
            std::istringstream words(line);
            for (std::string word; words >> word;) {
                // A longer word takes longer, and some are held.
                const uint64_t end = time + (word == "on" || word == "home" ? 1800 : 90 * word.size() + 60);
                const auto add = [&times](const char *sign, uint64_t from, uint64_t to, size_t bytes) {
                    times += sign + std::to_string(from) + " " + std::to_string(to) + " " + std::to_string(bytes) + " ";
                };
                if (word == "lanterns") {
                    // Of two syllables, the first one much longer.
                    add("", time, end - 150, 3);
                    add("+", end - 150, end, 5);
                } else {
                    add("", time, end, word.size());
                }
                time = end + 40;
            }
            time += line.empty() ? 5000 : 500;
            list.push_back(
                {"", page.keep(line), translated ? translation : "", "", page.keep(times), "", "", MusicKindLine, 0, start, true, false}
            );
        }
        subtitle = "Mira Vale, Ola June";
        detail = "synced";
        page.sections.push_back({"", MusicLookSongs, list.data(), list.size()});
    } else if (address.starts_with("canvas:") || address.starts_with("motion:")) {
        // MUSIC_FILM=<video> goes behind every other song.
        const char *film = std::getenv("MUSIC_FILM");
        detail = film && (address.back() - '0') % 2 == 0 ? film : "";
    } else if (address == "search:error") {
        error = "The network is unreachable";
    } else if (address == "search:nothing") {
    } else if (address.starts_with("find:")) {
        page.add("Top Results", MusicLookMixed, MusicKindTrack, "", 0, 2);
        page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 2);
    } else if (address.starts_with("search:") || address == "new" || address == "radio" || address.starts_with("deezer:channel")) {
        if (address.starts_with("search:")) {
            page.add("", MusicLookMixed, MusicKindArtist, "deezer:artist:", 1, 1);
            page.add("", MusicLookMixed, MusicKindPlaylist, "deezer:playlist:", 2, 1);
            page.add("", MusicLookMixed, MusicKindTrack, "", 0, 4);
            page.add("", MusicLookMixed, MusicKindAlbum, "deezer:album:", 3, 1);
            page.add("", MusicLookMixed, MusicKindTrack, "", 4, 4);
            page.add("", MusicLookMixed, MusicKindAlbum, "deezer:album:", 6, 1);
            page.mix("Top Results");
            const auto words = address.substr(7);
            auto &queries = page.items.emplace_back();
            for (const char *more : {"", " harbours", " harbours live"}) {
                queries.push_back({"", page.keep(words + more), "", "", "", "", "", MusicKindOther, 0, 0, true, false});
            }
            page.sections.insert(page.sections.begin(), {"", MusicLookQueries, queries.data(), queries.size()});
            page.add("Artists", MusicLookShelf, MusicKindArtist, "deezer:artist:", 0, 4);
        } else {
            page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 5);
        }
        page.add("Albums", MusicLookShelf, MusicKindAlbum, "deezer:album:", 3, 8);
        if (address.starts_with("search:")) {
            page.add("Songs", MusicLookSongs, MusicKindTrack, "", 0, 5);
            page.add("Playlists", MusicLookShelf, MusicKindPlaylist, "deezer:playlist:", 2, 6);
        }
    } else if (address.find(":artist:") != std::string::npos) {
        title = "Mira Vale";
        detail = "1,234,567 monthly listeners";
        cover = "demo:cover:2";
        page.add("Top Songs", MusicLookSongs, MusicKindTrack, "", 0, 5);
        page.add("Albums", MusicLookShelf, MusicKindAlbum, "deezer:album:", 3, 8);
    } else {
        title = address.find("album") != std::string::npos ? "Paper Lanterns" : "Late Night Drive and Other Very Long Names";
        subtitle = "Mira Vale";
        detail = "2026";
        cover = "demo:cover:2";
        page.add("", MusicLookSongs, MusicKindTrack, "", 0, songs().size());
    }
    const MusicPage shown{error, title, subtitle, detail, description, cover, page.sections.data(), page.sections.size(), false};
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

void musicPerform(Music *music, uint64_t request, uint32_t action, double number, const char *text) {
    const std::scoped_lock lock(music->busy);
    const auto song = [](const std::string &address) { return std::stoul(address.substr(11)); };
    std::string answer;
    auto &next = music->next;
    const auto at = next.begin() + std::ptrdiff_t(std::min(size_t(number), next.size()));
    const bool any = music->now != SIZE_MAX;
    switch (action) {
        case MusicActionToggle: music->set(music->at(), any && !music->playing); break;
        case MusicActionNext: music->start(any ? music->now + 1 : 0); return;
        case MusicActionPrevious: music->start(any ? music->now + songs().size() - 1 : 0); return;
        case MusicActionSeek: music->set(uint64_t(number), music->playing); break;
        case MusicActionVolume: music->volume = float(number); break;
        case MusicActionShuffle: music->shuffle = number != 0; break;
        case MusicActionRepeat: music->repeat = number != 0; break;
        case MusicActionFavorite:
            // One that is not to be had.
            if (song(text) == 10) {
                music->finish(request, "this song is not available where you are", "");
                return;
            }
            music->favorites[song(text)] = number != 0;
            break;
        case MusicActionAddToPlaylist: {
            const auto parts = lines(text, 2);
            auto &own = music->playlist(parts[0])->songs;
            if (parts[1].starts_with("demo:track:")) {
                own.push_back(song(parts[1]));
                answer = "1";
            } else {
                own.insert(own.end(), {0, 1, 2, 3});
                answer = "4";
            }
            break;
        }
        case MusicActionRemoveFromPlaylist: {
            const auto parts = lines(text, 2);
            std::erase(music->playlist(parts[0])->songs, song(parts[1]));
            break;
        }
        case MusicActionCreatePlaylist: {
            const auto parts = lines(text, 2);
            answer = "deezer:playlist:" + std::to_string(100 + music->playlists.size());
            music->playlists.insert(music->playlists.begin(), {answer, parts[0], parts[1], {}});
            break;
        }
        case MusicActionEditPlaylist: {
            const auto parts = lines(text, 3);
            auto &list = *music->playlist(parts[0]);
            list.name = parts[1];
            list.description = parts[2];
            break;
        }
        case MusicActionDeletePlaylist:
            std::erase_if(music->playlists, [&](const Playlist &list) { return list.address == text; });
            break;
        case MusicActionCancelSignIn: music->signing.request_stop(); return;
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
        case MusicActionSignIn: music->signIn(request, !*text); return;
        case MusicActionFindUpdate:
            // MUSIC_NEW_VERSION=0.0.2 has one.
            if (const char *version = std::getenv("MUSIC_NEW_VERSION")) {
                answer = std::string(version) + "\nhttps://github.com/Niiihuel/surco/releases\n"
                         "Search has a filter for each kind.\n\nMenus stay open while a song plays.\n\n"
                         "The library says why it could not be read.";
            }
            break;
        case MusicActionUpdate:
            music->updating = std::jthread([music, request](const std::stop_token &stop) {
                for (int part = 0; part <= 20 && !stop.stop_requested(); ++part) {
                    {
                        const std::scoped_lock lock(music->busy);
                        music->updated = float(part) / 20;
                        music->publish();
                    }
                    std::this_thread::sleep_for(std::chrono::milliseconds(100));
                }
                music->finish(request, "", "/bin/true");
            });
            return;
        case MusicActionSignOut: music->accounts.erase(music->service); break;
        case MusicActionSetService:
            music->service = text;
            music->now = SIZE_MAX;
            next.clear();
            music->set(0, false);
            break;
        case MusicActionSetQuality: music->qualities[music->service == "Spotify"] = uint32_t(number); break;
        case MusicActionSetAvatar: music->avatar = "demo:cover:5"; break;
        case MusicActionPreparePicture: answer = std::string(text).substr(0, std::string(text).find('\n')); break;
        case MusicActionImportLocal: {
            size_t count = 0;
            for (const auto &line : lines(text, 64)) {
                if (!line.empty()) {
                    ++count;
                }
            }
            answer = std::to_string(count);
            break;
        }
        case MusicActionRemoveLocal: break;
        case MusicActionRescanLocal: answer = "4"; break;
        default: break;
    }
    music->publish();
    music->finish(request, "", answer);
}

void musicSaid(Music *, int64_t, const char *) {}

float musicDownloadProgress(Music *, const char *) {
    return -1;
}

void musicLoginUrl(Music *, char *url, size_t size) {
    if (size > 0) {
        url[0] = '\0';
    }
}

#ifdef __ANDROID__
void musicAndroidContext(void *, void *) {}
#endif
}
