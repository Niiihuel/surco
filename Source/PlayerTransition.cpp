#include "PlayerTransition.h"
#include "Morphglass/Animation/Spring.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Views/ScrollView/ScrollView.h"
#include "Morphglass/Views/VisualEffectView/VisualEffectView.h"
#include "PlayerController.h"
#include "Transport.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;

namespace music {
namespace {
// Measured on a recording of it at 60 frames per second.
const Spring opening = Spring::fromResponse(0.36, 1);
const Spring closing = Spring::fromResponse(0.35, 0.9);
// Of a card that is not at the edges of the screen, and how far from the top it is all of it.
constexpr double cardRadius = 38;
constexpr double roundedAfter = 30;
// How dark what is behind gets, and what is left of it with the card dragged all the way down.
constexpr float dimming = 0.4f;
constexpr double draggedDimming = 0.4;
// The part of the way at which the picture begins to melt into the page, as the player has it.
constexpr double melting = 0.9;
// The part of the page a drag has to be going to close it, and how long it goes on by itself.
constexpr double dismissDistance = 0.18;
constexpr double deceleration = 0.15;

double part(double value, double from, double to) {
    return std::clamp((value - from) / (to - from), 0.0, 1.0);
}

lightmorph::Rect between(const lightmorph::Rect &a, const lightmorph::Rect &b, double along) {
    return {
        std::lerp(a.origin.x, b.origin.x, along),
        std::lerp(a.origin.y, b.origin.y, along),
        std::max(1.0, std::lerp(a.size.width, b.size.width, along)),
        std::max(1.0, std::lerp(a.size.height, b.size.height, along))
    };
}
} // namespace

// MARK: PlayerGrowth

class PlayerGrowth final : public AnimatedTransitioning {
    public:
    PlayerGrowth(std::shared_ptr<PlayerController> player, std::shared_ptr<Transport> capsule, bool opens)
        : player_(std::move(player)), capsule_(std::move(capsule)), opens_(opens) {}

    double transitionDuration(const TransitionContext &) const override {
        return duration();
    }

    void animateTransition(const std::shared_ptr<TransitionContext> &context) override {
        const auto container = context->containerView();
        page_ = player_->view();
        container->layoutIfNeeded();
        room_ = container->bounds();
        dimming_ = std::make_shared<View>();
        dimming_->setBackgroundColor(Color::black().withAlphaComponent(dimming));
        dimming_->setFrame(room_);
        glass_ = std::make_shared<VisualEffectView>(GlassEffect::effectWithStyle(GlassEffectStyle::Regular));
        card_ = std::make_shared<View>();
        card_->setClipsToBounds(true);
        words_ = capsule_->twin();
        // The small one is there at once.
        flying_ = std::make_shared<ImageView>(capsule_->cover()->imageView()->image());
        flying_->setContentGravity(lightmorph::ContentGravity::ResizeAspectFill);
        flying_->setClipsToBounds(true);
        flying_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        for (const auto &view : std::initializer_list<std::shared_ptr<View>>{dimming_, glass_, card_}) {
            view->setUserInteractionEnabled(false);
            container->addSubview(view);
        }
        const auto picture = player_->picture();
        whole_ = picture.whole;
        // Before it is in the card, where it would have other edges.
        player_->placePicture(picture.rect);
        card_->addSubview(page_);
        card_->addSubview(words_);
        card_->addSubview(flying_);

        const auto placeOf = [](const View &view, const std::shared_ptr<View> &in) -> lightmorph::Rect {
            const auto origin = view.convertPointToView({0, 0}, in).value_or(lightmorph::Point{});
            return {origin.x, origin.y, view.bounds().size.width, view.bounds().size.height};
        };
        const auto &cover = *capsule_->cover();
        closed_ = {placeOf(*capsule_, container), capsule_->bounds().size.height / 2, 0, placeOf(cover, capsule_)};
        const auto scene = container->window() ? container->window()->windowScene() : nullptr;
        opened_ = {room_, scene ? scene->displayCornerRadius() : 0, 1, picture.rect};
        capsule_->setAlpha(0);
        from_ = opens_ ? closed_ : opened_;
        to_ = opens_ ? opened_ : closed_;
        context->animate(duration(), [this](double progress) { animate(progress); });
    }

    void animationEnded(bool) override {
        if (!card_) {
            return;
        }
        player_->placePicture(std::nullopt);
        page_->setAlpha(1);
        if (page_->superview() == card_) {
            // As large as it is by now.
            const auto container = card_->superview();
            container->insertSubview(page_, 0);
            page_->setFrame(container->bounds());
        }
        for (const auto &view : std::initializer_list<std::shared_ptr<View>>{dimming_, glass_, card_}) {
            view->removeFromSuperview();
        }
        capsule_->setAlpha(1);
    }

