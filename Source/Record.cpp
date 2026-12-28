#include "Record.h"
#include "Cells.h"
#include <algorithm>
#include <cmath>
#include <numbers>

using namespace morphglass;

namespace music {
namespace {
// For each point of width: the radius of the record and of its label, and the side of its picture (Resources/record.cpp).
constexpr double labelRadius = 0.12;
constexpr double pictureSide = 1.2;
// How far down its middle is.
constexpr double middle = 0.45;
constexpr double idle = 1.0 / 36;
constexpr double playing = 1.0 / 5;
// It comes into focus: how much more the lens bends and spreads at first, in points, and for how long.
constexpr double arrivingBend = 150;
constexpr double arrivingSpread = 22;
constexpr double arriving = 0.55;
// What stays, which goes and comes.
constexpr double bend = 14;
constexpr double spread = 2;
// Of what is out of sight at each side, so that the lens has something to bring from there.
constexpr double beyond = 44;
} // namespace

Color RecordView::ground() {
    return Color::dynamic([](const TraitCollection &traits) {
        return traits.userInterfaceStyle == UserInterfaceStyle::Dark ? Color(0.085f, 0.075f, 0.1f) : Color(0.985f, 0.98f, 0.99f);
    });
}

std::shared_ptr<RecordView> RecordView::create() {
    const auto ground = RecordView::ground();
    auto view = std::make_shared<RecordView>();
    view->setUserInteractionEnabled(false);
    view->setAccessibilityElementsHidden(true);
    view->setClipsToBounds(true);
    view->setBackgroundColor(ground);
    view->stage_ = std::make_shared<View>();
    view->light_ = std::make_shared<ImageView>();
    view->map_ = std::make_shared<ImageView>(picture("lens"));
    view->map_->layer()->setCompositesInParent(false);
    view->stage_->addSubview(view->light_);
    view->stage_->addSubview(view->map_);
    view->lens_ = std::make_shared<lightmorph::DisplacementMapFilter>();
    view->lens_->setMap(view->map_->layer());
    view->lens_->setOffset({128.0 / 255, 128.0 / 255});
    view->colors_ = std::make_shared<lightmorph::ChromaticAberrationFilter>();
    view->colors_->setExtendsEdges(true);
    view->stage_->layer()->setFilters({view->lens_, view->colors_});
    view->addSubview(view->stage_);
    view->label_ = std::make_shared<View>();
    view->label_->setBackgroundColor(Color(0.2f, 0.18f, 0.22f));
    view->addSubview(view->label_);
    // Without a line where it begins.
    view->end_ = GradientView::create(Gradient::linear(Gradient::evenly(
        {ground.withAlphaComponent(0), ground.withAlphaComponent(0.12f), ground.withAlphaComponent(0.45f),
         ground.withAlphaComponent(0.82f), ground}
    )));
    view->addSubview(view->end_);
    view->updateLight();
    view->setNeedsAnimationUpdate();
    return view;
}

void RecordView::updateLight() {
    const bool dark = traitCollection().userInterfaceStyle == UserInterfaceStyle::Dark;
    light_->setImage(picture(dark ? "record-black" : "record-pearl"));
}

void RecordView::traitCollectionDidChange(const TraitCollection &previous) {
    View::traitCollectionDidChange(previous);
    if (light_ && previous.userInterfaceStyle != traitCollection().userInterfaceStyle) {
        updateLight();
    }
}

void RecordView::setPlays(bool plays) {
    plays_ = plays;
}

void RecordView::layoutSubviews() {
    View::layoutSubviews();
    const auto size = bounds().size;
    const lightmorph::Point center{size.width / 2, size.height * middle};
    stage_->setFrame({-beyond, -beyond, size.width + 2 * beyond, size.height + 2 * beyond});
    // The map is square and its middle is that of the record.
    const double side = size.width + 2 * beyond;
    map_->setFrame({0, beyond + center.y - side / 2, side, side});
    light_->setBounds({0, 0, size.width * pictureSide, size.width * pictureSide});
    light_->setCenter({beyond + center.x, beyond + center.y});
    const double radius = size.width * labelRadius;
    label_->setFrame({center.x - radius, center.y - radius, 2 * radius, 2 * radius});
    label_->layer()->setCornerRadius(radius);
    if (!bars_ || std::abs(bars_->bounds().size.width + 2 - 2 * radius) > 0.5) {
        if (bars_) {
            bars_->removeFromSuperview();
        }
        // Within its rim.
        bars_ = makeAppBars(2 * radius - 2);
        bars_->setBackgroundColor(Color(0.045f, 0.04f, 0.055f));
        bars_->layer()->setCornerRadius(radius - 1);
        bars_->setFrame({1, 1, 2 * radius - 2, 2 * radius - 2});
        label_->addSubview(bars_);
    }
    end_->setFrame({0, size.height * 0.42, size.width, size.height * 0.58});
    place();
}

void RecordView::place() {
    const double left = std::exp(-time_ / arriving);
    light_->setTransform(lightmorph::Transform3D::rotation(angle_, 0, 0, 1));
    lens_->setAmount(arrivingBend * left + bend * std::sin(time_ * 0.7));
    const double across = arrivingSpread * left + spread;
    colors_->setRedOffset({across, 0});
    colors_->setBlueOffset({-across, 0});
}

bool RecordView::advanceAnimations(double timestamp) {
    const bool pending = View::advanceAnimations(timestamp);
    if (!window()) {
        timestamp_.reset();
        return pending;
    }
    // A frame that comes late does not make it jump.
    const double passed = timestamp_ ? std::clamp(timestamp - *timestamp_, 0.0, 0.05) : 0;
    timestamp_ = timestamp;
    if (traitCollection().accessibilityReduceMotion) {
        time_ = 0;
        lens_->setAmount(0);
        return pending;
    }
    time_ += passed;
    speed_ += ((plays_ ? playing : idle) - speed_) * std::min(1.0, passed * 1.6);
    angle_ = std::remainder(angle_ + 2 * std::numbers::pi * speed_ * passed, 2 * std::numbers::pi);
    place();
    setNeedsAnimationUpdate();
    return true;
}

} // namespace music
