#pragma once

#include "Morphglass/Views/GradientView/GradientView.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Scene/ChromaticAberrationFilter.h"
#include "Scene/DisplacementMapFilter.h"
#include <memory>
#include <optional>

namespace music {

// A record that turns under a light of colors, seen through a lens that bends it, with the bars of the app on its label.
// It ends in the ground, which is what goes below it. It is black in the dark, and else of pearl.
class RecordView final : public morphglass::View {
    public:
    static std::shared_ptr<RecordView> create();
    static morphglass::Color ground();
    // While something is done it turns as one that plays.
    void setPlays(bool plays);

    protected:
    void layoutSubviews() override;
    bool advanceAnimations(double timestamp) override;
    void traitCollectionDidChange(const morphglass::TraitCollection &previous) override;

    private:
    void place();
    void updateLight();

    bool plays_ = false;
    std::optional<double> timestamp_;
    double time_ = 0;
    double angle_ = 0;
    // In turns a second.
    double speed_ = 0;
    std::shared_ptr<morphglass::View> stage_;
    std::shared_ptr<morphglass::ImageView> light_;
    std::shared_ptr<morphglass::ImageView> map_;
    std::shared_ptr<morphglass::View> label_;
    std::shared_ptr<morphglass::View> bars_;
    std::shared_ptr<morphglass::GradientView> end_;
    std::shared_ptr<lightmorph::DisplacementMapFilter> lens_;
    std::shared_ptr<lightmorph::ChromaticAberrationFilter> colors_;
};

} // namespace music