    // The card goes with a finger.
    void drag(double down) {
        dragging_ = true;
        auto place = opened_;
        place.card.origin.y += down;
        place.dimming = 1 - (1 - draggedDimming) * std::min(down / room_.size.height, 1.0);
        apply(place);
    }

    // It goes on from there. Returns the speed that takes the spring's time from the progress of the context.
    double release(bool finishes, double progress, double velocity) {
        dragging_ = false;
        from_ = shown_;
        to_ = finishes ? closed_ : opened_;
        begin_ = progress;
        end_ = finishes ? 1 : 0;
        const double way = to_.card.origin.y - from_.card.origin.y;
        velocity_ = std::abs(way) > 1 ? std::clamp(velocity / way, -10.0, 10.0) : 0;
        return std::abs(end_ - begin_);
    }

    private:
    struct Place {
        lightmorph::Rect card;
        double radius = 0;
        // 0 in the capsule and 1 as the player.
        double openness = 0;
        // In the card.
        lightmorph::Rect picture;
        double dimming = openness;
    };

    const Spring &spring() const {
        return opens_ ? opening : closing;
    }
    double duration() const {
        return spring().settlingDuration(1.0, 0.001);
    }

    void animate(double progress) {
        if (dragging_) {
            return;
        }
        const double along = (progress - begin_) / (end_ - begin_);
        const double time = std::max(along, 0.0) * duration();
        const double grown = along >= 1 ? 1 : spring().value(1.0, 0.0, time);
        // Only the way down has the speed of the finger: the size comes after.
        const double moved = along >= 1 ? 1 : spring().value(1.0, velocity_, time);
        Place place{
            between(from_.card, to_.card, grown),
            std::lerp(from_.radius, to_.radius, grown),
            std::clamp(std::lerp(from_.openness, to_.openness, grown), 0.0, 1.0),
            between(from_.picture, to_.picture, grown),
            std::clamp(std::lerp(from_.dimming, to_.dimming, grown), 0.0, 1.0)
        };
        const double bottom = place.card.origin.y + place.card.size.height;
        place.card.origin.y = std::lerp(from_.card.origin.y, to_.card.origin.y, moved);
        place.card.size.height = std::max(closed_.card.size.height, bottom - place.card.origin.y);
        apply(place);
    }

    void apply(const Place &place) {
        shown_ = place;
        const auto &size = place.card.size;
        const double away = part(place.card.origin.y - room_.origin.y, 0, roundedAfter);
        const double open = std::max(cardRadius, opened_.radius);
        const double radius = std::min({
            std::lerp(opened_.radius, std::lerp(closed_.radius, open, place.openness), away),
            size.width / 2,
            size.height / 2,
        });
        card_->setFrame(place.card);
        card_->layer()->setCornerRadii({radius, radius, radius, radius});
        glass_->setFrame(place.card);
        glass_->setContinuousCornerRadius(radius);
        dimming_->setAlpha(place.dimming);
        // Both hold on to the top. The page is as wide as it will be, about the middle.
        const double beside = (size.width - room_.size.width) / 2;
        page_->setFrame({beside, 0, room_.size.width, room_.size.height});
        page_->setAlpha(part(place.openness, 0, 0.85));
        words_->setFrame({0, 0, size.width, closed_.card.size.height});
        words_->setAlpha(1 - part(place.openness, 0, 0.95));
        // The large one may have come meanwhile.
        if (const auto image = player_->picture().image; image && image != flying_->image()) {
            flying_->setImage(image);
        }
        flying_->setFrame(place.picture);
        // The one of the page is only under it, as it melts into the color of a page that is not as wide yet.
        const double melted = whole_ ? part(place.openness, melting, 1) : 0;
        // One that stays as it is ends with the corners that the page gives it.
        flying_->layer()->setCornerRadius(
            whole_ ? coverRadius * (1 - melted) : std::lerp(coverRadius, framedRadius, place.openness)
        );
        flying_->setAlpha(1 - melted);
        auto picture = place.picture;
        picture.origin.x -= beside;
        player_->placePicture(picture, part(place.openness, melting - 0.1, melting));
    }

    static constexpr double coverRadius = 6;
    static constexpr double framedRadius = 12;

