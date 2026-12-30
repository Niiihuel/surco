#pragma once

#include "Morphglass/Colors/Color.h"
#include "Morphglass/Views/BackgroundExtensionView/BackgroundExtensionView.h"
#include "Morphglass/Views/GradientView/GradientView.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Morphglass/Views/PlayerView/PlayerView.h"
#include "Scene/GradientLayer.h"
#include "Scene/VariableBlurFilter.h"
#include <functional>
#include <optional>
#include <span>
#include <string>
#include <vector>

namespace music {

// Of a picture: the color that it turns into, and the one of what is written over it.
struct Shades {
    morphglass::Color back;
    morphglass::Color front;
};

// Out of pixels in BGRA, which are those of its lower part.
Shades shadesOf(std::span<const uint8_t> pixels);

// The same as Artwork does with a cover, for a system that only shows pictures: the cover, in BGRA and as high as
// it is wide, at the top of one that is higher, up to twice. It needs no GPU, which a phone takes from an app out
// of sight.
std::vector<uint8_t> meltedPicture(std::span<const uint8_t> cover, size_t width, size_t height);

// A square picture, in BGRA, under the kit's thick dark material: so blurred that this many pixels at each side are
// all that is left. A live blur of the size of the window would be drawn again with every frame of the words over it.
constexpr size_t dimmedSide = 64;
std::vector<uint8_t> dimmedPicture(std::span<const uint8_t> pixels, size_t width);

// How much of the height of a still of a film, in BGRA, each of its black bars is, or zero without them. No film is so
// wide that they are more than `most`.
double barsOf(std::span<const uint8_t> pixels, size_t width, double most = 0.25);

// Whether a still of a film, in BGRA, has black bars at its sides: what is seen of it is not as wide as the film.
bool hasBarsBeside(std::span<const uint8_t> pixels, size_t width);

// How much of the height of a cover, in BGRA, is of only one color from its top, and what can be read over it. Zero
// when it is little or all of it.
struct Blank {
    double part = 0;
    morphglass::Color front;
};
Blank blankOf(std::span<const uint8_t> pixels, size_t width);

// A picture so blurred that only its colors are left, behind a page.
class Backdrop final : public morphglass::View {
    public:
    static std::shared_ptr<Backdrop> create();
    void setURL(const std::string &url);

    protected:
    void layoutSubviews() override;

    private:
    std::string url_;
    std::shared_ptr<morphglass::ImageView> picture_;
};

// A picture that goes on below itself, and at its sides where they are not those of the view, more and more
// blurred, until only its color is left. The color of a video is that of each moment of it, and of each place.
class Artwork final : public morphglass::View {
    public:
    static std::shared_ptr<Artwork> create();
    void setURL(const std::string &url);
    const std::shared_ptr<const morphglass::Image> &image() const {
        return picture_->image();
    }
    // Called when there is another picture.
    void setShadesHandler(std::function<void(const Shades &)> handler) {
        shadesChanged_ = std::move(handler);
    }
    // A video that goes over the picture, without sound and again and again. An empty one takes it away. `still` is
    // the address of a picture of it, for one that can have black bars.
    void setFilm(const std::string &file, const std::string &still = {});
    void setFilmPlays(bool plays);
    // Whether only a video that is wide goes over the picture, and not one that would have to be cut for it.
    void setNeedsWideFilm(bool needs);
    // Whether a video is seen as it is, without what makes room for words over it.
    void setBare(bool bare);
    bool showsFilm() const {
        return showsFilm_;
    }
    // Called while a video comes or goes, among its animations, for what has another place with it.
    void setFilmHandler(std::function<void()> handler) {
        filmChanged_ = std::move(handler);
    }
    // What of it is seen now, of the video or the picture, and how much of its height each black bar is.
    std::pair<std::shared_ptr<const morphglass::Image>, double> still() const;
    // Whether a video melts into one color, for what goes on below with it, and not into its own of each moment. The
    // handler gets it as it does that of a picture.
    void setKeepsColor(bool keeps) {
        keepsColor_ = keeps;
    }
    // Where the picture begins and its side, at the top; where nothing of it can be told any more, and how much of
    // the color is over it there. A video, which is tall, can have its own end.
    void setMetrics(double left, double side, double end, double depth, double filmEnd = 0);
    // How one melts that shows as much of it as there is room for.
    struct Edge {
        // How far before its left side, and before the other two, the color begins. With 0 for these it is as one behind
        // words.
        double left = 0;
        double inside = 0;
        // How far after them it is all that it will be.
        double outside = 0;
        // How much of the picture is out of sight, above.
        double above = 0;
        // Where the words begin that go over a video that is wider than what is beside them. None with 0.
        double words = 0;
    };
    void setEdge(const Edge &edge);

