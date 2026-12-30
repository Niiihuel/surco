#include "Settings.h"
#include "Actions.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "Morphglass/Gestures/HoverGestureRecognizer/HoverGestureRecognizer.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/Form/Form.h"
#include "PageController.h"
#include "Updates.h"
#include "Welcome.h"
#include "Words.h"

using namespace morphglass;

namespace music {
namespace {
constexpr double margin = 20;
constexpr double buttonHeight = 36;
constexpr const char *source = "https://github.com/Niiihuel/surco";
constexpr const char *licenses = "https://github.com/Niiihuel/surco/blob/main/THIRD_PARTY_NOTICES.md";

// At the left of a page, what the row with the remote or the pointer is about: its picture and what it does, in the middle.
class TopicView final : public View {
    public:
    static double side() {
        return isOnTelevision() ? 300 : 132;
    }

    void create(std::shared_ptr<View> picture, const std::string &title, const std::string &detail) {
        picture_ = std::move(picture);
        title_ = makeLabel(isOnTelevision() ? 48 : 26, FontWeight::Bold);
        title_->setText(title);
        detail_ = makeLabel(isOnTelevision() ? 29 : 15, FontWeight::Regular, Color::secondaryLabel());
        detail_->setText(detail);
        for (const auto &label : {title_, detail_}) {
            label->setNumberOfLines(0);
            label->setTextAlignment(TextAlignment::Center);
            addSubview(label);
        }
        addSubview(picture_);
    }

    protected:
    void layoutSubviews() override {
        View::layoutSubviews();
        const auto size = bounds().size;
        const double title = title_->sizeThatFits({size.width, size.height}).height;
        const double detail = detail_->sizeThatFits({size.width, size.height}).height;
        const double side = TopicView::side();
        const double below = isOnTelevision() ? 40 : 20;
        const double between = isOnTelevision() ? 12 : 6;
        const double top = (size.height - side - below - title - between - detail) / 2;
        // The next one may have taken it already.
        if (picture_->superview().get() == this) {
            picture_->setFrame({(size.width - side) / 2, top, side, side});
        }
        title_->setFrame({0, top + side + below, size.width, title});
        detail_->setFrame({0, top + side + below + title + between, size.width, detail});
    }

    private:
    std::shared_ptr<View> picture_;
    std::shared_ptr<Label> title_;
    std::shared_ptr<Label> detail_;
};

// For a sheet with a navigation controller of its own, or a page in the one of its tab.
class SettingsController final : public ViewController {
    public:
    explicit SettingsController(bool page) : page_(page) {}

    // Where a remote begins, each time the page comes.
    std::shared_ptr<View> preferredFocusedView() override {
        return std::exchange(focused_, true) ? nullptr : form_;
    }

    protected:
    void viewDidLoad() override {
        ViewController::viewDidLoad();
        setTitle(tr("Settings"));
        const auto weak = std::weak_ptr(self());
        const auto close = [weak] {
            if (const auto controller = weak.lock()) {
                controller->dismiss(true);
            }
        };
        if (!page_) {
            navigationItem()->setLeftBarButtonItem(BarButtonItem::systemItem(BarButtonSystemItem::Close, close));
        }
        account_ = std::make_shared<LeadRow>();
        picture_ = AsyncImageView::create();
        const double side = page_ ? TopicView::side() : LeadRow::side;
        const auto nobody = std::make_shared<ImageView>(symbol("person.crop.circle.fill", side));
        nobody->setTintColor(Color::secondaryLabel());
        picture_->setPlaceholder(nobody);
        picture_->setClipsToBounds(true);
        picture_->layer()->setCornerRadius(side / 2);
        form_ = Form::create({});
        if (isOnTelevision()) {
            // Red is only for what takes something away.
            form_->setTintColor(Color::label());
            // Before the list, whose own way with the arrows goes past its switches.
            for (const auto key : {Key::Up, Key::Down}) {
                KeyCommand command;
                command.key = key;
                command.modifiers = 0;
                command.wantsPriorityOverSystemBehavior = true;
                command.handler = [this, key] { move(key == Key::Up ? FocusHeading::Up : FocusHeading::Down); };
                addKeyCommand(command);
            }
        }
        if (!page_) {
            account_->create(picture_);
        } else if (isOnDesktop()) {
            const auto pointer = std::make_shared<HoverGestureRecognizer>();
            pointer->addTarget(self(), &SettingsController::pointed);
            form_->addGestureRecognizer(pointer);
        }
        view()->addSubview(form_);
        setContentScrollView(form_, ScreenEdge::Top);

        // A computer has no bar, and its button is at the bottom.
        heading_ = makeLabel(17, FontWeight::Semibold);
        heading_->setText(tr("Settings"));
        heading_->setTextAlignment(TextAlignment::Center);
        view()->addSubview(heading_);
        done_ = std::make_shared<Button>();
        auto configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::ProminentGlass);
        configuration.title = tr("Done");
        configuration.titleFont = Font::systemFont(14, FontWeight::Medium);
        done_->setConfiguration(configuration);
        done_->setAction([close](const std::shared_ptr<Control> &) { close(); });
        view()->addSubview(done_);

