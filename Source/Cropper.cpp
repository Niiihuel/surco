#include "Cropper.h"
#include "Actions.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Words.h"
#include <cmath>

using namespace morphglass;

namespace music {

std::shared_ptr<Cropper> Cropper::create(std::shared_ptr<const Image> image, bool round, Use use) {
    auto controller = std::make_shared<Cropper>();
    controller->crop_.width = image->pixelSize().width;
    controller->crop_.height = image->pixelSize().height;
    controller->crop_.moveTo(controller->crop_.width / 2, controller->crop_.height / 2);
    controller->image_ = std::move(image);
    controller->round_ = round;
    controller->use_ = std::move(use);
    return controller;
}

void Cropper::viewDidLoad() {
    ViewController::viewDidLoad();
    setTitle(tr("Move and Scale"));
    const auto self = std::static_pointer_cast<Cropper>(shared_from_this());
    const auto weak = std::weak_ptr(self);
    navigationItem()->setLeftBarButtonItem(BarButtonItem::systemItem(BarButtonSystemItem::Close, [weak] {
        if (const auto controller = weak.lock()) {
            controller->dismiss(true);
        }
    }));
    done_ = std::make_shared<BarButtonItem>(tr("Use"), [weak] {
        if (const auto controller = weak.lock()) {
            controller->use();
        }
    });
    done_->setImage(symbol("checkmark", 18, ImageSymbolWeight::Semibold));
    done_->setProminent(true);
    navigationItem()->setRightBarButtonItem(done_);
    // A drag moves the picture and does not take the sheet away.
    navigationController()->setModalInPresentation(true);

    frame_ = std::make_shared<View>();
    frame_->setClipsToBounds(true);
    picture_ = std::make_shared<ImageView>(image_);
    frame_->addSubview(picture_);
    view()->addSubview(frame_);
    const auto drag = std::make_shared<PanGestureRecognizer>();
    drag->addTarget(self, &Cropper::dragged);
    frame_->addGestureRecognizer(drag);
    const auto pinch = std::make_shared<PinchGestureRecognizer>();
    pinch->addTarget(self, &Cropper::pinched);
    frame_->addGestureRecognizer(pinch);

    // For a mouse, which cannot pinch.
    zoom_ = std::make_shared<Slider>();
    zoom_->setMinimumValue(1);
    zoom_->setMaximumValue(Crop::closest);
    zoom_->setValue(1);
    zoom_->setMinimumValueImage(symbol("minus", 13));
    zoom_->setMaximumValueImage(symbol("plus", 13));
    zoom_->setAccessibilityLabel(tr("Zoom"));
    zoom_->addAction(
        [weak](const std::shared_ptr<Control> &control) {
            if (const auto controller = weak.lock()) {
                controller->crop_.zoomTo(std::static_pointer_cast<Slider>(control)->value());
                controller->place();
            }
        },
        ControlEvent::ValueChanged
    );
    view()->addSubview(zoom_);
}

void Cropper::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    constexpr double margin = 20;
    constexpr double slider = 44;
    const auto size = view()->bounds().size;
    const auto safe = view()->safeAreaInsets();
    const double room = size.height - safe.top - safe.bottom - slider - 3 * margin;
    const double side = std::max(1.0, std::min(size.width - 2 * margin, room));
    frame_->setFrame({(size.width - side) / 2, safe.top + margin, side, side});
    frame_->layer()->setCornerRadius(round_ ? side / 2 : 10);
    zoom_->setFrame({(size.width - side) / 2, safe.top + 2 * margin + side, side, slider});
    place();
}

void Cropper::dragged(PanGestureRecognizer &gesture) {
    const auto moved = gesture.translationInView(frame_).value_or(lightmorph::Point{});
    gesture.setTranslation({0, 0}, frame_);
    const double pixels = crop_.side() / std::max(1.0, frame_->bounds().size.width);
    crop_.moveTo(crop_.x - moved.x * pixels, crop_.y - moved.y * pixels);
    place();
}

void Cropper::pinched(PinchGestureRecognizer &gesture) {
    crop_.zoomTo(crop_.zoom * gesture.scale());
    gesture.setScale(1);
    zoom_->setValue(float(crop_.zoom));
    place();
}

void Cropper::place() {
    const double side = crop_.side();
    const double scale = frame_->bounds().size.width / side;
    picture_->setFrame({(side / 2 - crop_.x) * scale, (side / 2 - crop_.y) * scale, crop_.width * scale, crop_.height * scale});
}

void Cropper::use() {
    done_->setEnabled(false);
    const int side = std::max(1, int(crop_.side()));
    const int x = std::clamp(int(std::lround(crop_.x - side / 2.0)), 0, int(crop_.width) - side);
    const int y = std::clamp(int(std::lround(crop_.y - side / 2.0)), 0, int(crop_.height) - side);
    use_(x, y, side, [weak = std::weak_ptr(std::static_pointer_cast<Cropper>(shared_from_this()))](const std::string &error) {
        const auto controller = weak.lock();
        if (!controller) {
            return;
        }
        if (error.empty()) {
            controller->dismiss(true);
            return;
        }
        controller->done_->setEnabled(true);
        showProblem(tr("Could Not Change the Photo"), sentence(error));
    });
}

} // namespace music
