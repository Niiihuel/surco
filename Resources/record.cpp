// Draws the record of the updates, with its light spread in colors as a lens does: a black one, and one of pearl for the
// light appearance. And the map of the lens that bends it. For the welcome, the same light in soft bands, and the map of the
// waves that move it.
//
//     c++ -std=c++20 -O3 -pthread Resources/record.cpp -o record
//     ./record black 1500 | magick ppm:- -quality 84 Resources/System/record-black.jpg
//     ./record pearl 1500 | magick ppm:- -quality 84 Resources/System/record-pearl.jpg
//     ./record lens 256 | magick ppm:- Resources/System/lens.png
//     ./record water 768 | magick ppm:- -quality 90 Resources/System/water.jpg
//     ./record waves 512 | magick ppm:- Resources/System/waves.png

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <string_view>
#include <thread>
#include <vector>

namespace {
// How much of the record's radius the picture shows, which is all that the sheet does, and where its label ends.
constexpr double shown = 0.75;
constexpr double label = 0.15;
constexpr int layers = 48;
constexpr double spread = 0.3;

struct Light {
    double red = 0, green = 0, blue = 0;
};

Light operator+(Light a, Light b) {
    return {a.red + b.red, a.green + b.green, a.blue + b.blue};
}

Light operator*(Light a, Light b) {
    return {a.red * b.red, a.green * b.green, a.blue * b.blue};
}

Light operator*(Light a, double much) {
    return {a.red * much, a.green * much, a.blue * much};
}

Light of(unsigned rgb) {
    const auto part = [&](int shift) { return std::pow(((rgb >> shift) & 0xff) / 255.0, 2.2); };
    return {part(16), part(8), part(0)};
}

double smooth(double from, double to, double value) {
    value = std::clamp((value - from) / (to - from), 0.0, 1.0);
    return value * value * (3 - 2 * value);
}

double bell(double value, double width) {
    return std::exp(-value * value / (width * width));
}

double noise(double value) {
    const auto at = [](double place) {
        const double wave = std::sin(place * 127.1) * 43758.5453;
        return wave - std::floor(wave);
    };
    const double place = std::floor(value);
    const double part = smooth(0, 1, value - place);
    return at(place) * (1 - part) + at(place + 1) * part;
}

// The grooves shine where they are across a light, so each one is a wedge that opens from the middle, at both sides.
Light wedges(double angle) {
    const auto wedge = [&](double at, double narrow) { return std::pow(std::abs(std::cos(angle - at)), narrow); };
    static const Light ground = of(0x2a1038) * 0.1, ember = of(0xff4a3d), glow = of(0xffc48a), rose = of(0xe0186c),
                       violet = of(0x6a2cf0), sky = of(0x3f8cff), pink = of(0xff2d78);
    return ground + ember * (2.9 * wedge(0.52, 26)) + glow * (3.4 * wedge(0.6, 190)) +
           rose * (1.9 * wedge(0.86, 20)) + violet * (2 * wedge(1.92, 26)) + sky * (2.4 * wedge(2.12, 150)) +
           pink * (0.8 * wedge(2.62, 40));
}

Light record(double radius, double angle, bool pearl) {
    const Light light = wedges(angle);
    const double fine = 0.72 + 0.28 * std::sin(radius * 640 + 6 * noise(angle * 2 + radius * 9));
    const double song = 1 - 0.75 * bell(std::fmod(radius * 7.3, 1.0) - 0.5, 0.03);
    const double groove = (0.55 + 0.9 * noise(radius * 58)) * (0.55 + 0.9 * noise(radius * 17 + 3));
    if (!pearl) {
        return light * (fine * song * groove);
    }
    // The light tints it, where the black one shines.
    const double most = std::max({light.red, light.green, light.blue});
    const double tint = 1 - std::exp(-0.62 * most * (0.7 + 0.3 * groove));
    const double shade = (0.62 + 0.38 * fine) * (0.55 + 0.45 * song) * (0.8 + 0.18 * std::min(groove, 1.3));
    return Light{0.93, 0.92, 0.95} * ((1 - tint) * shade) + light * (tint * 1.05 / most * (0.7 + 0.3 * fine));
}

// From red to violet, which together are white.
Light spectrum(double part) {
    return {bell(part - 0.12, 0.24) + 0.35 * bell(part - 1, 0.16), bell(part - 0.48, 0.22), bell(part - 0.86, 0.24)};
}

const Light whole = [] {
    Light sum;
    for (int i = 0; i < layers; ++i) {
        sum = sum + spectrum((i + 0.5) / layers);
    }
    return Light{1 / sum.red, 1 / sum.green, 1 / sum.blue};
}();

Light lightAt(double x, double y, bool pearl) {
    const double radius = std::hypot(x, y) * shown;
    const double angle = std::atan2(y, x);
    // It is sharp by the label.
    const double amount = spread * smooth(label + 0.04, 0.95, radius);
    Light sum;
    for (int i = 0; i < layers; ++i) {
        const double part = (i + 0.5) / layers;
        const double along = (std::pow(part, 1.5) - 0.35) * amount;
        sum = sum + record(radius * (1 + 0.9 * along), angle + 2.1 * along, pearl) * spectrum(part);
    }
    sum = sum * whole;
    // The pearl is as light as it can be already.
    const auto shine = [&](double value) { return std::pow(pearl ? value : 1 - std::exp(-1.1 * value), 1 / 2.2); };
    return {shine(sum.red), shine(sum.green), shine(sum.blue)};
}

// The wedges as bands, side by side, which is what they are far from the middle.
Light waterAt(double x, double y) {
    const Light light =
        wedges(0.55 + 1.9 * x + 1.4 * y + 0.3 * std::sin(2.3 * y - 0.9 * x + 0.8) + 0.16 * std::sin(4.1 * x - 1.7 * y));
    // Never as dark as the record, nor as white: it shines in its own color.
    static const Light deep = of(0x4a1245);
    const Light all = light + deep;
    const double most = std::max({all.red, all.green, all.blue});
    const Light shown = all * ((1 - std::exp(-1.1 * most)) / most);
    return {std::pow(shown.red, 1 / 2.2), std::pow(shown.green, 1 / 2.2), std::pow(shown.blue, 1 / 2.2)};
}

// As the lens, with the slope of waves that cross one another, and in blue how much they shine, which is where they meet.
Light slopeAt(double x, double y) {
    double across = 0, down = 0, meet = 0;
    double bentX = x, bentY = y;
    // Each one is bent by those before it, so that none is straight.
    double often = 8, high = 1, angle = 0.4;
    for (int i = 0; i < 7; ++i) {
        const double to = std::cos(angle), under = std::sin(angle);
        const double at = (to * bentX + under * bentY) * often + 1.7 * i;
        const double slope = high * std::cos(at);
        across += to * slope;
        down += under * slope;
        meet += high * std::sin(at);
        bentX += 0.5 * to * slope / often;
        bentY += 0.5 * under * slope / often;
        often *= 1.38;
        high *= 0.82;
        angle += 2.2;
    }
    const double shine = std::pow(1 - std::min(std::abs(meet) / 2.6, 1.0), 2.2);
    return {(128 + 127 * std::clamp(across / 2.4, -1.0, 1.0)) / 255, (128 + 127 * std::clamp(down / 2.4, -1.0, 1.0)) / 255,
            0.72 + 0.28 * shine};
}

// In red and green, how much of the bend each point takes across and down, where one half is none.
Light bendAt(double x, double y) {
    const double radius = std::hypot(x, y);
    const double angle = std::atan2(y, x);
    const double much = smooth(0.12, 1.1, radius);
    const double round = much * (0.75 + 0.25 * std::cos(2 * angle + 0.6));
    const double out = much * 0.45 * std::cos(3 * angle + radius * 2.4);
    const double across = std::cos(angle) * out - std::sin(angle) * round;
    const double down = std::sin(angle) * out + std::cos(angle) * round;
    return {(128 + 127 * std::clamp(across, -1.0, 1.0)) / 255, (128 + 127 * std::clamp(down, -1.0, 1.0)) / 255, 1};
}
} // namespace

