#pragma once

#include "Morphglass/Controllers/ViewController.h"
#include <memory>

namespace music {

// The account, how the app looks and plays, and its versions, over everything else.
void showSettings();
// The same as a page, for the tab that a television has in place of that.
std::shared_ptr<morphglass::ViewController> makeSettings();

} // namespace music
