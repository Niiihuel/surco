#include "DevicesController.h"
#include "Cells.h"
#include "Morphglass/Controllers/Presentation/PopoverPresentationController.h"
#include "Morphglass/Gestures/HoverGestureRecognizer/HoverGestureRecognizer.h"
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

class DevicesController::Row final : public Control {
    public:
    void configure(const Item &device) {
        layer()->setCornerRadius(10);
        layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        icon_ = std::make_shared<ImageView>(symbol(deviceSymbol(device.subtitle), 17));
        check_ = std::make_shared<ImageView>(symbol("checkmark", 14));
        for (const auto &image : {icon_, check_}) {
            image->setContentGravity(lightmorph::ContentGravity::Center);
            // Not the accent, which a red cover hides.
            image->setTintColor(Color::label());
        }
        name_ = makeLabel(15, FontWeight::Regular);
        name_->setText(device.name);
        const std::vector<std::shared_ptr<View>> views{icon_, name_, check_};
        for (const auto &view : views) {
            view->setUserInteractionEnabled(false);
            addSubview(view);
        }
        const auto hover = std::make_shared<HoverGestureRecognizer>();
        hover->addTarget(std::static_pointer_cast<Row>(shared_from_this()), &Row::hover);
        addGestureRecognizer(hover);
        stateDidChange();
    }

    protected:
    void stateDidChange() override {
        Control::stateDidChange();
        check_->setHidden(!isSelected());
        setBackgroundColor(
            isHighlighted() ? Color::secondarySystemFill() : hovered_ ? Color::tertiarySystemFill() : Color::clear()
        );
    }

    void layoutSubviews() override {
        Control::layoutSubviews();
        const auto size = bounds().size;
        icon_->setFrame({6, 0, 32, size.height});
        name_->setFrame({46, 0, std::max(0.0, size.width - 46 - 38), size.height});
        check_->setFrame({size.width - 36, 0, 30, size.height});
    }

    private:
    void hover(HoverGestureRecognizer &gesture) {
        hovered_ = gesture.state() == GestureState::Began || gesture.state() == GestureState::Changed;
        stateDidChange();
    }

    std::shared_ptr<ImageView> icon_;
    std::shared_ptr<Label> name_;
    std::shared_ptr<ImageView> check_;
    bool hovered_ = false;
};

std::shared_ptr<DevicesController>
DevicesController::create(std::vector<Item> devices, const std::shared_ptr<View> &source) {
    auto controller = std::make_shared<DevicesController>();
    controller->setPreferredContentSize({width, top + rowHeight * double(devices.size()) + margin});
    controller->devices_ = std::move(devices);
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
    for (size_t i = 0; i < devices_.size(); ++i) {
        auto row = std::make_shared<Row>();
        row->configure(devices_[i]);
        row->setSelected(devices_[i].enabled);
        row->addAction([this, i](const std::shared_ptr<Control> &) { choose(i); }, ControlEvent::TouchUpInside);
        view()->addSubview(row);
        rows_.push_back(std::move(row));
    }
    closeWithEscape(*this);
    Engine::shared().observe(shared_from_this(), [this] { stateChanged(); });
    stateChanged();
}

void DevicesController::choose(size_t index) {
    for (size_t i = 0; i < rows_.size(); ++i) {
        rows_[i]->setSelected(i == index);
    }
    Engine::shared().perform(MusicActionDevice, 0, devices_[index].address);
}

void DevicesController::stateChanged() {
    const auto &state = Engine::shared().state();
    if (!volume_->isTracking()) {
        volume_->setValue(float(state.volume));
    }
    if (state.error.empty()) {
        return;
    }
    // The one that was chosen did not answer: back to the one that sounds.
    const auto &name = state.device.empty() ? tr("This Device") : state.device;
    if (std::ranges::find(devices_, name, &Item::name) != devices_.end()) {
        for (size_t i = 0; i < rows_.size(); ++i) {
            rows_[i]->setSelected(devices_[i].name == name);
        }
    }
}

void DevicesController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto safe = view()->safeAreaInsets();
    const double room = view()->bounds().size.width - safe.left - safe.right;
    volume_->setFrame({safe.left + 16, safe.top + 9, room - 32, 34});
    line_->setFrame({safe.left + 16, safe.top + top - 6, room - 32, 0.5});
    for (size_t i = 0; i < rows_.size(); ++i) {
        rows_[i]->setFrame({safe.left + margin, safe.top + top + rowHeight * double(i), room - 2 * margin, rowHeight});
    }
}

} // namespace music
