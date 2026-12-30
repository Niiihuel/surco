#include "Updates.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"
#include "Morphglass/Views/ProgressView/ProgressView.h"
#include "Morphglass/Views/ScrollView/ScrollView.h"
#include "News.h"
#include "Notice.h"
#include "Offer.h"
#include "Words.h"
#include <algorithm>
#include <sstream>

using namespace morphglass;

namespace music {
namespace {
// After the app opened, which has better things to do at first, and then.
constexpr double firstLook = 8;
constexpr double betweenLooks = 6 * 60 * 60;
constexpr double noticeSeconds = 8;

enum class Step { None, Looking, Current, Found, Coming, Ready, Failed };

// There is one app, so there is one of these. It goes on while its sheet is closed.
struct Update {
    Step step = Step::None;
    std::string version;
    std::string page;
    std::string notes;
    std::string error;
    // What opens in place of this app.
    std::string program;
    std::weak_ptr<OfferController> sheet;
};
Update &update() {
    static Update update;
    return update;
}

void look(bool asked);
void install();

// What is new in a version, which scrolls if there is much of it, and where to read about it.
class NotesView final : public ScrollView {
    public:
    void configure() {
        const auto heading = makeLabel(15, FontWeight::Semibold);
        heading->setText(tr("What’s New"));
        lines_.push_back(heading);
        std::istringstream notes(update().notes);
        for (std::string line; std::getline(notes, line);) {
            // As plain text: without the marks of its titles and lists.
            line.erase(0, std::min(line.size(), line.find_first_not_of("#-* ")));
            if (!line.empty()) {
                const auto text = makeLabel(15, FontWeight::Regular);
                text->setNumberOfLines(0);
                text->setText(line);
                lines_.push_back(text);
            }
        }
        const auto link = std::make_shared<Button>();
        auto configuration = link->configuration().value_or(ButtonConfiguration{});
        configuration.title = tr("Read More");
        configuration.titleFont = Font::systemFont(15, FontWeight::Regular);
        configuration.contentInsets = {};
        link->setConfiguration(configuration);
        link->setAction([](const std::shared_ptr<Control> &) { Application::openURL(update().page); });
        lines_.push_back(link);
        for (const auto &line : lines_) {
            addSubview(line);
        }
    }

    lightmorph::Size sizeThatFits(lightmorph::Size size) const override {
        double height = 0;
        for (const auto &line : lines_) {
            height += line->sizeThatFits({size.width, 1000}).height + gap;
        }
        return {size.width, std::min(size.height, height - gap)};
    }

    protected:
    void layoutSubviews() override {
        ScrollView::layoutSubviews();
        const double width = bounds().size.width;
        double top = 0;
        for (const auto &line : lines_) {
            const auto size = line->sizeThatFits({width, 1000});
            line->setFrame({0, top, line == lines_.back() ? size.width : width, size.height});
            top += size.height + gap;
        }
        setContentSize({width, top - gap});
    }

