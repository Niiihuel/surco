#include "DevicesController.h"
#include "Cells.h"
#include "Morphglass/Controllers/Presentation/PopoverPresentationController.h"
#include "Words.h"
#include <algorithm>

using namespace morphglass;

namespace music {
namespace {
constexpr double width = 280;
constexpr double margin = 8;
constexpr double rowHeight = 40;
// The volume's, with the line below it.
constexpr double top = 58;
} // namespace

class DevicesController::Row final : public View {
    public:
    void create() {
        icon_ = std::make_shared<ImageView>(symbol("laptopcomputer", 17));
        check_ = std::make_shared<ImageView>(symbol("checkmark", 14));
        for (const auto &image : {icon_, check_}) {
            image->setContentGravity(lightmorph::ContentGravity::Center);
            // Not the accent, which a red cover hides.
            image->setTintColor(Color::label());
            addSubview(image);
        }
        name_ = makeLabel(15, FontWeight::Regular);
        name_->setText(tr("This Device"));
        addSubview(name_);
    }

    protected:
    void layoutSubviews() override {
        View::layoutSubviews();
        const auto size = bounds().size;
        icon_->setFrame({6, 0, 32, size.height});
        name_->setFrame({46, 0, std::max(0.0, size.width - 46 - 38), size.height});
        check_->setFrame({size.width - 36, 0, 30, size.height});
    }

    private:
    std::shared_ptr<ImageView> icon_;
    std::shared_ptr<Label> name_;
    std::shared_ptr<ImageView> check_;
};

std::shared_ptr<DevicesController> DevicesController::create(const std::shared_ptr<View> &source) {
    auto controller = std::make_shared<DevicesController>();
    controller->setPreferredContentSize({width, top + rowHeight + margin});
    controller->setModalPresentationStyle(PresentationStyle::Popover);
    controller->popoverPresentationController()->setSourceView(source);
    return controller;
}

void DevicesController::viewDidLoad() {
    ViewController::viewDidLoad();
    volume_ = std::make_shared<Slider>();
    volume_->setSliderStyle(SliderStyle::Thumbless);
    volume_->setMinimumValueImage(symbol("speaker.fill", 13));
    volume_->setMaximumValueImage(symbol("speaker.wave.3.fill", 13));
    volume_->setTintColor(Color::secondaryLabel());
    volume_->setMinimumTrackTintColor(Color::label());
    volume_->addAction(
        [](const std::shared_ptr<Control> &control) {
            Engine::shared().perform(MusicActionVolume, std::static_pointer_cast<Slider>(control)->value());
        },
        ControlEvent::ValueChanged
    );
    line_ = std::make_shared<View>();
    line_->setBackgroundColor(Color::separator());
    view()->addSubview(volume_);
    view()->addSubview(line_);
    row_ = std::make_shared<Row>();
    row_->create();
    view()->addSubview(row_);
    closeWithEscape(*this);
    Engine::shared().observe(shared_from_this(), [this] { stateChanged(); });
    stateChanged();
}

void DevicesController::stateChanged() {
    if (!volume_->isTracking()) {
        volume_->setValue(float(Engine::shared().state().volume));
    }
}

void DevicesController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto safe = view()->safeAreaInsets();
    const double room = view()->bounds().size.width - safe.left - safe.right;
    volume_->setFrame({safe.left + 16, safe.top + 9, room - 32, 34});
    line_->setFrame({safe.left + 16, safe.top + top - 6, room - 32, 0.5});
    row_->setFrame({safe.left + margin, safe.top + top, room - 2 * margin, rowHeight});
}

} // namespace music
