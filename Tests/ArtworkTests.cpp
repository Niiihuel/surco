#include "Cells.h"
#include "Portrait.h"
#include <array>
#include <cmath>
#include <algorithm>
#include <cstdio>
#include <exception>
#include <memory>
#include <vector>

// Counts what is wrong with the favorites and the playlists.
int testEngine();

// What is written over the color of a picture can be read, whatever the picture and the appearance.
int main() {
    const auto luminance = [](const lightmorph::Color &color) {
        const auto linear = [](double value) {
            return value <= 0.04045 ? value / 12.92 : std::pow((value + 0.055) / 1.055, 2.4);
        };
        return 0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue);
    };
    int failures = 0;
    for (int pixel = 0; pixel < 9 * 9 * 9; ++pixel) {
        const auto part = [](int step) { return uint8_t(step * 255 / 8); };
        const std::array<uint8_t, 4> bytes{part(pixel % 9), part(pixel / 9 % 9), part(pixel / 81), 255};
        const auto shades = music::shadesOf(bytes);
        for (const auto style : {morphglass::UserInterfaceStyle::Light, morphglass::UserInterfaceStyle::Dark}) {
            morphglass::TraitCollection traits;
            traits.userInterfaceStyle = style;
            const double back = luminance(shades.back.components(traits));
            const double front = luminance(shades.front.components(traits));
            const double contrast = (std::max(back, front) + 0.05) / (std::min(back, front) + 0.05);
            if (!(contrast >= 7)) {
                std::printf("%d %d %d: %.2f\n", bytes[2], bytes[1], bytes[0], contrast);
                ++failures;
            }
        }
    }

    // A page without a picture has no room for the name over it, which is not an error.
    try {
        const auto name = std::make_shared<music::CoverName>();
        name->setNeedsLayout();
        name->layoutIfNeeded();
    } catch (const std::exception &error) {
        std::printf("the name over a picture without size: %s\n", error.what());
        ++failures;
    }

    // The picture of a lock screen begins as the cover and ends in its color.
    constexpr size_t width = 60;
    std::vector<uint8_t> cover;
    for (size_t i = 0; i < width * width; ++i) {
        cover.insert(cover.end(), {20, uint8_t(i / width * 4), 230, 255});
    }
    const auto picture = music::meltedPicture(cover, width, 80);
    const bool whole = picture.size() == width * 80 * 4;
    if (!whole || !std::equal(cover.begin(), cover.begin() + width * 4 * 20, picture.begin())) {
        std::puts("the picture does not begin as its cover");
        ++failures;
    }
    // Red over the rest, and dark enough for white words.
    const uint8_t *last = whole ? &picture[picture.size() - 4] : cover.data();
    if (last[2] < last[1] || last[2] < last[0] || last[2] > 170 || last[3] != 255) {
        std::printf("it ends in %d %d %d\n", last[2], last[1], last[0]);
        ++failures;
    }

    // Behind the player, an even picture stays even, and as dark as the kit's material makes it.
    std::vector<uint8_t> even;
    for (size_t i = 0; i < 100 * 100; ++i) {
        even.insert(even.end(), {200, 200, 200, 255});
    }
    const auto dimmed = music::dimmedPicture(even, 100);
    const bool sized = dimmed.size() == music::dimmedSide * music::dimmedSide * 4;
    if (!sized || dimmed[0] < 84 || dimmed[0] > 87 || !std::equal(dimmed.begin() + 4, dimmed.end(), dimmed.begin())) {
        std::printf("a gray of 200 is dimmed to %d\n", sized ? dimmed[0] : -1);
        ++failures;
    }

    // A still of 32 by 40 whose picture begins and ends at some rows.
    const auto bars = [](size_t first, size_t end) {
        std::vector<uint8_t> still;
        for (size_t i = 0; i < 32 * 40; ++i) {
            const uint8_t light = i / 32 >= first && i / 32 < end ? 90 : 3;
            still.insert(still.end(), {light, light, light, 255});
        }
        return music::barsOf(still, 32);
    };
    if (bars(5, 35) != 6 / 40.0 || bars(0, 40) != 0 || bars(8, 40) != 0 || bars(40, 40) != 0 || music::barsOf({}, 0) != 0) {
        std::puts("the bars of a film are not those it has");
        ++failures;
    }
    // A cover of 20 by 20 with as many rows of one color, but for the noise of a JPEG, at its top.
    const auto blank = [](size_t rows, uint8_t light) {
        std::vector<uint8_t> cover;
        for (size_t i = 0; i < 20 * 20; ++i) {
            const auto shown = uint8_t(i / 20 < rows ? light + i % 4 : i % 2 * 200);
            cover.insert(cover.end(), {shown, shown, shown, 255});
        }
        return music::blankOf(cover, 20);
    };
    if (blank(11, 230).part != 0.55 || blank(11, 230).front != morphglass::Color::black() ||
        blank(11, 20).front != morphglass::Color::white() || blank(2, 230).part != 0 || blank(20, 230).part != 0 ||
        music::blankOf({}, 0).part != 0) {
        std::puts("the empty part of a cover is not what it has");
        ++failures;
    }
    // A drop that comes from under an island or a round hole: apart, then joined, and never outside of where both are.
    for (const double width : {126.0, 26.0}) {
        const double height = std::min(width, 37.0);
        const lightmorph::Rect hole{100, 14, width, height};
        const double bottom = hole.origin.y + height;
        const size_t apart = music::dropOutline(hole, {100 + width / 2, bottom + 70}, 50).elementCount();
        for (double down = 48; down > -10; down -= 0.5) {
            const auto outline = music::dropOutline(hole, {100 + width / 2, bottom + down}, 50);
            const auto box = outline.boundingBox();
            const double half = std::max(width / 2, 50.0) + 0.1;
            // Lower than that it can be over all of a small hole.
            const bool joined = outline.elementCount() > apart;
            if ((down > 51 - height && !joined) || !box || !(box->origin.x >= 100 + width / 2 - half) ||
                !(box->size.width <= 2 * half) || !(box->origin.y + box->size.height <= bottom + down + 50.1)) {
                std::printf("a drop %g under a hole of %g is wrong\n", down, width);
                ++failures;
            }
        }
    }
    return failures + testEngine() > 0;
}
