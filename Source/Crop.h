#pragma once

#include <algorithm>

namespace music {

// The square of a picture that is chosen: how much closer it is than the whole of its shorter side, and its middle,
// both in the pixels of the picture. It never leaves it.
struct Crop {
    static constexpr double closest = 5;

    double width = 1;
    double height = 1;
    double zoom = 1;
    double x = 0.5;
    double y = 0.5;

    double side() const {
        return std::min(width, height) / zoom;
    }
    void zoomTo(double next) {
        zoom = std::clamp(next, 1.0, closest);
        moveTo(x, y);
    }
    void moveTo(double nextX, double nextY) {
        const double half = side() / 2;
        x = std::clamp(nextX, half, std::max(half, width - half));
        y = std::clamp(nextY, half, std::max(half, height - half));
    }
};

} // namespace music
