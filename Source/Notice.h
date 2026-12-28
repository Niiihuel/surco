#pragma once

#include <functional>
#include <memory>
#include <string>

namespace morphglass {
class View;
}

namespace music {
constexpr double noticeSide = 34;

// What was done, for a moment over everything else: such as "1 Song Added" to a playlist.
struct Notice {
    std::string text;
    std::string name;
    std::string cover;
    // In place of a cover.
    std::string symbol;
    // Goes to what it is about, when it is pressed. It can be null.
    std::function<void()> open;
    double seconds = 3.2;
    // In place of both, as tall as noticeSide.
    std::shared_ptr<morphglass::View> picture;
    // Something that nobody asked for, which a computer has in the corner where a Mac has its own.
    bool isNews = false;
};

// In place of the one before.
void showNotice(const Notice &notice);
void hideNotice();

} // namespace music
