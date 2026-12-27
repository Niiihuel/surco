#include "Updates.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"
#include "Morphglass/Views/Form/Form.h"
#include "Morphglass/Views/ProgressView/ProgressView.h"
#include "Notice.h"
#include "Words.h"
#include <array>
#include <sstream>

using namespace morphglass;

namespace music {
namespace {
// After the app opened, which has better things to do at first, and then.
constexpr double firstLook = 8;
constexpr double betweenLooks = 6 * 60 * 60;
constexpr double noticeSeconds = 8;
constexpr double sheetWidth = 460;
constexpr double tallest = 560;
constexpr double margin = 20;
// Where what it says begins, under its name.
constexpr double top = 40;
constexpr double buttonHeight = 36;

enum class Step { None, Looking, Current, Found, Coming, Ready, Failed };

class UpdateController;

// There is one app, so there is one of these. It goes on while its sheet is closed.
struct Update {
    Step step = Step::None;
    std::string version;
    std::string page;
    std::string notes;
    std::string error;
    // What opens in place of this app.
    std::string program;
    std::weak_ptr<UpdateController> sheet;
};
Update &update() {
    static Update update;
    return update;
}

void look(bool asked);
void install();

// As a system shows its own: what it is, what is new in it and what to do with it.
class UpdateController final : public ViewController {
    public:
    void show() {
        if (!isViewLoaded()) {
            return;
        }
        const auto &now = update();
        const auto name = "Surco " + now.version;
        // The one at the right and the one beside it.
        std::array<std::string, 2> words;
        switch (now.step) {
            case Step::None:
            case Step::Looking:
                app_->configure("Surco", tr("Checking for updates…"));
                words = {"", tr("Cancel")};
                break;
            case Step::Current:
                app_->configure("Surco " MUSIC_VERSION, tr("Surco is up to date."));
                words = {tr("Done"), ""};
                break;
            case Step::Found:
                app_->configure(name, std::string(tr("You have ")) + MUSIC_VERSION ".");
                words = {tr("Update Now"), tr("Later")};
                break;
            case Step::Coming:
                app_->configure(name, tr("Downloading. The music goes on, and you can close this."));
                words = {"", tr("Close")};
                break;
            case Step::Ready:
                app_->configure(name, tr("Ready. The music stops while Surco opens again."));
                words = {tr("Restart Now"), tr("Later")};
                break;
            case Step::Failed:
                app_->configure(now.version.empty() ? "Surco" : name, now.error);
                words = {tr("Try Again"), tr("Close")};
                break;
        }
        const bool looks = now.step == Step::Looking || now.step == Step::None;
        looks ? wheel_->startAnimating() : wheel_->stopAnimating();
        std::vector<FormSection> sections{{{}, {FormRow::content(app_)}, {}}};
        if (now.step == Step::Coming) {
            sections[0].rows.push_back(FormRow::content(bar_));
        }
        if (!now.version.empty()) {
            FormSection fresh{tr("What’s New"), {}, {}};
            std::istringstream notes(now.notes);
            for (std::string line; std::getline(notes, line);) {
                // As plain text: without the marks of its titles and lists.
                line.erase(0, std::min(line.size(), line.find_first_not_of("#-* ")));
                if (!line.empty()) {
                    const auto text = std::make_shared<Label>();
                    text->setFont(Font::preferredFont(FontTextStyle::Body));
                    text->setNumberOfLines(0);
                    text->setText(line);
                    fresh.rows.push_back(FormRow::content(text));
                }
            }
            fresh.rows.push_back(FormRow::link(tr("Read More"), "GitHub", [] { Application::openURL(update().page); }));
            sections.push_back(std::move(fresh));
        }
        form_->setSections(std::move(sections));
        for (size_t i = 0; i < words.size(); ++i) {
            auto configuration = ButtonConfiguration::glass(
                i == 0 ? ButtonConfiguration::Style::ProminentGlass : ButtonConfiguration::Style::Glass
            );
            configuration.title = words[i];
            configuration.titleFont = Font::systemFont(14, FontWeight::Medium);
            buttons_[i]->setConfiguration(configuration);
            buttons_[i]->setHidden(words[i].empty());
        }
        progress();
        form_->setFrame({0, top, sheetWidth, tallest});
        fit();
        view()->setNeedsLayout();
    }

    void progress() {
        bar_->setProgress(float(Engine::shared().state().update), true);
    }

