#include "Water.h"
#include "Cells.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;

namespace music {
namespace {
// For each point of the longer side: how far the waves bend the light, and how large they and the light are.
constexpr std::array<double, 2> bend{0.08, 0.06};
constexpr std::array<double, 2> waveSide{1.9, 2.6};
constexpr double lightSide = 1.9;
// Of the light that is out of sight at each side, so that the waves have something to bring from there.
constexpr double beyond = 0.14;
// The points of its longer side, enlarged to those of the view: nothing in it is sharp, and whole it takes most of the
// memory of a television.
constexpr double drawnSide = 480;
} // namespace

std::shared_ptr<WaterView> WaterView::create() {
    auto view = std::make_shared<WaterView>();
    view->setUserInteractionEnabled(false);
    view->setAccessibilityElementsHidden(true);
    view->setClipsToBounds(true);
    view->setBackgroundColor(Color::black());
    view->stage_ = std::make_shared<View>();
    view->light_ = std::make_shared<ImageView>(picture("water"));
    view->stage_->addSubview(view->light_);
    for (size_t i = 0; i < bend.size(); ++i) {
        const auto wave = view->waves_[i] = std::make_shared<ImageView>(picture("waves"));
        wave->layer()->setCompositesInParent(false);
        view->stage_->addSubview(wave);
        const auto filter = view->bends_[i] = std::make_shared<lightmorph::DisplacementMapFilter>();
        filter->setMap(wave->layer());
        filter->setOffset({128.0 / 255, 128.0 / 255});
    }
    view->stage_->layer()->setFilters({view->bends_[0], view->bends_[1]});
    view->addSubview(view->stage_);
    view->shade_ = GradientView::create(Gradient::linear(Gradient::evenly(
        {Color(0, 0, 0, 0.1f), Color(0, 0, 0, 0.2f), Color(0, 0, 0, 0.35f), Color(0, 0, 0, 0.6f)}
    )));
    view->addSubview(view->shade_);
    view->setNeedsAnimationUpdate();
    return view;
}

void WaterView::layoutSubviews() {
    View::layoutSubviews();
    const auto size = bounds().size;
    const double scale = std::max({size.width, size.height, 1.0}) / drawnSide;
    const double out = 2 * drawnSide * beyond;
    stage_->setBounds({0, 0, size.width / scale + out, size.height / scale + out});
    stage_->setTransform(lightmorph::Transform3D::scale(scale, scale, 1));
    stage_->setCenter({size.width / 2, size.height / 2});
    light_->setBounds({0, 0, drawnSide * lightSide, drawnSide * lightSide});
    for (size_t i = 0; i < bend.size(); ++i) {
        waves_[i]->setBounds({0, 0, drawnSide * waveSide[i], drawnSide * waveSide[i]});
        bends_[i]->setAmount(drawnSide * bend[i]);
    }
    shade_->setFrame({0, 0, size.width, size.height});
    place();
}

// The waves go one across the other, and the light behind them.
void WaterView::place() {
    const auto size = stage_->bounds().size;
    const auto drift = [&](const std::shared_ptr<View> &view, double much, double across, double down) {
        view->setCenter({size.width / 2 + drawnSide * much * std::sin(time_ * across),
                         size.height / 2 + drawnSide * much * std::cos(time_ * down)});
    };
    drift(light_, 0.25, 0.045, 0.06);
    drift(waves_[0], 0.28, 0.13, 0.1);
    drift(waves_[1], 0.6, -0.07, 0.09);
}

bool WaterView::advanceAnimations(double timestamp) {
    const bool pending = View::advanceAnimations(timestamp);
    if (!window() || traitCollection().accessibilityReduceMotion) {
        return pending;
    }
    time_ = timestamp;
    place();
    setNeedsAnimationUpdate();
    return true;
}

} // namespace music
