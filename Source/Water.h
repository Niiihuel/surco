#pragma once

#include "Morphglass/Views/GradientView/GradientView.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Scene/DisplacementMapFilter.h"
#include <array>
#include <memory>

namespace music {

// The light of the record on slow water, dark enough for the words over it. All of them move together, so that one can
// fade over another.
class WaterView final : public morphglass::View {
    public:
    static std::shared_ptr<WaterView> create();

    protected:
    void layoutSubviews() override;
    bool advanceAnimations(double timestamp) override;

    private:
    void place();

    double time_ = 0;
    std::shared_ptr<morphglass::View> stage_;
    std::shared_ptr<morphglass::ImageView> light_;
    std::array<std::shared_ptr<morphglass::ImageView>, 2> waves_;
    std::array<std::shared_ptr<lightmorph::DisplacementMapFilter>, 2> bends_;
    std::shared_ptr<morphglass::GradientView> shade_;
};

} // namespace music