    protected:
    void viewDidLoad() override {
        ViewController::viewDidLoad();
        const auto weak = std::weak_ptr(std::static_pointer_cast<UpdateController>(shared_from_this()));
        view()->setBackgroundColor(Color::systemGroupedBackground());
        view()->setTintColor(accentColor());
        heading_ = makeLabel(17, FontWeight::Semibold);
        heading_->setText(tr("Software Update"));
        heading_->setTextAlignment(TextAlignment::Center);
        view()->addSubview(heading_);
        wheel_ = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Medium);
        app_ = std::make_shared<LeadRow>();
        app_->create(makeAppIcon(LeadRow::side), wheel_);
        bar_ = std::make_shared<ProgressView>();
        form_ = Form::create({});
        view()->addSubview(form_);
        const std::array<void (UpdateController::*)(), 2> actions{&UpdateController::go, &UpdateController::leave};
        for (size_t i = 0; i < buttons_.size(); ++i) {
            buttons_[i] = std::make_shared<Button>();
            buttons_[i]->setAction([weak, action = actions[i]](const std::shared_ptr<Control> &) {
                if (const auto controller = weak.lock()) {
                    ((*controller).*action)();
                }
            });
            view()->addSubview(buttons_[i]);
        }
        closeWithEscape(*this);
        Engine::shared().observe(shared_from_this(), [weak] {
            if (const auto controller = weak.lock()) {
                controller->progress();
            }
        });
        show();
    }

    void viewDidLayoutSubviews() override {
        ViewController::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        const double bottom = size.height - margin - buttonHeight;
        heading_->setFrame({margin, 18, size.width - 2 * margin, 22});
        form_->setFrame({0, top, size.width, std::max(0.0, bottom - 12 - top)});
        fit();
        double right = size.width - margin;
        for (const auto &button : buttons_) {
            if (!button->isHidden()) {
                const double wide = std::max(92.0, std::ceil(button->sizeThatFits(size).width));
                button->setFrame({right - wide, bottom, wide, buttonHeight});
                right -= wide + 10;
            }
        }
    }

    private:
    // As tall as what it says, which the form only knows for sure once it shows.
    void fit() {
        form_->layoutIfNeeded();
        const double height = std::min(top + form_->contentSize().height + 12 + buttonHeight + margin, tallest);
        if (std::abs(height - preferredContentSize().height) > 0.5) {
            setPreferredContentSize({sheetWidth, height});
        }
    }

    void go() {
        const auto &now = update();
        switch (now.step) {
            case Step::Found:
                install();
                break;
            case Step::Ready:
                Engine::shared().restart(now.program);
                break;
            case Step::Failed:
                now.version.empty() ? look(true) : install();
                break;
            default:
                dismiss(true);
                break;
        }
    }

    void leave() {
        dismiss(true);
    }

    std::shared_ptr<Label> heading_;
    std::shared_ptr<LeadRow> app_;
    std::shared_ptr<ActivityIndicatorView> wheel_;
    std::shared_ptr<ProgressView> bar_;
    std::shared_ptr<Form> form_;
    std::array<std::shared_ptr<Button>, 2> buttons_;
};

// Tells it where it shows, or else in a notice, if there is something to tell.
void arrive(Step step, const char *notice = nullptr) {
    update().step = step;
    const auto sheet = update().sheet.lock();
    if (sheet && sheet->presentingViewController()) {
        sheet->show();
    } else if (notice) {
        showNotice({notice, "Surco " + update().version, {}, {}, showUpdate, noticeSeconds, makeAppIcon(noticeSide)});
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
        error.empty() ? arrive(Step::Ready, tr("Restart to Update")) : arrive(Step::Failed, tr("Could Not Update"));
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
    const auto sheet = std::make_shared<UpdateController>();
    sheet->setModalPresentationStyle(PresentationStyle::FormSheet);
    sheet->view();
    now.sheet = sheet;
    shell().front()->present(sheet);
    if (now.version.empty()) {
        look(true);
    }
}

void watchForUpdates(Window &window) {
    if (!canUpdate()) {
        return;
    }
    const auto work = [](Timer &) {
        auto &now = update();
        const bool idle = now.step == Step::None || now.step == Step::Current || now.step == Step::Failed;
        if (Engine::shared().settings().checksForUpdates && now.version.empty() && idle) {
            now.step = Step::None;
            look(false);
        }
    };
    window.eventDispatcher()->addTimer(Timer::create(firstLook, false, work));
    window.eventDispatcher()->addTimer(Timer::create(betweenLooks, true, work));
}

} // namespace music
