#pragma once

#include "Crop.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Gestures/PanGestureRecognizer/PanGestureRecognizer.h"
#include "Morphglass/Gestures/PinchGestureRecognizer/PinchGestureRecognizer.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Morphglass/Views/Slider/Slider.h"
#include <functional>

namespace music {

// Lets the user drag a picture and bring it closer until the part that is wanted is in the square.
class Cropper final : public morphglass::ViewController {
    public:
    // Gets why it was not used, or nothing.
    using Answer = std::function<void(const std::string &error)>;
    // Gets the square in pixels.
    using Use = std::function<void(int x, int y, int side, const Answer &answer)>;

    // For a navigation controller of its own. With `round` it is shown as the circle that a photo of an account is.
    static std::shared_ptr<Cropper> create(std::shared_ptr<const morphglass::Image> image, bool round, Use use);

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;

    private:
    void dragged(morphglass::PanGestureRecognizer &gesture);
    void pinched(morphglass::PinchGestureRecognizer &gesture);
    void place();
    void use();

    std::shared_ptr<const morphglass::Image> image_;
    bool round_ = false;
    Use use_;
    Crop crop_;
    std::shared_ptr<morphglass::View> frame_;
    std::shared_ptr<morphglass::ImageView> picture_;
    std::shared_ptr<morphglass::Slider> zoom_;
    std::shared_ptr<morphglass::BarButtonItem> done_;
};

} // namespace music