        Engine::shared().observe(self(), [weak] {
            const auto controller = weak.lock();
            const auto &state = Engine::shared().state();
            if (controller && (controller->library_ != state.library || controller->service_ != state.service)) {
                controller->update();
            } else if (controller) {
                controller->picture_->setURL(state.avatar);
            }
        });
    }

    void viewWillAppear(bool animated) override {
        ViewController::viewWillAppear(animated);
        const bool desktop = isOnDesktop() && !page_;
        navigationController()->setNavigationBarHidden(desktop);
        heading_->setHidden(!desktop);
        done_->setHidden(!desktop);
        view()->setBackgroundColor(isOnTelevision() ? Color::systemBackground() : Color::systemGroupedBackground());
        const auto tabs = isOnTelevision() ? tabBarController() : nullptr;
        if (tabs && tabs->selectedTab()) {
            // As the first page of any other tab.
            navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Inline);
            navigationItem()->setTitle({});
            navigationItem()->setLeftBarButtonItem(sidebarItem(*tabs->selectedTab()));
            const bool plays = !Engine::shared().state().address.empty();
            navigationItem()->setRightBarButtonItem(plays ? playingItem() : nullptr);
            focused_ = false;
        } else if (page_) {
            navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Inline);
        }
        update();
    }

    void viewDidLayoutSubviews() override {
        ViewController::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        if (isOnTelevision()) {
            const auto safe = view()->safeAreaInsets();
            const double beside = safe.left + topicWidth + 40;
            if (topicView_) {
                topicView_->setFrame({safe.left, 0, topicWidth, size.height});
            }
            // Not to the edge: what is beyond the safe area would let it scroll to that side.
            form_->setFrame({beside, 0, size.width - safe.right - beside, size.height});
            return;
        }
        if (page_) {
            // Both in the middle of a wide window: a row as long as that is hard to read.
            const auto safe = view()->safeAreaInsets();
            const double room = size.width - safe.left - safe.right;
            const double topic = std::clamp(room * 0.34, 180.0, 320.0);
            const double width = std::min(room - topic - margin, 640.0);
            const double left = safe.left + (room - topic - width) / 2;
            if (topicView_) {
                topicView_->setFrame({left, safe.top, topic, size.height - safe.top - safe.bottom});
            }
            form_->setFrame({left + topic, 0, width, size.height});
            return;
        }
        if (heading_->isHidden()) {
            form_->setFrame({0, 0, size.width, size.height});
            return;
        }
        constexpr double top = 52;
        constexpr double button = 92;
        const double bottom = size.height - margin - buttonHeight;
        heading_->setFrame({margin, 18, size.width - 2 * margin, 22});
        form_->setFrame({0, top, size.width, bottom - 12 - top});
        done_->setFrame({size.width - margin - button, bottom, button, buttonHeight});
    }

    private:
    std::shared_ptr<SettingsController> self() {
        return std::static_pointer_cast<SettingsController>(shared_from_this());
    }

    void update() {
        const auto &state = Engine::shared().state();
        library_ = state.library;
        if (std::exchange(service_, state.service) != state.service) {
            name_.clear();
        }
        picture_->setURL(state.avatar);
        FormSection account{tr("Account"), {}, {}};
        account.rows.push_back(FormRow::picker(tr("Service"), {{"Deezer"}, {"Spotify"}}, state.isSpotify(), [](size_t chosen) {
            Engine::shared().perform(MusicActionSetService, 0, chosen ? "Spotify" : "Deezer");
        }));
        if (library_) {
            // A page has it larger beside this, and a television has no photos.
            if (!page_) {
                account.rows.push_back(FormRow::content(account_));
            }
            if (!isOnTelevision() && !state.isSpotify()) {
                account.rows.push_back(FormRow::button(tr("Change Photo…"), [] { Engine::shared().pickAvatar(); }));
            }
            if (!state.isSpotify()) {
                account.rows.push_back(FormRow::button(tr("Choose Artists…"), [] { chooseArtists(); }));
            }
            account.rows.push_back(
                FormRow::button(tr("Sign Out"), [] { Engine::shared().perform(MusicActionSignOut); }, true)
            );
        } else {
            account.rows.push_back(FormRow::button(tr("Sign In…"), [] { Engine::shared().signIn(); }));
            account.footer = Engine::shared().named("Your library, your playlists and full songs need a Deezer account.");
        }
        std::vector<FormSection> sections{std::move(account)};

        // A phone looks as its owner told it to.
        if (isOnDesktop()) {
            sections.push_back({tr("General"), {FormRow::picker(
                tr("Appearance"), {{tr("System")}, {tr("Light")}, {tr("Dark")}}, size_t(Engine::shared().settings().appearance),
                [](size_t chosen) {
                    auto settings = Engine::shared().settings();
                    settings.appearance = static_cast<UserInterfaceStyle>(chosen);
                    Engine::shared().setSettings(settings);
                }
            )}, {}});
        }
        sections.push_back({tr("Playback"), {FormRow::toggle(tr("Autoplay"), Engine::shared().state().autoplay, [](bool on) {
            Engine::shared().perform(MusicActionAutoplay, on);
        })}, {}});
        {
            // The best first. Spotify's web player has nothing over the second one of the engine.
            const bool spotify = state.isSpotify();
            const std::vector<MusicQuality> qualities =
                spotify ? std::vector{MusicQualityHigh, MusicQualityStandard}
                        : std::vector{MusicQualityLossless, MusicQualityHigh, MusicQualityStandard};
            const auto chosen = std::ranges::find_if(qualities, [&](auto quality) { return quality <= state.quality; });
            sections.push_back({tr("Audio Quality"), {FormRow::picker(
                tr("Quality"),
                spotify ? std::vector<PickerOption>{{tr("Best Available")}, {"AAC 128 kbps"}}
                        : std::vector<PickerOption>{{tr("Best Available")}, {"MP3 320 kbps"}, {"MP3 128 kbps"}},
                size_t(chosen - qualities.begin()),
                [qualities](size_t index) { Engine::shared().perform(MusicActionSetQuality, qualities.at(index)); }
            )}, qualityDetail()});
        }
        sections.push_back({tr("Videos"), {FormRow::toggle(tr("Show Videos"), Engine::shared().settings().showsVideos, [](bool on) {
            auto settings = Engine::shared().settings();
            settings.showsVideos = on;
            Engine::shared().setSettings(settings);
        })}, tr("Behind the songs and the artists that have one. Without them, only pictures.")});
        {
            std::vector<FormRow> localRows;
            if (Engine::shared().canPickLocalFiles()) {
                localRows.push_back(FormRow::button(tr("Import Files…"), [] { Engine::shared().pickLocalFiles(); }));
            }
            if (Engine::shared().canPickLocalFolder()) {
                localRows.push_back(FormRow::button(tr("Add Folder…"), [] { Engine::shared().pickLocalFolder(); }));
            }
            localRows.push_back(FormRow::button(tr("Rescan Library"), [] { rescanLocal(); }));
            sections.push_back(
                {tr("Local Music"), std::move(localRows), tr("Play your own MP3, FLAC, M4A, Opus and WAV files offline.")}
            );
        }
        if (library_) {
            sections.push_back({tr("New Music"), {FormRow::toggle(
                tr("Tell Me About New Albums"), Engine::shared().settings().tellsAlbums, [](bool on) {
                    auto settings = Engine::shared().settings();
                    settings.tellsAlbums = on;
                    Engine::shared().setSettings(settings);
                }
            )}, tr("When one of the artists of your library has one.")});
        }
        if (canUpdate()) {
            sections.push_back({tr("Updates"), {
                FormRow::toggle(tr("Check Automatically"), Engine::shared().settings().checksForUpdates, [](bool on) {
                    auto settings = Engine::shared().settings();
                    settings.checksForUpdates = on;
                    Engine::shared().setSettings(settings);
                }),
                FormRow::button(updateTitle(), [] { showUpdate(); }),
            }, {}});
        }
        const auto visit = [](const char *name, const char *address) {
            return [=] {
                // Most televisions have nothing to open it with: it is to be read there.
                if (isOnTelevision()) {
                    showProblem(tr(name), address);
                } else {
                    Application::openURL(address);
                }
            };
        };
        sections.push_back({tr("About"), {
            FormRow::link(tr("Source Code"), "GitHub", visit("Source Code", source)),
            FormRow::link(tr("Licenses"), {}, visit("Licenses", licenses)),
        }, {}});
        if (!page_) {
            // Which says it at the left.
            auto &rows = sections.back().rows;
            rows.insert(rows.begin(), FormRow::labeled(tr("Version"), MUSIC_VERSION));
        }
        if (page_) {
            topics_.clear();
            for (auto &section : sections) {
                // It is said at the left, where a finger only gets that of the first one.
                const bool beside = topics_.empty() || isOnTelevision() || isOnDesktop();
                topics_.push_back({section.header, beside ? std::exchange(section.footer, {}) : std::string()});
            }
        }
        form_->setSections(std::move(sections));
        if (page_) {
            showTopic(topic_ < topics_.size() ? topic_ : 0);
        }
        // It may answer at once.
        if (library_) {
            readAccount();
        }
    }

    std::string qualityDetail() const {
        return tr(
            service_ == "Spotify" ? "Up to AAC 256 kbps with Premium. It counts from the next song, and for new downloads."
                                  : "Up to FLAC, if your account and the song have it, or else the next one below. It counts from "
                                    "the next song, and for new downloads."
        );
    }

    void pointed(GestureRecognizer &pointer) {
        const auto place = pointer.locationInView(form_);
        const auto path = place ? form_->indexPathForRowAtPoint(*place) : std::nullopt;
        if (path && path->section != topic_ && path->section < topics_.size()) {
            showTopic(path->section, true);
        }
    }

    // What the row that the remote goes to is about shows at the left.
    void move(FocusHeading heading) {
        auto &focus = view()->window()->focusSystem();
        focus.moveFocus(heading);
        const auto row = focus.focusedView();
        if (!row) {
            return;
        }
        const auto size = row->bounds().size;
        const auto middle = row->convertPointToView({size.width / 2, size.height / 2}, form_);
        const auto path = middle ? form_->indexPathForRowAtPoint(*middle) : std::nullopt;
        if (path && path->section != topic_) {
            showTopic(path->section, true);
        }
    }

    // Of the section, in place of the one that shows.
    void showTopic(size_t section, bool animated = false) {
        topic_ = section;
        auto [title, detail] = topics_[section];
        std::shared_ptr<View> picture;
        const auto plate = [&](const char *name) {
            const auto image = std::make_shared<ImageView>(symbol(name, TopicView::side() * 0.44));
            image->setContentGravity(lightmorph::ContentGravity::Center);
            image->setTintColor(Color::label());
            image->setBackgroundColor(Color::tertiarySystemFill());
            image->layer()->setCornerRadius(TopicView::side() * 0.225);
            image->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
            picture = image;
        };
        if (title == tr("Account")) {
            picture = picture_;
            if (library_) {
                title = name_.empty() ? tr("Your Account") : name_;
                detail = service_;
            }
        } else if (title == tr("General")) {
            plate("circle.righthalf.filled");
            detail = tr("Light, dark, or as the system is.");
        } else if (title == tr("Playback")) {
            plate("infinity");
            detail = tr("When what you chose ends, music like it goes on.");
        } else if (title == tr("Audio Quality")) {
            plate("waveform");
            detail = qualityDetail();
        } else if (title == tr("Videos")) {
            plate("video.fill");
            detail = tr("Behind the songs and the artists that have one. Without them, only pictures.");
        } else if (title == tr("Local Music")) {
            plate("folder");
            detail = tr("Play your own MP3, FLAC, M4A, Opus and WAV files offline.");
        } else if (title == tr("New Music")) {
            plate("sparkles");
            detail = tr("Surco tells you when an artist of your library has a new album.");
        } else if (title == tr("Updates")) {
            plate("arrow.clockwise");
            detail = tr("Surco looks for new versions and tells you when there is one.");
        } else {
            picture = makeAppIcon(TopicView::side());
            title = "Surco";
            detail = std::string(tr("Version")) + " " + MUSIC_VERSION;
        }
        const auto next = std::make_shared<TopicView>();
        next->create(std::move(picture), title, detail);
        view()->insertSubview(next, 0);
        const auto previous = std::exchange(topicView_, next);
        viewDidLayoutSubviews();
        next->layoutIfNeeded();
        if (previous && !animated) {
            previous->removeFromSuperview();
        } else if (previous) {
            View::performWithoutAnimation([&] { next->setAlpha(0); });
            View::animate(
                0.25,
                [&] {
                    next->setAlpha(1);
                    previous->setAlpha(0);
                },
                [previous](bool) { previous->removeFromSuperview(); }
            );
        }
    }

    void readAccount() {
        Engine::shared().page("account", [weak = std::weak_ptr(self())](const Page &page) {
            const auto controller = weak.lock();
            if (!controller) {
                return;
            }
            if (!controller->page_) {
                controller->account_->configure(page.title.empty() ? tr("Your Account") : page.title, controller->service_);
            } else if (std::exchange(controller->name_, page.title) != page.title && controller->topic_ == 0) {
                controller->showTopic(0);
            }
        });
    }

    const bool page_;
    std::shared_ptr<LeadRow> account_;
    std::shared_ptr<AsyncImageView> picture_;
    std::shared_ptr<Form> form_;
    std::shared_ptr<Label> heading_;
    std::shared_ptr<Button> done_;
    // Only of a page: what each section says at the left, the one that shows, and whose account it is.
    static constexpr double topicWidth = 560;
    struct Topic {
        std::string title;
        std::string detail;
    };
    std::vector<Topic> topics_;
    size_t topic_ = 0;
    std::shared_ptr<TopicView> topicView_;
    std::string name_;
    bool focused_ = false;
    bool library_ = false;
    std::string service_;
};
} // namespace

void showSettings() {
    const auto navigation = std::make_shared<NavigationController>();
    navigation->pushViewController(std::make_shared<SettingsController>(false), false);
    navigation->setModalPresentationStyle(PresentationStyle::FormSheet);
    navigation->setPreferredContentSize({460, 600});
    closeWithEscape(*navigation);
    navigation->view()->setTintColor(accentColor());
    shell().front()->present(navigation);
}

std::shared_ptr<ViewController> makeSettings() {
    return std::make_shared<SettingsController>(true);
}

} // namespace music
