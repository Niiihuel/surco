#include "Portrait.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;
using lightmorph::Path;
using lightmorph::Rect;
using lightmorph::path::Vec2;

namespace music {
namespace {
// Of the curves at both sides of the neck, when the drop only touches. They are twice as far from each other then.
constexpr double tightest = 3;

// Without a line where it begins or ends.
Gradient melting(const Color &color, double most) {
    constexpr int steps = 8;
    Gradient::Stops stops;
    for (int i = 0; i <= steps; ++i) {
        const double t = double(i) / steps;
        stops.push_back({color.withAlphaComponent(float(most * t * t * (3 - 2 * t))), t});
    }
    return Gradient::linear(std::move(stops));
}

double distance(Vec2 from, Vec2 to) {
    return std::hypot(to.x - from.x, to.y - from.y);
}
} // namespace

Path dropOutline(const Rect &hole, lightmorph::Point center, double radius) {
    const double cap = std::min(hole.size.width, hole.size.height) / 2;
    const double straight = hole.size.width / 2 - cap;
    const double bottom = hole.origin.y + hole.size.height;
    Path outline = Path::roundedRectangle(hole, cap);
    if (center.y + radius <= bottom) {
        return outline;
    }
    outline.appendPath(Path::ellipse({center.x - radius, center.y - radius, 2 * radius, 2 * radius}));

    // The curve at the right touches both from outside. From the middle, down from the bottom of the hole:
    const Vec2 drop{0, center.y - bottom};
    const double inside = std::clamp((radius - drop.y) / (2 * radius), 0.0, 1.0);
    const double curve = tightest + 90 * std::pow(inside, 1.2);
    const double apart = radius + curve;
    // Under the part of the hole that is straight,
    const double squared = apart * apart - (drop.y - curve) * (drop.y - curve);
    if (squared <= 0) {
        return outline;
    }
    Vec2 middle{std::sqrt(squared), curve};
    Vec2 above{middle.x, 0};
    if (middle.x > straight) {
        // or beside its round end.
        const Vec2 end{straight, -cap};
        const double far = cap + curve;
        const double between = distance(end, drop);
        const double along = (far * far - apart * apart + between * between) / (2 * between);
        if (along * along >= far * far) {
            return outline;
        }
        const double across = std::sqrt(far * far - along * along);
        const Vec2 way{(drop.x - end.x) / between, (drop.y - end.y) / between};
        middle = {end.x + way.x * along + way.y * across, end.y + way.y * along - way.x * across};
        above = {end.x + (middle.x - end.x) * cap / far, end.y + (middle.y - end.y) * cap / far};
    }
    const Vec2 below{middle.x * radius / apart, drop.y + (middle.y - drop.y) * radius / apart};
    const double from = std::atan2(above.y - middle.y, above.x - middle.x);
    double turn = std::atan2(below.y - middle.y, below.x - middle.x) - from;
    turn = std::remainder(turn, 2 * M_PI);
    constexpr int steps = 24;
    std::vector<Vec2> side;
    for (int i = 0; i <= steps; ++i) {
        const double angle = from + turn * i / steps;
        side.push_back({middle.x + curve * std::cos(angle), middle.y + curve * std::sin(angle)});
        // The two sides would cross: it is not near enough.
        if (side.back().x <= 0) {
            return outline;
        }
    }
    // All of them turn the same way, for what is in two of them to be filled.
    Path neck;
    neck.moveToPoint({center.x + side[0].x, bottom + side[0].y});
    for (int i = 1; i <= steps; ++i) {
        neck.addLineToPoint({center.x + side[i].x, bottom + side[i].y});
    }
    for (int i = steps; i >= 0; --i) {
        neck.addLineToPoint({center.x - side[i].x, bottom + side[i].y});
    }
    neck.closeSubpath();
    outline.appendPath(neck);
    return outline;
}

std::shared_ptr<Portrait> Portrait::create() {
    auto view = std::make_shared<Portrait>();
    view->setUserInteractionEnabled(false);
    view->setAccessibilityElementsHidden(true);
    view->setClipsToBounds(true);
    view->picture_ = std::make_shared<ImageView>();
    view->picture_->layer()->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
    view->picture_->setClipsToBounds(true);
    view->blur_->setHardEdges(true);
    view->night_ = std::make_shared<View>();
    view->night_->setBackgroundColor(Color::black());
    view->flow_ = GradientView::create(Gradient::linear({{Color::clear(), 0}, {Color::clear(), 1}}));
    view->shade_ = GradientView::create(Gradient::linear({{Color::clear(), 0}, {Color::clear(), 1}}));
    for (const std::shared_ptr<View> &part :
         std::initializer_list<std::shared_ptr<View>>{view->picture_, view->night_, view->flow_, view->shade_}) {
        view->addSubview(part);
    }
    view->layer()->setMask(view->outline_);
    return view;
}

void Portrait::setPicture(const std::shared_ptr<const Image> &image, const Color &back, double bars) {
    picture_->setImage(image);
    back_ = back;
    bars_ = bars;
}

void Portrait::place(const Place &place) {
    const auto &frame = place.frame;
    const double width = superview() ? superview()->bounds().size.width : 0;
    const double bottom = frame.origin.y + frame.size.height;
    const lightmorph::Size size{width, bottom + 2};
    setFrame({0, 0, size.width, size.height});
    outline_->setFrame({0, 0, size.width, size.height});
    outline_->setPath(
        (place.hole ? dropOutline(
                          *place.hole,
                          {frame.origin.x + frame.size.width / 2, frame.origin.y + frame.size.height / 2},
                          frame.size.width / 2
                      )
                    : Path::roundedRectangle(frame, place.corner))
            .data()
    );
    // From the top, where a face is.
    const double side = std::max(frame.size.width, frame.size.height);
    const double tall = side / (1 - 2 * bars_);
    picture_->setFrame({frame.origin.x + (frame.size.width - side) / 2, frame.origin.y - tall * bars_, side, tall});

    const double reach = frame.size.height * (0.2 + 0.3 * place.melts);
    shade_->setHidden(place.melts <= 0);
    shade_->setFrame({frame.origin.x, bottom - reach, frame.size.width, reach + 2});
    shade_->setGradient(melting(back_, place.melts));

    // Out of focus first, and then dark. What is by the hole is as black as it is.
    const double blur = 13 * std::clamp(place.sinks / 0.55, 0.0, 1.0);
    blur_->setRadius(blur);
    picture_->layer()->setFilters(blur > 0 ? std::vector<std::shared_ptr<lightmorph::Filter>>{blur_}
                                           : std::vector<std::shared_ptr<lightmorph::Filter>>{});
    night_->setHidden(!place.hole);
    flow_->setHidden(!place.hole);
    setBackgroundColor(place.hole ? Color::black() : Color::clear());
    if (place.hole) {
        constexpr double fades = 26;
        const double height = place.hole->size.height;
        const double dark = std::clamp((place.sinks - 0.28) / 0.34, 0.0, 1.0);
        night_->setFrame({0, 0, size.width, size.height});
        night_->setAlpha(dark * dark * (3 - 2 * dark));
        flow_->setAlpha(std::min(place.sinks / 0.12, 1.0));
        flow_->setFrame({0, place.hole->origin.y, size.width, height + fades});
        flow_->setGradient(
            Gradient::linear({{Color::black(), 0}, {Color::black(), height / (height + fades)}, {Color::clear(), 1}})
        );
    }
}

} // namespace music
