#pragma once

#include "Morphglass/Controllers/Transition/PercentDrivenInteractiveTransition.h"
#include "Morphglass/Controllers/Transition/TransitioningDelegate.h"
#include "Morphglass/Gestures/PanGestureRecognizer/PanGestureRecognizer.h"
#include <functional>

namespace music {

class PlayerController;
class PlayerGrowth;
class Transport;

// How a phone's player opens from its capsule and goes back to it, as in Apple Music: the glass grows into a card, what
// each of the two has gives way to the other without being scaled, and only the picture flies between them. A drag takes
// the card straight down.
class PlayerTransition final : public morphglass::TransitioningDelegate,
                               public morphglass::PercentDrivenInteractiveTransition,
                               public morphglass::GestureRecognizerDelegate,
                               public std::enable_shared_from_this<PlayerTransition> {
    public:
    PlayerTransition(std::weak_ptr<PlayerController> player, std::function<std::shared_ptr<Transport>()> source)
        : player_(std::move(player)), source_(std::move(source)) {}
    // The drag that closes it.
    void attach(const std::shared_ptr<morphglass::View> &view);
    // Whether it is as wide as the capsule. Beside more controls it grows from the picture instead, as anything that
    // zooms.
    bool fits() const;

    std::shared_ptr<morphglass::AnimatedTransitioning> animationControllerForPresentedController(
        const std::shared_ptr<morphglass::ViewController> &presented,
        const std::shared_ptr<morphglass::ViewController> &presenting,
        const std::shared_ptr<morphglass::ViewController> &source
    ) override;
    std::shared_ptr<morphglass::AnimatedTransitioning>
    animationControllerForDismissedController(const std::shared_ptr<morphglass::ViewController> &dismissed) override;
    std::shared_ptr<morphglass::InteractiveTransitioning>
    interactionControllerForDismissal(const std::shared_ptr<morphglass::AnimatedTransitioning> &animator) override;

    void startInteractiveTransition(const std::shared_ptr<morphglass::TransitionContext> &context) override;
    bool gestureRecognizerShouldBegin(const morphglass::GestureRecognizer &recognizer) override;
    // Scrolling waits until the drag is known not to be this one.
    bool shouldBeRequiredToFailBy(
        const morphglass::GestureRecognizer &recognizer, const morphglass::GestureRecognizer &other
    ) override;

    private:
    std::shared_ptr<morphglass::AnimatedTransitioning> grow(bool opens);
    void handlePan(morphglass::PanGestureRecognizer &pan);

    std::weak_ptr<PlayerController> player_;
    std::function<std::shared_ptr<Transport>()> source_;
    std::shared_ptr<morphglass::PanGestureRecognizer> pan_;
    std::weak_ptr<PlayerGrowth> growth_;
    std::weak_ptr<morphglass::TransitionContext> context_;
    bool starting_ = false;
};

} // namespace music
