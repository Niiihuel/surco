#pragma once

#include "Engine.h"
#include "Morphglass/Controllers/ViewController.h"
#include <optional>

namespace music {

// The whole app, for the window of any platform. The engine is already running.
std::shared_ptr<morphglass::ViewController> makeApp();

// What the rest of the interface asks of the app, which sets it.
struct Shell {
    // What is over everything else, which presents.
    std::function<std::shared_ptr<morphglass::ViewController>()> front;
    // Goes to a page, from under what was presented.
    std::function<void(const Item &item)> open;
    // Shows the settings, in their page or in a sheet.
    std::function<void()> settings;
    // Shows the whole player, if something plays.
    std::function<void()> player;
    // Shows every part of the app, on a television.
    std::function<void()> sidebar;
    // The middle of the top of what plays, in the window. Nothing while the player covers it.
    std::function<std::optional<lightmorph::Point>()> transport;
    // Only on a phone, which says it: the hole of the camera in the middle of the top of the screen, or nothing as large
    // as 0 where there is none.
    std::optional<lightmorph::Rect> camera;
    // Only on a computer: takes the pointer of its mouse out of sight, or brings it back.
    std::function<void(bool shows)> showPointer;
    // Only Android says it, whose kit knows it once the first pages are already made.
    bool television = false;
};
Shell &shell();

// A computer has its own ways: menus with everything in them, and the buttons of a sheet at its bottom.
bool isOnDesktop();
bool isOnTelevision();
// How much larger a page is on a television, which is looked at from far away. Its bars have their own sizes.
double pageScale();

} // namespace music
