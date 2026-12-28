#include "Notice.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/Control/Control.h"
#include "Morphglass/Views/VisualEffectView/VisualEffectView.h"
#include <algorithm>

using namespace morphglass;

namespace music {
namespace {
// As Apple Music has it: 51 tall, 18 over what plays.
constexpr double height = 52;
constexpr double inset = 10;
constexpr double gap = 16;
constexpr double widest = 320;
// From the right side, and from the top to where the buttons of a page end.
constexpr double corner = 20;
constexpr double bar = 76;

class NoticeView final : public Control {
    public:
    void configure(const Notice &notice) {
        open_ = notice.open;
        seconds_ = notice.seconds;
        layer()->setShadowColor(lightmorph::Color{0, 0, 0, 1});
        layer()->setShadowOpacity(0.18f);
        layer()->setShadowRadius(14);
        layer()->setShadowPathIsBounds(true);
        layer()->setCornerRadius(16);
        ground_ = std::make_shared<VisualEffectView>(BlurEffect::effectWithStyle(BlurEffectStyle::SystemThickMaterial));
        ground_->setContinuousCornerRadius(16);
        ground_->setUserInteractionEnabled(false);
        addSubview(ground_);
        if (notice.picture) {
            picture_ = notice.picture;
        } else if (notice.symbol.empty()) {
            const auto cover = makeCover(6);
            cover->setURL(smallCover(notice.cover));
            picture_ = cover;
        } else {
            // As the cover of the favorites is.
            picture_ = std::make_shared<View>();
            picture_->setBackgroundColor(Color(0.93f, 0.93f, 0.94f));
            picture_->layer()->setCornerRadius(6);
            mark_ = std::make_shared<ImageView>(symbol(notice.symbol, 18));
            mark_->setTintColor(Color(0.98f, 0.14f, 0.23f));
            mark_->setContentGravity(lightmorph::ContentGravity::Center);
            picture_->addSubview(mark_);
        }
        text_ = makeLabel(12, FontWeight::Regular, Color::secondaryLabel());
        text_->setText(notice.text);
        name_ = makeLabel(14, FontWeight::Semibold);
        name_->setText(notice.name);
        arrow_ = std::make_shared<ImageView>(symbol("chevron.forward", 11, ImageSymbolWeight::Bold));
        arrow_->setTintColor(Color::secondaryLabel());
        arrow_->setContentGravity(lightmorph::ContentGravity::Center);
        arrow_->setHidden(!open_);
        const std::vector<std::shared_ptr<View>> views{picture_, text_, name_, arrow_};
        for (const auto &view : views) {
            view->setUserInteractionEnabled(false);
            addSubview(view);
        }
        setAction([this](const std::shared_ptr<Control> &) {
            const auto open = open_;
            leave();
            if (open) {
                open();
            }
        });
    }

    double fittingWidth() const {
        const double text = text_->sizeThatFits({widest, height}).width;
        const double name = name_->sizeThatFits({widest, height}).width + (open_ ? 14 : 0);
        return std::min(widest, std::ceil(std::max(text, name)) + inset + side + 10 + 18);
    }

    void arrive(Window &window) {
        setAlpha(0);
        setTransform(lightmorph::Transform3D::scale(0.86, 0.86));
        View::animate(0.45, 0, 0.8, 0, AnimationOptions{}, [this] {
            setAlpha(1);
            setTransform(lightmorph::Transform3D::identity);
        });
        if (mark_) {
            mark_->addSymbolEffect(SymbolEffect::bounce());
        }
        timer_ = Timer::create(seconds_, false, [weak = weak()](Timer &) {
            if (const auto view = weak.lock()) {
                view->leave();
            }
        });
        window.eventDispatcher()->addTimer(timer_);
    }

    void leave() {
        if (std::exchange(gone_, true)) {
            return;
        }
        timer_->invalidate();
        setUserInteractionEnabled(false);
        View::animate(
            0.25,
            [this] {
                setAlpha(0);
                setTransform(lightmorph::Transform3D::scale(0.92, 0.92));
            },
            [view = shared_from_this()](bool) { std::static_pointer_cast<View>(view)->removeFromSuperview(); }
        );
    }

    protected:
    void layoutSubviews() override {
        Control::layoutSubviews();
        const double width = bounds().size.width;
        ground_->setFrame({0, 0, width, height});
        picture_->setFrame({inset, (height - side) / 2, side, side});
        if (mark_) {
            mark_->setFrame({0, 0, side, side});
        }
        const double left = inset + side + 10;
        const double room = width - left - 8;
        text_->setFrame({left, 9, room, 16});
        const double name = std::min(room - (open_ ? 14 : 0), std::ceil(name_->sizeThatFits({room, height}).width));
        name_->setFrame({left, 25, name, 18});
        arrow_->setFrame({left + name + 2, 25, 12, 18});
    }

    void stateDidChange() override {
        Control::stateDidChange();
        if (text_) {
            for (const auto &label : {text_, name_}) {
                label->setAlpha(isHighlighted() ? 0.6 : 1);
            }
        }
    }

    ControlEvent controlEventsForActionTriggered() const override {
        return ControlEvent::TouchUpInside;
    }

    private:
    static constexpr double side = noticeSide;

    std::weak_ptr<NoticeView> weak() {
        return std::static_pointer_cast<NoticeView>(shared_from_this());
    }

    std::function<void()> open_;
    double seconds_ = 0;
    std::shared_ptr<VisualEffectView> ground_;
    std::shared_ptr<View> picture_;
    std::shared_ptr<ImageView> mark_;
    std::shared_ptr<Label> text_;
    std::shared_ptr<Label> name_;
    std::shared_ptr<ImageView> arrow_;
    std::shared_ptr<Timer> timer_;
    bool gone_ = false;
};
std::weak_ptr<NoticeView> last;
} // namespace

void hideNotice() {
    if (const auto view = last.lock()) {
        view->leave();
    }
}

void showNotice(const Notice &notice) {
    const auto window = shell().front()->view()->window();
    if (!window) {
        return;
    }
    hideNotice();
    const auto view = std::make_shared<NoticeView>();
    last = view;
    view->configure(notice);
    const auto size = window->bounds().size;
    const double width = std::min(view->fittingWidth(), size.width - 2 * gap);
    const auto transport = shell().transport();
    // At the top of the player, whose buttons are at the bottom and whose picture is dark.
    auto middle = transport ? lightmorph::Point{transport->x, transport->y - gap - height / 2}
                                  : lightmorph::Point{size.width / 2, window->safeAreaInsets().top + 26 + height / 2};
    if (!transport) {
        view->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
    }
    if (notice.isNews && transport && isOnDesktop()) {
        middle = {size.width - corner - width / 2, window->safeAreaInsets().top + bar + height / 2};
    }
    view->setFrame({middle.x - width / 2, middle.y - height / 2, width, height});
    window->addSubview(view);
    view->arrive(*window);
}

} // namespace music
