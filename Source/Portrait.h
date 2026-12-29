#pragma once

#include "Artwork.h"
#include "Path/Path.h"
#include "Scene/BlurFilter.h"
#include "Scene/ShapeLayer.h"
#include <optional>

namespace music {

// A drop and what it falls from, which is `hole`, a capsule or a circle: they reach for each other when they are near,
// and are one when they touch. The drop is in the middle under it.
lightmorph::Path dropOutline(const lightmorph::Rect &hole, lightmorph::Point center, double radius);

// The picture of an artist while the page goes up: a square with round corners that melts into the page at its
// bottom, less and less until it is a circle, which goes into the hole of the camera as a drop does.
class Portrait final : public morphglass::View {
    public:
    struct Place {
        lightmorph::Rect frame;
        double corner = 0;
        // How much it melts into the page, from 0 to 1.
        double melts = 0;
        // How far it is into the dark of the hole, from 0 to 1.
        double sinks = 0;
        // What it goes into, once it is a circle.
        std::optional<lightmorph::Rect> hole;
    };

    static std::shared_ptr<Portrait> create();
    // `bars` is how much of its height each of its black bars is, if it has them.
    void setPicture(const std::shared_ptr<const morphglass::Image> &image, const morphglass::Color &back, double bars = 0);
    void place(const Place &place);

    private:
    morphglass::Color back_;
    double bars_ = 0;
    std::shared_ptr<morphglass::ImageView> picture_;
    std::shared_ptr<morphglass::View> night_;
    std::shared_ptr<morphglass::GradientView> flow_;
    std::shared_ptr<morphglass::GradientView> shade_;
    std::shared_ptr<lightmorph::BlurFilter> blur_ = std::make_shared<lightmorph::BlurFilter>();
    std::shared_ptr<lightmorph::ShapeLayer> outline_ = std::make_shared<lightmorph::ShapeLayer>();
};

} // namespace music
