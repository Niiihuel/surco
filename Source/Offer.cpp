#include "Offer.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/Presentation/SheetPresentationController.h"
#include "Morphglass/Views/VisualEffectView/VisualEffectView.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;

namespace music {
namespace {
// Of the words and the buttons where the sheet is wider.
constexpr double widest = 440;
// Left around it in a window.
constexpr double around = 40;
} // namespace

struct OfferController::Measures {
    double width;
    // How tall the picture is, for each point of width: that of a cover, and the record.
    double cover;
    double record;
    double margin;
    double title;
    double text;
    double button;
    bool stacked;
};

OfferController::Measures OfferController::measures() {
    // Before it shows it is as what it will be over.
    const std::shared_ptr<ViewController> front = presentingViewController() ? self() : shell().front();
    const auto traits = front->traitCollection();
    const auto window = front->view()->window() ? front->view()->window()->bounds().size : lightmorph::Size{440, 720};
    if (!presentingViewController()) {
        most_ = window.height - 2 * around;
    }
    if (traits.horizontalSizeClass == UserInterfaceSizeClass::Compact &&
        traits.verticalSizeClass != UserInterfaceSizeClass::Compact) {
        return {window.width, 1, 0.66, 28, 28, 17, 50, true};
    }
    if (traits.verticalSizeClass == UserInterfaceSizeClass::Compact) {
        return {400, 0.72, 0.6, 24, 22, 16, 44, false};
    }
    // As wide as the window lets it, up to where it would be a page.
    return {std::min(720.0, window.width - 2 * around), 0.6, 0.5, 32, 34, 17, 44, false};
}

std::shared_ptr<OfferController> OfferController::create(Offer offer) {
    auto controller = std::make_shared<OfferController>();
    controller->offer_ = std::move(offer);
    controller->setModalPresentationStyle(PresentationStyle::FormSheet);
    controller->setPreferredContentSize({400, 480});
    const auto sheet = controller->sheetPresentationController();
    sheet->setPrefersEdgeAttachedInCompactHeight(true);
    sheet->setWidthFollowsPreferredContentSizeWhenEdgeAttached(true);
    sheet->setDetents({SheetPresentationController::Detent::custom(
        "offer", [weak = std::weak_ptr(controller)](const auto &context) -> std::optional<double> {
            const auto controller = weak.lock();
            if (!controller) {
                return std::nullopt;
            }
            controller->most_ = context.maximumDetentValue;
            controller->view();
            return std::min(controller->place({}, true), context.maximumDetentValue);
        }
    )});
    return controller;
}

std::shared_ptr<OfferController> OfferController::self() {
    return std::static_pointer_cast<OfferController>(shared_from_this());
}

void OfferController::viewDidLoad() {
    ViewController::viewDidLoad();
    view()->setTintColor(accentColor());
    record_ = RecordView::create();
    cover_ = Artwork::create();
    cover_->setUserInteractionEnabled(false);
    cover_->setShadesHandler([this](const Shades &shades) {
        shades_ = shades;
        View::animate(0.3, [this] { dress(); });
    });
    title_ = makeLabel(28, FontWeight::Bold);
    title_->setNumberOfLines(2);
    text_ = makeLabel(17, FontWeight::Regular, Color::secondaryLabel());
    text_->setNumberOfLines(4);
    for (const auto &label : {title_, text_}) {
        label->setTextAlignment(TextAlignment::Center);
    }
    const std::vector<std::shared_ptr<View>> views{record_, cover_, title_, text_};
    for (const auto &item : views) {
        view()->addSubview(item);
    }
    for (auto &button : buttons_) {
        button = std::make_shared<Button>();
        button->setAction([this, first = button == buttons_[0]](const std::shared_ptr<Control> &) {
            const auto act = first ? offer_.act : nullptr;
            act ? act() : dismiss(true);
        });
        view()->addSubview(button);
    }
    KeyCommand key;
    key.modifiers = 0;
    key.key = Key::Return;
    buttons_[0]->setKeyboardShortcut(key);
    closeWithEscape(*this);
    show(std::move(offer_));
}

void OfferController::show(Offer offer) {
    if (offer_.more && offer_.more != offer.more) {
        offer_.more->removeFromSuperview();
    }
    offer_ = std::move(offer);
    if (!record_) {
        return;
    }
    record_->setHidden(!offer_.cover.empty());
    record_->setPlays(offer_.busy);
    cover_->setHidden(offer_.cover.empty());
    cover_->setURL(largeCover(offer_.cover));
    title_->setText(offer_.title);
    text_->setText(offer_.text);
    if (offer_.more) {
        view()->addSubview(offer_.more);
    }
    fit();
}

void OfferController::traitCollectionDidChange(const TraitCollection &previous) {
    ViewController::traitCollectionDidChange(previous);
    // The view has its traits before viewDidLoad.
    if (record_ && (previous.horizontalSizeClass != traitCollection().horizontalSizeClass ||
                    previous.verticalSizeClass != traitCollection().verticalSizeClass)) {
        fit();
    }
}

void OfferController::viewWillAppear(bool animated) {
    ViewController::viewWillAppear(animated);
    const auto container = sheetPresentationController()->containerView();
    if (behind_ || !container || !isOnDesktop()) {
        return;
    }
    // The window goes back, out of focus, instead of only darker.
    behind_ = std::make_shared<VisualEffectView>(BlurEffect::effectWithBlurRadius(22));
    behind_->setUserInteractionEnabled(false);
    behind_->setFrame(container->bounds());
    behind_->setAlpha(0);
    container->insertSubview(behind_, 0);
    View::animate(animated ? 0.35 : 0, [this] { behind_->setAlpha(1); });
}

void OfferController::viewWillDisappear(bool animated) {
    ViewController::viewWillDisappear(animated);
    if (behind_) {
        View::animate(animated ? 0.25 : 0, [this] { behind_->setAlpha(0); });
    }
}

void OfferController::fit() {
    dress();
    setPreferredContentSize({measures().width, std::ceil(place({}, true))});
    view()->setNeedsLayout();
}

void OfferController::dress() {
    const auto look = measures();
    // A cover gives its own colors to the sheet, as it does to its page.
    const bool covered = !offer_.cover.empty();
    // The whole white or black: the label of a computer lets some of the ground through.
    const auto front = covered ? shades_.front : Color::dynamic([](const TraitCollection &traits) {
        return traits.userInterfaceStyle == UserInterfaceStyle::Dark ? Color::white() : Color::black();
    });
    const auto back = covered ? shades_.back : RecordView::ground();
    const auto light = shades_.front.components();
    setOverrideUserInterfaceStyle(
        !covered                                     ? UserInterfaceStyle::Unspecified
        : light.red + light.green + light.blue > 1.5 ? UserInterfaceStyle::Dark
                                                     : UserInterfaceStyle::Light
    );
    view()->setBackgroundColor(back);
    title_->setFont(Font::systemFont(look.title, FontWeight::Bold));
    title_->setTextColor(front);
    text_->setFont(Font::systemFont(look.text, FontWeight::Regular));
    text_->setTextColor(front.withAlphaComponent(0.65f));
    const std::array<const std::string *, 2> words{&offer_.go, &offer_.leave};
    for (size_t i = 0; i < buttons_.size(); ++i) {
        const bool first = i == 0;
        auto configuration = ButtonConfiguration::glass(
            first          ? ButtonConfiguration::Style::Filled
            : look.stacked ? ButtonConfiguration::Style::Plain
                           : ButtonConfiguration::Style::Glass
        );
        configuration.cornerRadius = ButtonConfiguration::capsule;
        configuration.title = *words[i];
        configuration.titleFont =
            Font::systemFont(look.stacked ? 17 : 15, first || !look.stacked ? FontWeight::Semibold : FontWeight::Regular);
        configuration.foregroundColor = first ? back : front;
        if (first) {
            configuration.backgroundColor = front;
        }
        buttons_[i]->setConfiguration(configuration);
        buttons_[i]->setHidden(words[i]->empty());
    }
}

double OfferController::place(lightmorph::Size size, bool measuring) {
    const auto look = measures();
    // The words begin where the picture is only its color.
    const double over = 14;
    if (measuring) {
        size = {look.width, most_};
    }
    const double safe = measuring ? 0 : view()->safeAreaInsets().bottom;
    const double width = std::min(size.width - 2 * look.margin, widest);
    const double left = (size.width - width) / 2;
    const double shown = double(!offer_.go.empty()) + double(!offer_.leave.empty());
    const double gap = look.stacked ? 6 : 10;
    const double buttons = look.stacked ? shown * look.button + (shown - 1) * gap : look.button;
    const double foot = look.stacked ? std::max(8.0, 20 - safe) : look.margin;
    const double title = title_->sizeThatFits({width, 200}).height;
    const double text = text_->sizeThatFits({width, 200}).height;
    // A low screen gives the words what they need first.
    const double rest = over + title + 8 + text + 24 + buttons + foot + safe;
    const double wanted = size.width * (offer_.cover.empty() ? look.record : look.cover);
    const double picture = std::clamp(size.height - rest, 0.0, wanted);
    double room = std::max(0.0, size.height - rest - picture);
    double more = 0;
    if (offer_.more) {
        const double gapOver = 18;
        more = gapOver + std::min(offer_.more->sizeThatFits({width, 200}).height, std::max(0.0, room - gapOver));
        room = more - gapOver;
    }
    const double height = picture + rest + more;
    if (measuring) {
        return height;
    }

    record_->setFrame({0, 0, size.width, picture});
    // What does not fit goes more from below than from above, where the faces are. It ends in its color, as in its page.
    cover_->setMetrics(0, size.width, picture + 24, 1);
    cover_->setEdge({.above = std::max(0.0, size.width - picture - 24) * 0.3});
    cover_->setFrame({0, 0, size.width, size.height});
    double top = picture + over;
    title_->setFrame({left, top, width, title});
    top += title + 8;
    text_->setFrame({left, top, width, text});
    if (offer_.more) {
        offer_.more->setFrame({left, top + text + 18, width, room});
    }
    top = size.height - safe - foot - buttons;
    if (look.stacked) {
        for (const auto &button : buttons_) {
            if (!button->isHidden()) {
                button->setFrame({left, top, width, look.button});
                top += look.button + gap;
            }
        }
    } else {
        // The one that does it at the right.
        const double each = shown > 1 ? (width - gap) / 2 : width;
        buttons_[0]->setFrame({left + width - each, top, each, look.button});
        buttons_[1]->setFrame({left, top, each, look.button});
    }
    return height;
}

void OfferController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    if (const auto container = behind_ ? behind_->superview() : nullptr) {
        behind_->setFrame(container->bounds());
    }
    place(view()->bounds().size, false);
}

} // namespace music
