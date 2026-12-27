#pragma once

#include "Morphglass/Controllers/ViewController.h"

namespace music {

// The whole app, for the window of any platform. The engine is already running.
std::shared_ptr<morphglass::ViewController> makeApp();

} // namespace music
