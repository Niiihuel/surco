#pragma once

#include "MorphglassSDLHost.h"

namespace music {

// How much of the top of the window is the title bar, in points.
constexpr double titleBarHeight = 32;

// Has the page go to the top edge of the window, under the title bar, as the apps of Windows 11 do. The rest of the
// frame stays the system's: its shadow, its round corners, and where it is resized from. Before the window shows.
void extendIntoTitleBar(SDL_Window *window);

// Draws the three buttons of the title bar over everything else, with the colors of what is under them.
void addTitleBarButtons(morphglass::SDLHost &host);

} // namespace music
