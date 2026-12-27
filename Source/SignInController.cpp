#include "SignInController.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/Presentation/SheetPresentationController.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"

using namespace morphglass;

namespace music {
namespace {
constexpr lightmorph::Size sheetSize{380, 372};
constexpr double margin = 28;
constexpr double tileSide = 84;
constexpr double buttonHeight = 50;
// Long enough to be read, before it goes by itself.
constexpr double greeting = 2.4;

// The engine's reasons begin in lower case.
std::string sentence(std::string reason) {
    if (!reason.empty()) {
        reason[0] = char(std::toupper(static_cast<unsigned char>(reason[0])));
        reason += reason.back() == '.' ? "" : ".";
    }
    return reason;
}
} // namespace

std::shared_ptr<SignInController> SignInController::create(std::string cookies) {
    auto controller = std::make_shared<SignInController>();
    controller->cookies_ = std::move(cookies);
    controller->setModalPresentationStyle(PresentationStyle::FormSheet);
    controller->setPreferredContentSize(sheetSize);
    controller->sheetPresentationController()->setDetents({SheetPresentationController::Detent::custom(
        "sign-in", [](const auto &) { return sheetSize.height; }
    )});
    return controller;
}

std::shared_ptr<SignInController> SignInController::self() {
    return std::static_pointer_cast<SignInController>(shared_from_this());
}

void SignInController::viewDidLoad() {
    ViewController::viewDidLoad();
    tile_ = std::make_shared<View>();
    tile_->layer()->setCornerRadius(19);
    tile_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
    mark_ = std::make_shared<ImageView>();
    mark_->setContentGravity(lightmorph::ContentGravity::Center);
    title_ = makeLabel(22, FontWeight::Bold);
    text_ = makeLabel(15, FontWeight::Regular, Color::secondaryLabel());
    for (const auto &label : {title_, text_}) {
        label->setTextAlignment(TextAlignment::Center);
        label->setNumberOfLines(3);
    }
    wheel_ = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Medium);
    first_ = std::make_shared<Button>();
    second_ = std::make_shared<Button>();
    const auto weak = std::weak_ptr(self());
    first_->setAction([weak](const std::shared_ptr<Control> &) {
        if (const auto controller = weak.lock()) {
            controller->step_ == Step::Failed ? controller->start() : controller->close();
        }
    });
    second_->setAction([weak](const std::shared_ptr<Control> &) {
        if (const auto controller = weak.lock()) {
            controller->close();
        }
    });
    const std::vector<std::shared_ptr<View>> views{tile_, mark_, title_, text_, wheel_, first_, second_};
    for (const auto &item : views) {
        view()->addSubview(item);
    }
    closeWithEscape(*this);
    start();
}

void SignInController::start() {
    if (step_ == Step::Failed && !cookies_.empty()) {
        // Those did not work: from Spotify's page again.
        dismiss(true, [](bool) { Engine::shared().signIn(); });
        return;
    }
    const bool browser = cookies_.empty();
    show(
        Step::Waiting, browser ? "Sign In to Spotify" : "Signing In…",
        browser ? "Finish in the window that just opened. This one will tell you when you are in."
                : "Checking your account. It only takes a moment."
    );
    Engine::shared().perform(
        MusicActionSignIn, 0, cookies_,
        [weak = std::weak_ptr(self()), now = ++try_](const std::string &error, const std::string &name) {
            const auto controller = weak.lock();
            if (!controller || controller->try_ != now) {
                return;
            }
            if (!error.empty()) {
                controller->show(Step::Failed, "You Are Not Signed In", sentence(error));
                return;
            }
            controller->show(
                Step::Done, name.empty() ? "Welcome" : "Welcome, " + name, "You are signed in. Your library is on its way."
            );
            if (const auto window = controller->view()->window()) {
                window->eventDispatcher()->addTimer(Timer::create(greeting, false, [weak](Timer &) {
                    if (const auto shown = weak.lock()) {
                        shown->close();
                    }
                }));
            }
        }
    );
}

void SignInController::show(Step step, const std::string &title, const std::string &text) {
    step_ = step;
    title_->setText(title);
    text_->setText(text);
    const bool waits = step == Step::Waiting;
    waits ? wheel_->startAnimating() : wheel_->stopAnimating();
    tile_->setBackgroundColor(waits ? accentColor() : Color::clear());
    mark_->setTintColor(waits ? Color::white() : step == Step::Done ? Color::systemGreen() : Color::systemOrange());
    mark_->setImage(
        waits ? symbol("music.note", 44)
              : symbol(step == Step::Done ? "checkmark.circle.fill" : "exclamationmark.triangle.fill", 76)
    );
    if (!waits) {
        mark_->addSymbolEffect(step == Step::Done ? SymbolEffect::bounce() : SymbolEffect::wiggle());
    }
    // Only what is done can be left by pressing around it.
    setModalInPresentation(step != Step::Done);
    first_->setHidden(waits);
    second_->setHidden(step == Step::Done);
    auto configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::ProminentGlass);
    configuration.title = step == Step::Done ? "Done" : "Try Again";
    configuration.titleFont = Font::systemFont(17, FontWeight::Semibold);
    first_->setConfiguration(configuration);
    configuration = ButtonConfiguration::glass();
    configuration.title = waits ? "Cancel" : "Not Now";
    configuration.titleFont = Font::systemFont(17, FontWeight::Regular);
    second_->setConfiguration(configuration);
    view()->setNeedsLayout();
}

void SignInController::close() {
    if (step_ == Step::Waiting) {
        ++try_;
        Engine::shared().perform(MusicActionCancelSignIn);
    }
    dismiss(true);
}

void SignInController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto size = view()->bounds().size;
    const double width = std::min(size.width - 2 * margin, 340.0);
    const double left = (size.width - width) / 2;
    const double title = title_->sizeThatFits({width, 100}).height;
    const double text = text_->sizeThatFits({width, 100}).height;
    const auto wheel = wheel_->sizeThatFits(size);
    // The buttons at the bottom, and the rest in the middle of what is left.
    const double bottom = size.height - std::max(24.0, view()->safeAreaInsets().bottom);
    const double end = bottom - buttonHeight;
    const double turning = step_ == Step::Waiting ? 24 + wheel.height : 0;
    double top = std::max(24.0, (end - tileSide - 18 - title - 8 - text - turning) / 2);
    for (const auto &item : std::vector<std::shared_ptr<View>>{tile_, mark_}) {
        item->setFrame({(size.width - tileSide) / 2, top, tileSide, tileSide});
    }
    top += tileSide + 18;
    title_->setFrame({left, top, width, title});
    top += title + 8;
    text_->setFrame({left, top, width, text});
    top += text + 24;
    wheel_->setFrame({(size.width - wheel.width) / 2, top, wheel.width, wheel.height});
    const bool both = !first_->isHidden() && !second_->isHidden();
    const double half = both ? (width - 12) / 2 : width;
    second_->setFrame({left, end, half, buttonHeight});
    first_->setFrame({both ? left + half + 12 : left, end, half, buttonHeight});
}

} // namespace music
