#pragma once

#include "Morphglass/Controllers/TabBarController/Tab.h"
#include "Morphglass/Controllers/ViewController.h"
#include <functional>
#include <memory>
#include <vector>

namespace music {

// Of a television, over the left of a page: the account, what plays, and every part of the app. It has only what a
// remote can go to, which the kit's one, made for a hand, does not. It is presented without an animation, and has its own.
std::shared_ptr<morphglass::ViewController> makeSidebar(
    std::vector<std::shared_ptr<morphglass::Tab>> tabs,
    std::shared_ptr<morphglass::Tab> selected,
    std::function<void(const std::shared_ptr<morphglass::Tab> &)> choose
);

} // namespace music