    protected:
    void layoutSubviews() override;
    bool advanceAnimations(double timestamp) override;

    private:
    class Mirrors;
    class Glow;

    double end() const {
        return showsFilm_ && filmEnd_ > 0 ? filmEnd_ : end_;
    }
    // What of a video that fills this height is out of sight at each end.
    double hiddenBars(double height) const {
        return height * filmBars_ / (1 - 2 * filmBars_);
    }
    void take(const std::shared_ptr<const morphglass::Image> &image);
    void setShades(const Shades &shades);
    void updateShade();
    void updateVeils();
    void checkFilm(double timestamp);
    double part() const;
    double reach() const;
    double beyond() const;
    void placeStage();

    std::string url_;
    double left_ = 0;
    double side_ = 0;
    // It has an address, and no place yet.
    bool waits_ = false;
    double end_ = 0;
    double depth_ = 1;
    double filmEnd_ = 0;
    Edge edge_;
    std::string filmFile_;
    bool filmPlays_ = false;
    bool keepsColor_ = false;
    std::optional<Shades> filmShades_;
    double filmBars_ = 0;
    double filmTime_ = 0;
    bool needsWideFilm_ = false;
    bool bare_ = false;
    // Whether the stage is whole and sharp: also while what was over it comes back.
    bool uncovered_ = false;
    std::string filmStill_;
    // The last picture of the video, only to compare it, and for how long it is the same.
    const morphglass::Image *filmFrame_ = nullptr;
    double filmStuck_ = 0;
    double filmSeen_ = 0;
    // Whether its still, if there is one, told what bars it has.
    bool filmKnown_ = false;
    std::function<void()> filmChanged_;
    // From its first picture.
    bool showsFilm_ = false;
    // Once it came in, when nothing but its own color is seen away from it.
    bool filmCovers_ = false;
    std::shared_ptr<morphglass::PlayerView> film_;
    morphglass::Color back_ = morphglass::Color::systemBackground();
    std::function<void(const Shades &)> shadesChanged_;
    std::shared_ptr<morphglass::View> stage_;
    std::shared_ptr<morphglass::ImageView> picture_;
    std::shared_ptr<morphglass::BackgroundExtensionView> extension_;
    // Those of the video once it covers, in place of those of the extension.
    std::shared_ptr<Mirrors> mirrors_;
    std::shared_ptr<morphglass::GradientView> shade_;
    std::shared_ptr<morphglass::GradientView> sides_;
    // The video again, so dark and blurred that words can be over it, and where of it there is some.
    std::shared_ptr<morphglass::ImageView> glow_;
    std::shared_ptr<lightmorph::GradientLayer> glowMask_;
    std::shared_ptr<lightmorph::GradientLayer> glowSidesMask_;
    std::shared_ptr<lightmorph::GradientLayer> mask_ = std::make_shared<lightmorph::GradientLayer>();
    std::shared_ptr<lightmorph::GradientLayer> sidesMask_ = std::make_shared<lightmorph::GradientLayer>();
    std::shared_ptr<lightmorph::VariableBlurFilter> blur_ = std::make_shared<lightmorph::VariableBlurFilter>();
};

} // namespace music
