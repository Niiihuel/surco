#pragma once

#include <string>

namespace morphglass {
class Window;
}

namespace music {

// Says once a day when the artists of the library have a new album, if the settings let it.
void watchForNews(morphglass::Window &window);
// Whether nobody was told of this version yet, which counts as telling it.
bool tellsVersion(const std::string &version);
// Whether a sheet that nobody asked for can come: over a page, and not over another sheet or what plays.
bool canInterrupt();

} // namespace music
