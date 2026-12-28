#pragma once

#include "Morphglass/Controllers/ViewController.h"
#include <functional>

namespace music {

// The first time that the app opens: a greeting, the account and the artists that somebody likes, over `app`.
void welcome(const std::shared_ptr<morphglass::ViewController> &app, std::function<void()> finished);

// Only the artists, for whoever signed in.
void chooseArtists();

} // namespace music