    private:
    static constexpr double gap = 8;
    std::vector<std::shared_ptr<View>> lines_;
};

// What the sheet says at each step.
Offer offerOf(const Update &now) {
    const auto name = now.version.empty() ? "Surco" : "Surco " + now.version;
    Offer offer;
    offer.title = name;
    offer.leave = tr("Later");
    switch (now.step) {
        case Step::None:
        case Step::Looking: {
            const auto wheel = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Medium);
            wheel->startAnimating();
            offer.title = tr("Software Update");
            offer.text = tr("Checking for updates…");
            offer.more = wheel;
            offer.leave = tr("Cancel");
            offer.busy = true;
            break;
        }
        case Step::Current:
            offer.title = tr("Surco is up to date.");
            offer.text = std::string(tr("You have the latest version, ")) + MUSIC_VERSION ".";
            offer.go = tr("Done");
            offer.leave.clear();
            break;
        case Step::Found: {
            const auto notes = std::make_shared<NotesView>();
            notes->configure();
            offer.text = std::string(tr("A new version is here. You have ")) + MUSIC_VERSION ".";
            offer.more = notes;
            offer.go = tr("Update Now");
            offer.act = install;
            break;
        }
        case Step::Coming: {
            const auto bar = std::make_shared<ProgressView>();
            Engine::shared().observe(bar, [weak = std::weak_ptr(bar)] {
                if (const auto bar = weak.lock()) {
                    bar->setProgress(float(Engine::shared().state().update), true);
                }
            });
            offer.text = tr("Downloading. The music goes on, and you can close this.");
            offer.more = bar;
            offer.busy = true;
            offer.leave = tr("Close");
            break;
        }
        case Step::Ready:
#ifdef __ANDROID__
            offer.text = tr("Ready. Surco closes to install it. Then open it again.");
            offer.go = tr("Install Now");
#else
            offer.text = tr("Ready. The music stops while Surco opens again.");
            offer.go = tr("Restart Now");
#endif
            offer.act = [] { Engine::shared().restart(update().program); };
            break;
        case Step::Failed:
            offer.title = tr("Could Not Update");
            offer.text = now.error;
            offer.go = tr("Try Again");
            offer.leave = tr("Close");
            offer.act = [] {
                auto &now = update();
                // What is already here does not come again.
                now.version.empty() ? look(true) : now.program.empty() ? install() : Engine::shared().restart(now.program);
            };
            break;
    }
    return offer;
}

// Tells it where it shows, or else in a notice, if there is something to tell.
void arrive(Step step, const char *notice = nullptr) {
    update().step = step;
    const auto sheet = update().sheet.lock();
    if (sheet && sheet->presentingViewController()) {
        sheet->show(offerOf(update()));
    } else if (notice && step == Step::Found && !isOnDesktop()) {
        // Once, and then it waits in the button of Home.
        if (canInterrupt() && tellsVersion(update().version)) {
            showUpdate();
        }
    } else if (notice) {
        showNotice({notice, "Surco " + update().version, {}, {}, showUpdate, noticeSeconds, makeAppIcon(noticeSide), true});
    }
    Engine::shared().notify();
}

void look(bool asked) {
    if (asked) {
        arrive(Step::Looking);
    }
    Engine::shared().perform(
        MusicActionFindUpdate, 0, MUSIC_VERSION, [asked](const std::string &error, const std::string &answer) {
            auto &now = update();
            // What nobody asked for does not get in the way of what somebody did.
            if (now.step != (asked ? Step::Looking : Step::None)) {
                return;
            }
            now.version.clear();
            if (!error.empty() || answer.empty()) {
                now.error = sentence(error);
                arrive(!asked ? Step::None : error.empty() ? Step::Current : Step::Failed);
                return;
            }
            std::istringstream lines(answer);
            std::getline(lines, now.version);
            std::getline(lines, now.page);
            now.notes.assign(std::istreambuf_iterator<char>(lines), {});
            arrive(Step::Found, tr("Update Available"));
        }
    );
}

void install() {
    arrive(Step::Coming);
    Engine::shared().perform(MusicActionUpdate, 0, {}, [](const std::string &error, const std::string &program) {
        update().error = sentence(error);
        update().program = program;
#ifdef __ANDROID__
        const auto ready = tr("Ready to Install");
#else
        const auto ready = tr("Restart to Update");
#endif
        error.empty() ? arrive(Step::Ready, ready) : arrive(Step::Failed, tr("Could Not Update"));
    });
}
} // namespace

bool canUpdate() {
    return Engine::shared().canRestart();
}

bool hasUpdate() {
    return !update().version.empty();
}

std::string updateTitle() {
    return !hasUpdate() ? tr("Check for Updates…") : tr("Update to ") + update().version + "…";
}

void showUpdate() {
    auto &now = update();
    if (const auto sheet = now.sheet.lock(); sheet && sheet->presentingViewController()) {
        return;
    }
    hideNotice();
    const auto sheet = OfferController::create(offerOf(now));
    now.sheet = sheet;
    shell().front()->present(sheet);
    if (now.version.empty()) {
        look(true);
    }
}

void failUpdate(const std::string &reason) {
    update().error = reason.empty() ? tr("The installation was canceled.") : reason;
    arrive(Step::Failed, tr("Could Not Update"));
}

void watchForUpdates(Window &window) {
    if (!canUpdate()) {
        return;
    }
    const auto work = [](Timer &) {
        auto &now = update();
        const bool idle = now.step == Step::None || now.step == Step::Current || now.step == Step::Failed;
        // Whoever asked still reads what came of it.
        const auto sheet = now.sheet.lock();
        const bool isShown = sheet && sheet->presentingViewController();
        if (!isShown && Engine::shared().settings().checksForUpdates && now.version.empty() && idle) {
            now.step = Step::None;
            look(false);
        }
    };
    window.eventDispatcher()->addTimer(Timer::create(firstLook, false, work));
    window.eventDispatcher()->addTimer(Timer::create(betweenLooks, true, work));
}

} // namespace music
