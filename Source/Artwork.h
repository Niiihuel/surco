#pragma once

#include "Morphglass/Colors/Color.h"
#include "Morphglass/Views/BackgroundExtensionView/BackgroundExtensionView.h"
#include "Morphglass/Views/GradientView/GradientView.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Scene/GradientLayer.h"
#include "Scene/VariableBlurFilter.h"
#include <functional>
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

// A picture that goes on below itself, and at its sides where they are not those of the view, more and more
// blurred, until only its color is left.
class Artwork final : public morphglass::View {
    public:
    static std::shared_ptr<Artwork> create();
    void setURL(const std::string &url);
    // Called when there is another picture.
    void setShadesHandler(std::function<void(const Shades &)> handler) {
        shadesChanged_ = std::move(handler);
    }
    // Where the picture begins and its side, at the top; where nothing of it can be told any more, and how much of
    // the color is over it there.
    void setMetrics(double left, double side, double end, double depth);

    protected:
    void layoutSubviews() override;

    private:
    void take(const std::shared_ptr<const morphglass::Image> &image);
    void updateShade();

    std::string url_;
    double left_ = 0;
    double side_ = 0;
    double end_ = 0;
    double depth_ = 1;
    morphglass::Color back_ = morphglass::Color::systemBackground();
    std::function<void(const Shades &)> shadesChanged_;
    std::shared_ptr<morphglass::View> stage_;
    std::shared_ptr<morphglass::ImageView> picture_;
    std::shared_ptr<morphglass::BackgroundExtensionView> extension_;
    std::shared_ptr<morphglass::GradientView> shade_;
    std::shared_ptr<morphglass::GradientView> sides_;
    std::shared_ptr<lightmorph::GradientLayer> mask_ = std::make_shared<lightmorph::GradientLayer>();
    std::shared_ptr<lightmorph::GradientLayer> sidesMask_ = std::make_shared<lightmorph::GradientLayer>();
    std::shared_ptr<lightmorph::VariableBlurFilter> blur_ = std::make_shared<lightmorph::VariableBlurFilter>();
};

} // namespace music