    std::shared_ptr<PlayerController> player_;
    std::shared_ptr<Transport> capsule_;
    bool opens_;
    lightmorph::Rect room_;
    std::shared_ptr<View> page_;
    std::shared_ptr<View> dimming_;
    std::shared_ptr<VisualEffectView> glass_;
    std::shared_ptr<View> card_;
    std::shared_ptr<Transport> words_;
    std::shared_ptr<ImageView> flying_;
    // Whether the page has the picture large, melted into its color.
    bool whole_ = true;
    Place closed_;
    Place opened_;
    // What plays: between two places, while the progress of the context goes between two values.
    Place from_;
    Place to_;
    Place shown_;
    double begin_ = 0;
    double end_ = 1;
    double velocity_ = 0;
    bool dragging_ = false;
};

// MARK: PlayerTransition

void PlayerTransition::attach(const std::shared_ptr<View> &view) {
    pan_ = std::make_shared<PanGestureRecognizer>();
    pan_->setMaximumNumberOfTouches(1);
    pan_->setDelegate(shared_from_this());
    pan_->addTarget(shared_from_this(), &PlayerTransition::handlePan);
    view->addGestureRecognizer(pan_);
}

bool PlayerTransition::fits() const {
    const auto capsule = source_();
    const auto window = capsule ? capsule->window() : nullptr;
    // On its side a phone has the picture beside the rest.
    return window && !isOnTelevision() && capsule->zoomSource() == capsule && window->bounds().size.height >= 560;
}

std::shared_ptr<AnimatedTransitioning> PlayerTransition::grow(bool opens) {
    const auto player = player_.lock();
    if (!player || !fits()) {
        return nullptr;
    }
    const auto growth = std::make_shared<PlayerGrowth>(player, source_(), opens);
    growth_ = growth;
    return growth;
}

std::shared_ptr<AnimatedTransitioning> PlayerTransition::animationControllerForPresentedController(
    const std::shared_ptr<ViewController> &, const std::shared_ptr<ViewController> &, const std::shared_ptr<ViewController> &
) {
    return grow(true);
}

std::shared_ptr<AnimatedTransitioning>
PlayerTransition::animationControllerForDismissedController(const std::shared_ptr<ViewController> &) {
    return grow(false);
}

std::shared_ptr<InteractiveTransitioning>
PlayerTransition::interactionControllerForDismissal(const std::shared_ptr<AnimatedTransitioning> &) {
    return starting_ ? shared_from_this() : nullptr;
}

void PlayerTransition::startInteractiveTransition(const std::shared_ptr<TransitionContext> &context) {
    context_ = context;
    PercentDrivenInteractiveTransition::startInteractiveTransition(context);
}

bool PlayerTransition::gestureRecognizerShouldBegin(const GestureRecognizer &) {
    const auto player = player_.lock();
    const auto view = pan_->view();
    if (!player || !view || player->isTransitioning() || player->presentedViewController() ||
        !player->presentingViewController() || !fits()) {
        return false;
    }
    auto way = pan_->translationInView(view).value_or(lightmorph::Point{});
    if (way == lightmorph::Point{}) {
        way = pan_->velocityInView(view).value_or(lightmorph::Point{});
    }
    if (way.y <= 0 || std::abs(way.x) > way.y) {
        return false;
    }
    // What scrolls under the finger goes to its start first.
    const auto location = pan_->locationInView(view).value_or(lightmorph::Point{});
    for (auto under = view->hitTest(location); under && under != view; under = under->superview()) {
        const auto list = std::dynamic_pointer_cast<ScrollView>(under);
        if (list && list->isScrollEnabled() && list->contentOffset().y > list->minimumContentOffset().y + 0.5) {
            return false;
        }
    }
    return true;
}

bool PlayerTransition::shouldBeRequiredToFailBy(const GestureRecognizer &, const GestureRecognizer &other) {
    return other.isGestureType(GestureType::Pan) && std::dynamic_pointer_cast<ScrollView>(other.view());
}

void PlayerTransition::handlePan(PanGestureRecognizer &pan) {
    const auto player = player_.lock();
    if (!player) {
        return;
    }
    if (pan.state() == GestureState::Began) {
        starting_ = true;
        player->dismiss(true);
        starting_ = false;
    }
    const auto context = context_.lock();
    const auto growth = growth_.lock();
    if (!context || !growth || !context->isInteractive()) {
        return;
    }
    const auto container = context->containerView();
    const double height = std::max(container->bounds().size.height, 1.0);
    const double down = std::max(pan.translationInView(container).value_or(lightmorph::Point{}).y, 0.0);
    switch (pan.state()) {
        case GestureState::Began:
        case GestureState::Changed:
            growth->drag(down);
            context->updateInteractiveTransition(std::clamp(down / height * 0.5, 0.01, 0.6));
            break;
        case GestureState::Ended:
        case GestureState::Cancelled: {
            const double velocity = pan.velocityInView(container).value_or(lightmorph::Point{}).y;
            const bool closes =
                pan.state() == GestureState::Ended && down + velocity * deceleration > height * dismissDistance;
            setCompletionSpeed(growth->release(closes, context->percentComplete(), velocity));
            closes ? finish() : cancel();
            break;
        }
        default:
            break;
    }
}

} // namespace music
