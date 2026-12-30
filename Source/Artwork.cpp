#include "Artwork.h"
#include "App.h"
#include "Cells.h"
#include "Scene/BlurFilter.h"
#include "Scene/ColorMatrixFilter.h"
#include "Scene/ImageContent.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;

namespace music {
namespace {
// How far before its end a picture of this side begins to take the color, and to blur.
double reachOf(double side) {
    return std::clamp(side * 0.385, 170.0, 300.0);
}

// Of that, what blurs.
constexpr double blurPart = 0.59;

double blurReachOf(double side) {
    return reachOf(side) * blurPart;
}

// How far after its end the color is all that it will be.
constexpr double usualBeyond = 110;

// How far before the words that go over a video it begins to be dark and blurred for them.
constexpr double wordsReach = 200;
// And how much of that is there: the video goes on under them.
constexpr double wordsDepth = 0.82;

// The seconds without a frame after which a video goes on from where it was seen.
constexpr double mostFilmGap = 0.3;
// The seconds with the same picture after which a video that plays is opened again.
constexpr double mostFilmStuck = 2;
// What a video becomes behind the words. White, at this light, still leaves them more than four times as bright.
constexpr float glowLight = 0.38f;
constexpr float glowSaturation = 1.5f;
constexpr double glowBlur = 48;
// That of the picture where it ends.
constexpr double usualBlur = 18;
// That of BackgroundExtensionView.
constexpr double mirrorsBlur = 10;
// What is blurred of a video is drawn this many times smaller, and enlarged. It looks the same and costs far less.
constexpr double shrink = 4;

// Of whole pixels: enlarged, half of one would be a line along the edge.
lightmorph::Size shrunk(lightmorph::Size size, double displayScale) {
    const double pixels = std::max(1.0, displayScale);
    const auto whole = [&](double length) { return std::max(1.0, std::ceil(length / shrink * pixels)) / pixels; };
    return {whole(size.width), whole(size.height)};
}

std::shared_ptr<lightmorph::Filter> glowColors() {
    lightmorph::ColorMatrix light;
    light.m11 = light.m22 = light.m33 = glowLight;
    auto filter = std::make_shared<lightmorph::ColorMatrixFilter>();
    filter->setColorMatrix(concat(lightmorph::ColorMatrix::saturation(glowSaturation), light));
    return filter;
}

// One of 4:3 would lose too much to fill a window.
bool isWide(const std::shared_ptr<const Image> &film) {
    return film && film->size().width >= film->size().height * 1.5;
}

Color fromHSL(double hue, double saturation, double lightness) {
    const auto channel = [&](double offset) {
        const double k = std::fmod(offset + hue * 12, 12);
        const double a = saturation * std::min(lightness, 1 - lightness);
        return float(lightness - a * std::max(-1.0, std::min({k - 3, 9 - k, 1.0})));
    };
    return {channel(0), channel(8), channel(4)};
}

double luminance(const Color &color) {
    const auto parts = color.components();
    const auto linear = [](double value) {
        return value <= 0.04045 ? value / 12.92 : std::pow((value + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * linear(parts.red) + 0.7152 * linear(parts.green) + 0.0722 * linear(parts.blue);
}

// Three times the mean of what is around is as good as a Gaussian.
void smooth(std::vector<uint8_t> &pixels, size_t start, size_t count, size_t step, std::ptrdiff_t radius) {
    std::vector<uint8_t> line(count);
    for (int pass = 0; pass < 3; ++pass) {
        for (size_t i = 0; i < count; ++i) {
            line[i] = pixels[start + i * step];
        }
        const auto at = [&](std::ptrdiff_t i) {
            return int(line[size_t(std::clamp<std::ptrdiff_t>(i, 0, std::ptrdiff_t(count) - 1))]);
        };
        int sum = 0;
        for (std::ptrdiff_t i = -radius; i <= radius; ++i) {
            sum += at(i);
        }
        for (size_t i = 0; i < count; ++i) {
            pixels[start + i * step] = uint8_t(sum / (2 * radius + 1));
            sum += at(std::ptrdiff_t(i) + radius + 1) - at(std::ptrdiff_t(i) - radius);
        }
    }
}

class DimmedSource final : public lightmorph::ImageSource {
    public:
    explicit DimmedSource(std::vector<uint8_t> pixels) : pixels_(std::move(pixels)) {}

    lightmorph::Size pixelSize() const override {
        return {double(dimmedSide), double(dimmedSide)};
    }

    bool rasterize(size_t width, size_t height, lightmorph::Size size, std::vector<uint8_t> &pixels) const override {
        if (size != pixelSize() || width < dimmedSide || height < dimmedSide) {
            return false;
        }
        pixels.assign(width * height * 4, 0);
        for (size_t y = 0; y < dimmedSide; ++y) {
            const auto row = pixels_.begin() + std::ptrdiff_t(y * dimmedSide * 4);
            std::copy(row, row + dimmedSide * 4, pixels.begin() + std::ptrdiff_t(y * width * 4));
        }
        return true;
    }

    bool isOpaque() const override {
        return true;
    }

    private:
    std::vector<uint8_t> pixels_;
};

} // namespace

// The video and its mirror images at both sides and below, blurred as one, as BackgroundExtensionView has them. That
// one replays the picture for each at its whole size, which a video cannot afford 30 times a second.
class Artwork::Mirrors final : public View {
    public:
    void install() {
        setHidden(true);
        setClipsToBounds(true);
        const auto blur = std::make_shared<lightmorph::BlurFilter>();
        blur->setRadius(mirrorsBlur / shrink);
        blur->setHardEdges(true);
        layer()->setFilters({blur});
        for (size_t i = 0; i < copies_.size(); ++i) {
            copies_[i] = std::make_shared<View>();
            copies_[i]->setClipsToBounds(true);
            copies_[i]->setTransform(lightmorph::Transform3D::scale(i % 3 == 1 ? 1 : -1, i < 3 ? 1 : -1));
            images_[i] = std::make_shared<ImageView>();
            images_[i]->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
            copies_[i]->addSubview(images_[i]);
            addSubview(copies_[i]);
        }
    }

    void setImage(const std::shared_ptr<const Image> &image) {
        for (const auto &view : images_) {
            view->setImage(image);
        }
    }

    // `film` is in the picture, and the picture where `seen` is.
    void place(lightmorph::Rect seen, lightmorph::Rect picture, lightmorph::Rect film) {
        const auto small = shrunk(seen.size, traitCollection().displayScale);
        const double x = small.width / seen.size.width;
        const double y = small.height / seen.size.height;
        setBounds({0, 0, small.width, small.height});
        setCenter({seen.origin.x + seen.size.width / 2, seen.origin.y + seen.size.height / 2});
        setTransform(lightmorph::Transform3D::scale(1 / x, 1 / y));
        const double left = picture.origin.x - seen.origin.x;
        const auto [width, height] = picture.size;
        for (size_t i = 0; i < copies_.size(); ++i) {
            const auto column = double(i % 3);
            copies_[i]->setBounds({0, 0, width * x, height * y});
            copies_[i]->setCenter({(left + width * (column - 0.5)) * x, height * (i < 3 ? 0.5 : 1.5) * y});
            copies_[i]->setHidden(
                (i % 3 == 0 && left <= 0) || (i % 3 == 2 && left + width >= seen.size.width) ||
                (i >= 3 && height >= seen.size.height)
            );
            images_[i]->setFrame(
                {film.origin.x * x, film.origin.y * y, film.size.width * x, film.size.height * y}
            );
        }
    }

    private:
    std::array<std::shared_ptr<View>, 6> copies_;
    std::array<std::shared_ptr<ImageView>, 6> images_;
};

// The video again. It comes after its player among the subviews, and so it takes each picture, also for the mirror
// images, in the same update: one later, all of the window would be drawn twice for each.
class Artwork::Glow final : public ImageView {
    public:
    Glow(std::shared_ptr<MediaPlayer> player, std::shared_ptr<Mirrors> mirrors)
        : player_(std::move(player)), mirrors_(std::move(mirrors)) {}

    protected:
    bool advanceAnimations(double timestamp) override {
        setImage(player_->frame());
        mirrors_->setImage(image());
        return ImageView::advanceAnimations(timestamp) || player_->isPlaying() || player_->isWaiting();
    }

    private:
    std::shared_ptr<MediaPlayer> player_;
    std::shared_ptr<Mirrors> mirrors_;
};

namespace {
Color byStyle(Color light, Color dark) {
    return Color::dynamic([light, dark](const TraitCollection &traits) {
        return traits.userInterfaceStyle == UserInterfaceStyle::Dark ? dark : light;
    });
}
} // namespace

Shades shadesOf(std::span<const uint8_t> pixels) {
    double sums[3] = {};
    for (size_t i = 0; i + 3 < pixels.size(); i += 4) {
        for (size_t channel = 0; channel < 3; ++channel) {
            sums[channel] += pixels[i + 2 - channel];
        }
    }
    const double count = std::max(1.0, double(pixels.size() / 4)) * 255;
    const double r = sums[0] / count;
    const double g = sums[1] / count;
    const double b = sums[2] / count;
    const double most = std::max({r, g, b});
    const double range = most - std::min({r, g, b});
    const double lightness = most - range / 2;
    const double saturation = range > 0 ? range / (1 - std::abs(2 * lightness - 1)) : 0;
    double hue = 0;
    if (range > 0) {
        hue = most == r ? std::fmod((g - b) / range + 6, 6) : most == g ? (b - r) / range + 2 : (r - g) / range + 4;
        hue /= 6;
    }
    // Dark enough for white words, whatever the hue.
    double depth = std::clamp(lightness * (0.45 + 0.25 * saturation), 0.08, 0.26);
    while (luminance(fromHSL(hue, saturation, depth)) > 0.075) {
        depth *= 0.95;
    }
    const double tint = std::clamp((saturation - 0.2) * 2.5, 0.0, 1.0);
    return {
        byStyle(fromHSL(hue, saturation * 0.7, 0.9), fromHSL(hue, saturation, depth)),
        byStyle(fromHSL(hue, saturation, 0.12), fromHSL(hue, 1, 1 - 0.07 * tint)),
    };
}

std::vector<uint8_t> meltedPicture(std::span<const uint8_t> cover, size_t width, size_t height) {
    const size_t stride = width * 4;
    if (width == 0 || cover.size() != stride * width || height < width || height > 2 * width) {
        return {};
    }
    // Its mirror image follows it.
    std::vector<uint8_t> result(stride * height);
    for (size_t y = 0; y < height; ++y) {
        const auto row = cover.subspan((y < width ? y : 2 * width - 1 - y) * stride, stride);
        std::copy(row.begin(), row.end(), result.begin() + std::ptrdiff_t(y * stride));
    }
    // The measures of the player of a phone, whose picture is this wide.
    constexpr double phone = 495;
    const double scale = double(width) / phone;
    // All of the blur is there where the mirror image begins, or it would show.
    const double end = double(width);
    const double reach = reachOf(phone) * scale;
    const double blur = blurReachOf(phone) * scale;
    const auto radius = std::ptrdiff_t(18 * scale);
    const auto first = size_t(end - blur);
    auto blurred = result;
    for (size_t channel = 0; channel < 3; ++channel) {
        for (size_t y = first; y < height; ++y) {
            smooth(blurred, y * stride + channel, width, 4, radius);
        }
        for (size_t x = 0; x < width; ++x) {
            smooth(blurred, first * stride + x * 4 + channel, height - first, stride, radius);
        }
    }
    TraitCollection dark;
    dark.userInterfaceStyle = UserInterfaceStyle::Dark;
    const auto back = shadesOf(cover.subspan(width * 5 / 8 * stride)).back.components(dark);
    const double color[] = {back.blue * 255, back.green * 255, back.red * 255};
    for (size_t y = size_t(end - reach); y < height; ++y) {
        const double soft = std::clamp((double(y) - (end - blur)) / blur, 0.0, 1.0);
        const double t = std::clamp((double(y) - (end - reach)) / (reach + usualBeyond * scale), 0.0, 1.0);
        const double shade = 0.85 * t * t * (3 - 2 * t);
        for (size_t i = y * stride; i < (y + 1) * stride; ++i) {
            if (i % 4 < 3) {
                const double picture = result[i] + (blurred[i] - result[i]) * soft * (2 - soft);
                result[i] = uint8_t(std::lround(picture + (color[i % 4] - picture) * shade));
            }
        }
    }
    return result;
}

double barsOf(std::span<const uint8_t> pixels, size_t width, double part) {
    const size_t stride = width * 4;
    const size_t height = stride ? pixels.size() / stride : 0;
    const auto isBlack = [&](size_t y) {
        const auto row = pixels.subspan(y * stride, stride);
        size_t sum = 0;
        for (size_t i = 0; i < stride; ++i) {
            sum += i % 4 < 3 ? row[i] : 0;
        }
        return sum < 10 * 3 * width;
    };
    const auto most = size_t(double(height) * part);
    size_t above = 0;
    size_t below = 0;
    while (above < most && isBlack(above)) {
        ++above;
    }
    while (below < most && isBlack(height - 1 - below)) {
        ++below;
    }
    // A dark place is not as dark at both sides.
    if (above < 3 || above == most || std::max(above, below) - std::min(above, below) > 2) {
        return 0;
    }
    // And the row that is half a bar.
    return double(std::max(above, below) + 1) / double(height);
}

bool hasBarsBeside(std::span<const uint8_t> pixels, size_t width) {
    const size_t height = width ? pixels.size() / (width * 4) : 0;
    std::vector<uint8_t> turned(width * height * 4);
    for (size_t i = 0; i < width * height; ++i) {
        std::copy_n(pixels.begin() + std::ptrdiff_t(i * 4), 4, turned.begin() + std::ptrdiff_t((i % width * height + i / width) * 4));
    }
    // One for a phone leaves a third at each side.
    return barsOf(turned, height, 0.45) > 0;
}

Blank blankOf(std::span<const uint8_t> pixels, size_t width) {
    const size_t height = width ? pixels.size() / (width * 4) : 0;
    if (height == 0) {
        return {};
    }
    // What a JPEG changes of a color.
    constexpr int noise = 12;
    size_t same = 0;
    while (same < width * height && std::abs(pixels[same * 4] - pixels[0]) < noise &&
           std::abs(pixels[same * 4 + 1] - pixels[1]) < noise && std::abs(pixels[same * 4 + 2] - pixels[2]) < noise) {
        ++same;
    }
    const double part = double(same / width) / double(height);
    if (part < 0.25 || part > 0.9) {
        return {};
    }
    const Color back(float(pixels[2]) / 255, float(pixels[1]) / 255, float(pixels[0]) / 255);
    return {part, luminance(back) > 0.3 ? Color::black() : Color::white()};
}

std::vector<uint8_t> dimmedPicture(std::span<const uint8_t> pixels, size_t width) {
    if (width < dimmedSide || pixels.size() != width * width * 4) {
        return {};
    }
    std::vector<uint8_t> result(dimmedSide * dimmedSide * 4, 255);
    for (size_t i = 0; i < dimmedSide * dimmedSide; ++i) {
        const size_t left = i % dimmedSide * width / dimmedSide;
        const size_t right = (i % dimmedSide + 1) * width / dimmedSide;
        const size_t top = i / dimmedSide * width / dimmedSide;
        const size_t bottom = (i / dimmedSide + 1) * width / dimmedSide;
        double color[3] = {};
        for (size_t y = top; y < bottom; ++y) {
            for (size_t x = left; x < right; ++x) {
                for (size_t channel = 0; channel < 3; ++channel) {
                    color[channel] += pixels[(y * width + x) * 4 + channel];
                }
            }
        }
        for (auto &channel : color) {
            channel /= double((right - left) * (bottom - top)) * 255;
        }
        // The material's recipe: more color, and then most of it turns into a dark gray of its lightness.
        const double light = 0.0722 * color[0] + 0.7152 * color[1] + 0.2126 * color[2];
        const double gray = ((light * 0.14 + 0.16) * light + 0.10) * light + 0.03;
        for (size_t channel = 0; channel < 3; ++channel) {
            const double vivid = std::clamp(light + (color[channel] - light) * 1.5, 0.0, 1.0);
            result[i * 4 + channel] = uint8_t(std::lround((vivid + (gray - vivid) * 0.88) * 255));
        }
    }
    for (size_t channel = 0; channel < 3; ++channel) {
        for (size_t i = 0; i < dimmedSide; ++i) {
            smooth(result, i * dimmedSide * 4 + channel, dimmedSide, 4, 2);
        }
        for (size_t i = 0; i < dimmedSide; ++i) {
            smooth(result, i * 4 + channel, dimmedSide, dimmedSide * 4, 2);
        }
    }
    return result;
}

std::shared_ptr<Backdrop> Backdrop::create() {
    auto view = std::make_shared<Backdrop>();
    view->setClipsToBounds(true);
    view->setUserInteractionEnabled(false);
    view->picture_ = std::make_shared<ImageView>();
    view->picture_->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
    view->addSubview(view->picture_);
    return view;
}

void Backdrop::setURL(const std::string &url) {
    if (url == url_) {
        return;
    }
    url_ = url;
    if (url.empty()) {
        picture_->setImage(nullptr);
        return;
    }
    const auto weak = std::weak_ptr(std::static_pointer_cast<Backdrop>(shared_from_this()));
    Engine::shared().picture(smallCover(url), [weak, url](std::shared_ptr<const Image> image) {
        const auto view = weak.lock();
        if (!view || view->url_ != url) {
            return;
        }
        std::vector<uint8_t> pixels;
        const auto size = image ? image->pixelSize() : lightmorph::Size{};
        if (size.width != size.height || !image ||
            !image->source()->rasterize(size_t(size.width), size_t(size.height), size, pixels) ||
            (pixels = dimmedPicture(pixels, size_t(size.width))).empty()) {
            view->picture_->setImage(nullptr);
            return;
        }
        view->picture_->setImage(Image::fromSource(std::make_shared<DimmedSource>(std::move(pixels))));
    });
}

void Backdrop::layoutSubviews() {
    View::layoutSubviews();
    picture_->setFrame({0, 0, bounds().size.width, bounds().size.height});
}

std::shared_ptr<Artwork> Artwork::create() {
    auto view = std::make_shared<Artwork>();
    view->setUserInteractionEnabled(false);
    view->setClipsToBounds(true);
    view->picture_ = std::make_shared<ImageView>();
    view->picture_->layer()->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
    view->picture_->setClipsToBounds(true);
    view->extension_ = BackgroundExtensionView::create(view->picture_);
    view->extension_->setAutomaticallyPlacesContentView(false);
    view->stage_ = std::make_shared<View>();
    view->stage_->setClipsToBounds(true);
    view->stage_->addSubview(view->extension_);
    view->mask_->setCompositesInParent(false);
    view->sidesMask_->setStartPoint({0, 0.5});
    view->sidesMask_->setEndPoint({1, 0.5});
    view->mask_->addSublayer(view->sidesMask_);
    view->stage_->layer()->addSublayer(view->mask_);
    view->blur_->setRadius(usualBlur);
    view->blur_->setMask(view->mask_);
    view->blur_->setNormalizesEdges(true);
    view->stage_->layer()->setFilters({view->blur_});
    view->addSubview(view->stage_);
    view->shade_ = GradientView::create(Gradient::linear({{Color::clear(), 0}, {Color::clear(), 1}}));
    view->addSubview(view->shade_);
    view->sides_ = GradientView::create(Gradient::linear({{Color::clear(), 0}, {Color::clear(), 1}}));
    view->addSubview(view->sides_);
    return view;
}

void Artwork::setURL(const std::string &url) {
    if (url == url_) {
        return;
    }
    url_ = url;
    waits_ = false;
    if (url.empty()) {
        take(nullptr);
        return;
    }
    waits_ = bounds().size.width <= 0;
    if (waits_) {
        // layoutSubviews() asks for it, as it is known then how large a copy it takes.
        return;
    }
    const auto weak = std::weak_ptr(std::static_pointer_cast<Artwork>(shared_from_this()));
    const double pixels = side_ * traitCollection().displayScale;
    const auto large = pixels > 1500 ? largestCover(url) : pixels > 640 ? largeCover(url) : url;
    Engine::shared().picture(large, [weak, url, large](std::shared_ptr<const Image> image) {
        const auto view = weak.lock();
        if (!view || view->url_ != url) {
            return;
        }
        if (image || large == url) {
            view->take(image);
            return;
        }
        // Not every cover has a larger copy.
        Engine::shared().picture(url, [weak, url](std::shared_ptr<const Image> image) {
            if (const auto view = weak.lock(); view && view->url_ == url) {
                view->take(image);
            }
        });
    });
}

void Artwork::take(const std::shared_ptr<const Image> &image) {
    Shades shades{Color::systemBackground(), Color::label()};
    std::vector<uint8_t> pixels;
    const auto size = image ? image->pixelSize() : lightmorph::Size{};
    const auto width = size_t(size.width);
    const auto height = size_t(size.height);
    if (width * height > 0 && image->source()->rasterize(width, height, size, pixels) &&
        pixels.size() == width * height * 4) {
        // Its lower part, which is what goes on below.
        shades = shadesOf(std::span<const uint8_t>(pixels).subspan(height * 5 / 8 * width * 4));
    }
    picture_->setImage(image);
    // That of the video stays while it is there.
    if (!showsFilm_ || !filmShades_) {
        setShades(shades);
    }
}

void Artwork::setShades(const Shades &shades) {
    back_ = shades.back;
    updateShade();
    if (shadesChanged_) {
        shadesChanged_(shades);
    }
}

void Artwork::setFilm(const std::string &file, const std::string &still) {
    if (file == filmFile_) {
        return;
    }
    filmFile_ = file;
    filmStill_ = still;
    filmFrame_ = nullptr;
    filmStuck_ = 0;
    if (const auto old = std::exchange(film_, nullptr)) {
        old->player()->pause();
        // All that the color of the video covered is there before it fades.
        filmCovers_ = false;
        std::exchange(mirrors_, nullptr)->removeFromSuperview();
        View::performWithoutAnimation([this] { placeStage(); });
        showsFilm_ = false;
        const auto glow = std::exchange(glow_, nullptr);
        View::animate(
            0.4,
            [&] {
                old->setAlpha(0);
                glow->setAlpha(0);
                updateVeils();
                if (filmChanged_) {
                    filmChanged_();
                }
                setNeedsLayout();
                layoutIfNeeded();
            },
            [old, glow](bool) {
                old->removeFromSuperview();
                glow->removeFromSuperview();
            }
        );
    }
    if (file.empty()) {
        return;
    }
    filmBars_ = 0;
    filmTime_ = 0;
    filmShades_.reset();
    filmKnown_ = still.empty();
    if (!still.empty()) {
        const auto weak = std::weak_ptr(std::static_pointer_cast<Artwork>(shared_from_this()));
        Engine::shared().picture(still, [weak, file](const std::shared_ptr<const Image> &image) {
            const auto view = weak.lock();
            std::vector<uint8_t> pixels;
            const auto size = image ? image->pixelSize() : lightmorph::Size{};
            if (view && view->filmFile_ == file) {
                view->filmKnown_ = true;
                view->setNeedsAnimationUpdate();
            }
            if (view && view->filmFile_ == file && image &&
                image->source()->rasterize(size_t(size.width), size_t(size.height), size, pixels)) {
                if (view->needsWideFilm_ && hasBarsBeside(pixels, size_t(size.width))) {
                    view->setFilm({});
                    return;
                }
                view->filmBars_ = barsOf(pixels, size_t(size.width));
                view->setNeedsLayout();
                if (view->keepsColor_) {
                    // Its lower part, as of a picture, without the bar.
                    const double seen = 1 - 2 * view->filmBars_;
                    const auto first = size_t(size.height * (view->filmBars_ + seen * 5 / 8));
                    const auto last = size_t(size.height * (view->filmBars_ + seen));
                    const size_t row = size_t(size.width) * 4;
                    view->filmShades_ = shadesOf(std::span<const uint8_t>(pixels).subspan(first * row, (last - first) * row));
                    if (view->showsFilm_) {
                        View::animate(0.4, [&] { view->setShades(*view->filmShades_); });
                    }
                }
            }
        });
    }
    const auto player = MediaPlayer::open(file);
    player->setMuted(true);
    film_ = PlayerView::create(player);
    film_->setControlsStyle(PlayerControlsStyle::None);
    film_->setAllowsFullScreen(false);
    film_->setFillsBounds(true, false);
    film_->setAccessibilityElementsHidden(true);
    film_->setAlpha(0);
    picture_->addSubview(film_);
    mirrors_ = std::make_shared<Mirrors>();
    mirrors_->install();
    stage_->insertSubview(mirrors_, 0);
    glow_ = std::make_shared<Glow>(player, mirrors_);
    player->addObserver(glow_, [glow = glow_.get()] { glow->setNeedsAnimationUpdate(); });
    glow_->layer()->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
    glow_->setClipsToBounds(true);
    glow_->setAlpha(0);
    const auto blur = std::make_shared<lightmorph::BlurFilter>();
    blur->setRadius(glowBlur * part() / shrink);
    blur->setHardEdges(true);
    glow_->layer()->setFilters({blur, glowColors()});
    glowMask_ = std::make_shared<lightmorph::GradientLayer>();
    glowSidesMask_ = std::make_shared<lightmorph::GradientLayer>();
    glowSidesMask_->setStartPoint({0, 0.5});
    glowSidesMask_->setEndPoint({1, 0.5});
    glowMask_->addSublayer(glowSidesMask_);
    glow_->layer()->setMask(glowMask_);
    addSubview(glow_);
    setNeedsLayout();
    if (filmPlays_) {
        player->play();
    }
    setNeedsAnimationUpdate();
}

std::pair<std::shared_ptr<const Image>, double> Artwork::still() const {
    const auto frame = showsFilm_ ? film_->player()->frame() : nullptr;
    return frame ? std::pair(frame, filmBars_) : std::pair(picture_->image(), 0.0);
}

void Artwork::setFilmPlays(bool plays) {
    if (filmPlays_ == plays) {
        return;
    }
    filmPlays_ = plays;
    if (film_) {
        plays ? film_->player()->play() : film_->player()->pause();
        setNeedsAnimationUpdate();
    }
}

void Artwork::setNeedsWideFilm(bool needs) {
    if (std::exchange(needsWideFilm_, needs) != needs && needs && showsFilm_ && !isWide(film_->player()->frame())) {
        setFilm({});
    }
}

void Artwork::setBare(bool bare) {
    if (std::exchange(bare_, bare) == bare) {
        return;
    }
    uncovered_ = true;
    View::performWithoutAnimation([this] {
        setNeedsLayout();
        layoutIfNeeded();
    });
    const auto weak = std::weak_ptr(std::static_pointer_cast<Artwork>(shared_from_this()));
    View::animate(0.45, [this] { updateVeils(); }, [weak](bool) {
        if (const auto view = weak.lock(); view && !view->bare_) {
            view->uncovered_ = false;
            view->setNeedsLayout();
        }
    });
}

void Artwork::updateVeils() {
    const bool melts = showsFilm_ && !keepsColor_;
    if (glow_) {
        glow_->setAlpha(melts && !bare_ ? 1 : 0);
    }
    for (const auto &view : {shade_, sides_}) {
        view->setAlpha(melts || (showsFilm_ && bare_) ? 0 : 1);
    }
}

// A phone can stop giving the pictures of a video, as when the app comes back or something else takes the sound.
void Artwork::checkFilm(double timestamp) {
    // Only what passes between frames: nothing is drawn while the app is out of sight.
    const double passed = std::clamp(timestamp - std::exchange(filmSeen_, timestamp), 0.0, 0.1);
    const auto *frame = film_->player()->frame().get();
    if (std::exchange(filmFrame_, frame) != frame || !filmPlays_ || !showsFilm_) {
        filmStuck_ = 0;
    } else if ((filmStuck_ += passed) > mostFilmStuck) {
        const auto file = std::exchange(filmFile_, {});
        setFilm(file, std::string(filmStill_));
    }
}

bool Artwork::advanceAnimations(double timestamp) {
    if (film_) {
        // Its time goes on while the window is not drawn, and the player would show all that was missed at once.
        const auto &player = film_->player();
        if (player->currentTime() - filmTime_ > mostFilmGap) {
            player->seek(filmTime_);
        }
        filmTime_ = player->currentTime();
    }
    const bool pending = View::advanceAnimations(timestamp);
    if (!film_ || !window()) {
        return pending;
    }
    const auto &player = film_->player();
    if (!player->error().empty()) {
        setFilm({});
        return true;
    }
    if (!showsFilm_ && player->frame() && needsWideFilm_ && !isWide(player->frame())) {
        setFilm({});
        return true;
    }
    if (!showsFilm_ && player->frame() && (filmKnown_ || !needsWideFilm_)) {
        showsFilm_ = true;
        const auto weak = std::weak_ptr(std::static_pointer_cast<Artwork>(shared_from_this()));
        View::animate(
            0.4,
            [this] {
                film_->setAlpha(1);
                updateVeils();
                if (filmShades_) {
                    setShades(*filmShades_);
                }
                if (filmChanged_) {
                    filmChanged_();
                }
                setNeedsLayout();
                layoutIfNeeded();
            },
            [weak, film = std::weak_ptr(film_)](bool) {
                if (const auto view = weak.lock(); view && view->film_ && view->film_ == film.lock()) {
                    view->filmCovers_ = true;
                    view->placeStage();
                }
            }
        );
    }
    if (filmPlays_ && !player->isPlaying()) {
        // It ended.
        player->seek(0);
        player->play();
    }
    checkFilm(timestamp);
    return pending || filmPlays_;
}

void Artwork::setMetrics(double left, double side, double end, double depth, double filmEnd) {
    left_ = left;
    side_ = side;
    end_ = end;
    depth_ = depth;
    filmEnd_ = filmEnd;
    setNeedsLayout();
}

void Artwork::setEdge(const Edge &edge) {
    edge_ = edge;
    setNeedsLayout();
}

// A television has fewer points than the screen of a computer: what melts a video takes the same part of both.
double Artwork::part() const {
    const double height = bounds().size.height;
    return film_ && isOnTelevision() && height > 0 ? std::min(1.0, height / 1080) : 1;
}

double Artwork::reach() const {
    return edge_.inside > 0 ? edge_.inside : reachOf(side_) * part();
}

double Artwork::beyond() const {
    return edge_.inside > 0 ? edge_.outside : usualBeyond * part();
}

// Once the video is there, only where its own color does not cover the stage whole: its blur costs by its size.
void Artwork::placeStage() {
    const auto size = bounds().size;
    const double left = filmCovers_ ? std::max(0.0, std::floor(left_ - usualBeyond)) : 0;
    const double right = filmCovers_ ? std::min(size.width, std::ceil(left_ + side_ + beyond())) : size.width;
    const double height = filmCovers_ && !uncovered_ ? std::min(size.height, std::ceil(end() + beyond())) : size.height;
    const lightmorph::Rect shown{left, 0, right - left, height};
    stage_->setBounds(shown);
    stage_->setCenter({(left + right) / 2, height / 2});
    lightmorph::Rect picture{
        left_, -edge_.above, side_, showsFilm_ ? std::min(size.height, std::max(side_, end())) : side_
    };
    if (showsFilm_ && edge_.above > 0) {
        // A video is less high than a photo of that width: less of it has to be out of sight.
        picture.size.height = std::max(end() + beyond(), side_ * 9 / 16);
        picture.origin.y *= (picture.size.height - end()) / (side_ - end());
    }
    // One that the picture fills has no mirror images.
    const auto &extended = filmCovers_ ? picture : shown;
    extension_->setFrame(extended);
    picture_->setFrame({left_ - extended.origin.x, picture.origin.y - extended.origin.y, side_, picture.size.height});
    if (!film_) {
        return;
    }
    // All of its width is in sight, and its bars are not.
    const double hidden = std::max(0.0, -left_);
    const double bars = hiddenBars(picture.size.height);
    const lightmorph::Rect film{
        hidden, -bars, std::min(side_ - hidden, size.width), picture.size.height + 2 * bars
    };
    film_->setFrame(film);
    // Under a picture that reaches every edge nobody would see them.
    const bool whole = picture.origin.x <= shown.origin.x && picture.origin.x + picture.size.width >= right &&
                       picture.origin.y <= 0 && picture.origin.y + picture.size.height >= height;
    const bool mirrored = filmCovers_ && !whole;
    mirrors_->setHidden(!mirrored);
    if (mirrored) {
        mirrors_->place(shown, picture, film);
    }
}

void Artwork::layoutSubviews() {
    View::layoutSubviews();
    const auto size = bounds().size;
    if (size.width <= 0 || size.height <= 0) {
        return;
    }
    if (waits_) {
        setURL(std::exchange(url_, {}));
    }
    for (const auto &view : {shade_, sides_}) {
        view->setFrame({0, 0, size.width, size.height});
    }
    placeStage();
    if (film_) {
        const double above = hiddenBars(size.height);
        const double tall = size.height + 2 * above;
        const auto small = shrunk({size.width, tall}, traitCollection().displayScale);
        glow_->setBounds({0, 0, small.width, small.height});
        glow_->setCenter({size.width / 2, size.height / 2});
        glow_->setTransform(lightmorph::Transform3D::scale(size.width / small.width, tall / small.height));
        for (const auto &layer : {glowMask_, glowSidesMask_}) {
            layer->setBounds({0, 0, small.width, small.height});
            layer->setPosition({small.width / 2, small.height / 2});
        }
        // From one edge of the window to the other.
        glowMask_->setStartPoint({0.5, above / tall});
        glowMask_->setEndPoint({0.5, 1 - above / tall});
    }
    for (const auto &layer : {mask_, sidesMask_}) {
        layer->setBounds({0, 0, size.width, size.height});
        layer->setPosition({size.width / 2, size.height / 2});
    }
    blur_->setRadius(usualBlur * part());
    const double blur = reach() * blurPart;
    const double inside = edge_.inside > 0 ? edge_.left * blurPart : blur;
    const double begin = std::max(0.0, this->end() - blur) / size.height;
    const double end = std::min(1.0, this->end() / size.height);
    // What the color hides where it ends needs none.
    const bool blurs = !(uncovered_ && showsFilm_) && (edge_.inside <= 0 || edge_.outside > 0);
    // Under the dark copy of a video it is hardly seen, and a television would take a sixth of each frame for it.
    const bool filtered = !(showsFilm_ && isOnTelevision());
    if (stage_->layer()->filters().empty() == filtered) {
        stage_->layer()->setFilters(
            filtered ? std::vector<std::shared_ptr<lightmorph::Filter>>{blur_} : std::vector<std::shared_ptr<lightmorph::Filter>>{}
        );
    }
    // It grows slowly at first, or there is a line where the smallest details are lost.
    const float some = blurs ? 0.125f : 0;
    const float more = blurs ? 0.42f : 0;
    const float whole = blurs ? 1 : 0;
    mask_->setColors({{0, 0, 0, 0}, {0, 0, 0, some}, {0, 0, 0, more}, {0, 0, 0, whole}, {0, 0, 0, whole}});
    mask_->setLocations(
        std::vector<double>{begin, begin + (end - begin) * 0.5, begin + (end - begin) * 0.75, end, 1}
    );
    // Whole at each side that has something beyond it, and little by little while it begins to.
    const double right = left_ + side_;
    const auto beside = [&](double room) { return blurs ? float(std::clamp(room / 40, 0.0, 1.0)) : 0; };
    const float before = beside(left_);
    const float after = beside(size.width - right);
    sidesMask_->setColors(
        {{0, 0, 0, before}, {0, 0, 0, before * 0.42f}, {0, 0, 0, before * 0.125f}, {0, 0, 0, 0}, {0, 0, 0, 0},
         {0, 0, 0, after * 0.125f}, {0, 0, 0, after * 0.42f}, {0, 0, 0, after}}
    );
    const double start = left_ + inside;
    std::vector<double> places{
        start - blur, start - blur * 0.75, start - blur / 2, start, right - blur, right - blur / 2, right - blur / 4,
        right
    };
    for (auto &place : places) {
        place = std::clamp(place / size.width, 0.0, 1.0);
    }
    sidesMask_->setLocations(places);
    updateShade();
}

void Artwork::updateShade() {
    const auto size = bounds().size;
    if (size.width <= 0 || size.height <= 0) {
        return;
    }
    // Without a line where it begins or ends.
    constexpr int steps = 8;
    const auto shade = [this](double t) { return back_.withAlphaComponent(float(depth_ * t * t * (3 - 2 * t))); };
    const double reach = this->reach();
    const double beyond = this->beyond();
    const double begin = std::max(0.0, end() - reach);
    // One that ends out of sight has nothing to melt into.
    const double last = end() > size.height ? end() + beyond : std::min(size.height, end() + beyond);
    const double span = std::max(1.0, last - begin);
    Gradient::Stops stops{{shade(0), 0}};
    for (int i = 0; i <= steps; ++i) {
        const double t = double(i) / steps;
        stops.push_back({shade(t), std::min(1.0, (begin + span * t) / size.height)});
    }
    // The video's own color is whole where the fixed one lets some of what is under it be seen.
    const auto cut = [this](const std::shared_ptr<lightmorph::GradientLayer> &mask, const Gradient::Stops &stops) {
        std::vector<lightmorph::Color> colors;
        std::vector<double> places;
        for (const auto &stop : stops) {
            colors.push_back({0, 0, 0, std::min(1.0f, float(stop.color.components().alpha / depth_))});
            places.push_back(stop.location);
        }
        mask->setColors(std::move(colors));
        mask->setLocations(std::move(places));
    };
    if (glow_) {
        auto melted = stops;
#if defined(__linux__) && !defined(__ANDROID__)
        // A desktop can stretch the first row of a window over its title bar: without the lines of the video.
        constexpr double top = 44;
        if (begin > top) {
            melted.erase(melted.begin());
            for (int i = 0; i <= steps; ++i) {
                const double t = double(i) / steps;
                melted.insert(melted.begin(), {shade(t), top * (1 - t) / size.height});
            }
        }
#endif
        cut(glowMask_, melted);
    }
    shade_->setGradient(Gradient::linear(std::move(stops)));

    const double right = left_ + side_;
    Gradient::Stops across;
    const auto add = [&](double t, double x) {
        across.push_back({shade(t), std::clamp(x / size.width, 0.0, 1.0)});
    };
    // Only the color, before the mirror images end.
    const Color all = back_.withAlphaComponent(left_ > 0 ? 1 : 0);
    across.push_back({all, 0});
    across.push_back({all, std::clamp((left_ - side_ * 0.9) / size.width, 0.0, 1.0)});
    for (int i = steps; i >= 0; --i) {
        const double t = double(i) / steps;
        const double inside = edge_.inside > 0 ? edge_.left : reach;
        add(left_ > 0 ? t : 0, left_ + inside - (inside + usualBeyond) * t);
    }
    const double words = edge_.words;
    for (int i = 0; i <= steps; ++i) {
        const double t = double(i) / steps;
        if (words > 0) {
            across.push_back({back_.withAlphaComponent(float(depth_ * wordsDepth * t * t * (3 - 2 * t))), std::clamp((words - wordsReach * part() * (1 - t)) / size.width, 0.0, 1.0)});
        } else {
            add(right < size.width ? t : 0, right - reach + (reach + beyond) * t);
        }
    }
    across.push_back(
        {back_.withAlphaComponent(words > 0 ? float(depth_ * wordsDepth) : right < size.width ? 1 : 0),
         std::clamp((right + side_ * 0.9) / size.width, 0.0, 1.0)}
    );
    if (glow_) {
        cut(glowSidesMask_, across);
    }
    sides_->setGradient(Gradient::linear(std::move(across), {0, 0.5}, {1, 0.5}));
}

} // namespace music
