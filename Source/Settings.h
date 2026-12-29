#pragma once

#include "Morphglass/Controllers/ViewController.h"
#include <memory>

namespace music {

// The account, how the app looks and plays, and its versions, in a sheet: for where there is no room for a page.
void showSettings();
// The same as a page of its own, for its tab.
std::shared_ptr<morphglass::ViewController> makeSettings();

} // namespace music
