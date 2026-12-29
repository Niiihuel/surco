#include "Cells.h"
#include "LyricsView.h"
#include "Portrait.h"
#include <array>
#include <cmath>
#include <algorithm>
#include <cstdio>
#include <cstdint>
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
    // One of 40 by 32 whose light is only in some of its columns, as a video for a phone in a wide one.
    const auto barsBeside = [](size_t first, size_t end) {
        std::vector<uint8_t> still;
        for (size_t i = 0; i < 40 * 32; ++i) {
            const uint8_t light = i % 40 >= first && i % 40 < end ? 90 : 3;
            still.insert(still.end(), {light, light, light, 255});
        }
        return music::hasBarsBeside(still, 40);
    };
    if (!barsBeside(5, 35) || barsBeside(0, 40) || barsBeside(8, 40) || !barsBeside(14, 26) || music::hasBarsBeside({}, 0)) {
        std::puts("the bars beside a film are not told");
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
    // The syllables of a word take their own time, and the letters of a held one go apart only where they can.
    auto words = music::wordsOf("Señor lanterns", "100 200 6 300 1300 3 +1300 1500 5");
    if (words.size() != 2 || words[1].text != "lanterns" || words[1].offset != 6 || words[1].end != 1500 ||
        words[1].syllables.size() != 2) {
        std::puts("the words of a line are not what they are");
        ++failures;
    } else {
        words[1].syllables[0].reach = 0.4;
        const auto sung = [&](uint64_t position) { return std::lround(words[1].sung(position) * 1000); };
        if (sung(300) != 0 || sung(800) != 200 || sung(1300) != 400 || sung(1400) != 700 || sung(9000) != 1000) {
            std::puts("a word does not go by its syllables");
            ++failures;
        }
    }
    if (!music::wordsOf("Hold on", "").empty() || music::wordsOf("Hold", "0 10 4 20 30 9").size() != 1) {
        std::puts("times that are not of the line are taken");
        ++failures;
    }
    if (music::lettersOf("I\u2019m").size() != 3 || music::lettersOf("\u00f1u").size() != 2 ||
        !music::lettersOf("\u0633\u0644").empty() || !music::lettersOf("e\u0301").empty()) {
        std::puts("the letters of a word are not told apart");
        ++failures;
    }
    // Of a search that is proposed, what goes on with the words, and never half a letter.
    if (music::writtenOf("coldplay", "Colepla") != 3 || music::writtenOf("beyoncé live", "beyonc\u00e8") != 6 ||
        music::writtenOf("cold", "coldplay") != 4 || music::writtenOf("\u00e9l", "\u00e8") != 0 || music::writtenOf("", "a") != 0) {
        std::puts("what was written of a search is not what it is");
        ++failures;
    }
    return failures + testEngine() > 0;
}
