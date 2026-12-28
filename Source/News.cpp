#include "News.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Notice.h"
#include "Offer.h"
#include "Words.h"
#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>

using namespace morphglass;

namespace music {
namespace {
// After the app opened and what it looks for of its own came.
constexpr double firstLook = 14;
constexpr double betweenLooks = 15 * 60;
constexpr double noticeSeconds = 8;

// What was told already, so that nothing is told twice.
struct Told {
    // When the albums were looked for last, in days.
    long day = 0;
    std::string version;
    std::vector<std::string> albums;
};

std::filesystem::path place() {
    return std::filesystem::path(Engine::shared().dataDirectory()) / "told.txt";
}

Told read() {
    Told told;
    std::ifstream file(place());
    for (std::string name, value; file >> name >> value;) {
        if (name == "day") {
            told.day = std::strtol(value.c_str(), nullptr, 10);
        } else if (name == "version") {
            told.version = value;
        } else if (name == "album") {
            told.albums.push_back(value);
        }
    }
    return told;
}

void write(const Told &told) {
    std::ofstream file(place(), std::ios::trunc);
    file << "day " << told.day << '\n';
    if (!told.version.empty()) {
        file << "version " << told.version << '\n';
    }
    for (const auto &album : told.albums) {
        file << "album " << album << '\n';
    }
}

long today() {
    return long(std::chrono::floor<std::chrono::days>(std::chrono::system_clock::now()).time_since_epoch().count());
}

// "Ana", "Ana and Luis", "Ana, Luis and Zoé", each once.
std::string artistsOf(const std::vector<Item> &albums) {
    std::vector<std::string> names;
    for (const auto &album : albums) {
        if (!album.subtitle.empty() && std::ranges::find(names, album.subtitle) == names.end()) {
            names.push_back(album.subtitle);
        }
    }
    std::string text;
    for (size_t i = 0; i < names.size(); ++i) {
        text += (i == 0 ? "" : i + 1 < names.size() ? ", " : tr(" and ")) + names[i];
    }
    return text;
}

void tell(const std::vector<Item> &albums) {
    const auto &first = albums.front();
    const bool one = albums.size() == 1;
    const Item all{.address = "news", .name = tr("New Albums")};
    const auto open = [item = one ? first : all] { shell().open(item); };
    const std::string count = std::to_string(albums.size()) + tr(" New Albums");
    if (isOnDesktop()) {
        // What nobody asked for does not stop who works on a computer.
        showNotice({one ? tr("New Album from ") + first.subtitle : count, one ? first.name : artistsOf(albums), first.cover, {},
                    open, noticeSeconds, nullptr, true});
        return;
    }
    const std::string text = one ? tr("The new album from ") + first.subtitle + tr(" is here.")
                                 : std::string(tr("From ")) + artistsOf(albums) + ".";
    shell().front()->present(OfferController::create(
        {first.cover, one ? first.name : count, text, nullptr, one ? tr("View Album") : tr("View Them"), tr("Not Now"), open}
    ));
}

void look() {
    if (!Engine::shared().settings().tellsAlbums || !Engine::shared().state().library || !canInterrupt() ||
        read().day == today()) {
        return;
    }
    Engine::shared().page("news", [](const Page &page) {
        // Later, if it failed or something else is shown by now.
        if (!page.error.empty() || !canInterrupt()) {
            return;
        }
        auto told = read();
        std::vector<Item> fresh;
        std::vector<std::string> albums;
        for (const auto &section : page.sections) {
            for (const auto &album : section.items) {
                albums.push_back(album.address);
                if (std::ranges::find(told.albums, album.address) == told.albums.end()) {
                    fresh.push_back(album);
                }
            }
        }
        // Those that are not new any more do not come back.
        told.day = today();
        told.albums = std::move(albums);
        write(told);
        if (!fresh.empty()) {
            tell(fresh);
        }
    });
}
} // namespace

bool canInterrupt() {
    return !shell().front()->presentingViewController();
}

bool tellsVersion(const std::string &version) {
    auto told = read();
    if (told.version == version) {
        return false;
    }
    told.version = version;
    write(told);
    return true;
}

void watchForNews(Window &window) {
    const auto work = [](Timer &) { look(); };
    window.eventDispatcher()->addTimer(Timer::create(firstLook, false, work));
    window.eventDispatcher()->addTimer(Timer::create(betweenLooks, true, work));
}

} // namespace music