int main(int count, char **words) {
    if (count != 3) {
        return 1;
    }
    const std::string_view what = words[1];
    const int side = std::atoi(words[2]);
    std::vector<unsigned char> pixels(size_t(side) * side * 3);
    const int threads = std::max(1u, std::thread::hardware_concurrency());
    std::vector<std::jthread> work;
    for (int first = 0; first < threads; ++first) {
        work.emplace_back([&, first] {
            for (int row = first; row < side; row += threads) {
                for (int column = 0; column < side; ++column) {
                    const double x = 2 * (column + 0.5) / side - 1;
                    const double y = 2 * (row + 0.5) / side - 1;
                    const Light light = what == "lens"    ? bendAt(x, y)
                                        : what == "waves" ? slopeAt(x, y)
                                        : what == "water" ? waterAt(x, y)
                                                          : lightAt(x, y, what == "pearl");
                    auto *pixel = &pixels[(size_t(row) * side + column) * 3];
                    int i = 0;
                    for (const double part : {light.red, light.green, light.blue}) {
                        pixel[i++] = (unsigned char)std::lround(std::clamp(part, 0.0, 1.0) * 255);
                    }
                }
            }
        });
    }
    work.clear();
    std::printf("P6\n%d %d\n255\n", side, side);
    std::fwrite(pixels.data(), 1, pixels.size(), stdout);
}
