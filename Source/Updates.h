#pragma once

#include <memory>
#include <string>

namespace morphglass {
class Window;
}

namespace music {

// Whether the app can put a later version in its own place. A phone gets them from its store.
bool canUpdate();
// Whether there is a later version, which stays said until it is here.
bool hasUpdate();
// What a button that leads to showUpdate says.
std::string updateTitle();
// Shows the later version that there is, how it comes, or what comes of looking for one.
void showUpdate();
// Looks for one now and then, if the settings let it, and says when there is.
void watchForUpdates(morphglass::Window &window);

} // namespace music
