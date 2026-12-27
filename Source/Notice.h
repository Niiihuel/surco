#pragma once

#include <functional>
#include <string>

namespace music {

// What was done, for a moment over everything else: such as "1 Song Added" to a playlist.
struct Notice {
    std::string text;
    std::string name;
    std::string cover;
    // In place of a cover.
    std::string symbol;
    // Goes to what it is about, when it is pressed. It can be null.
    std::function<void()> open;
};

// In place of the one before.
void showNotice(const Notice &notice);

} // namespace music
