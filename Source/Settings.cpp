#include "Settings.h"
#include "Actions.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/Form/Form.h"
#include "Notice.h"
#include "PageController.h"
#include "Services.h"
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
        const double side = LeadRow::side;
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
        account_->create(picture_);
        // What goes under the bar fades, without a line.
        form_->topEdgeEffect().setStyle(ScrollEdgeEffectStyle::Soft);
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
        if (page_) {
            // Not under the sidebar, nor past what a television shows.
            const auto safe = view()->safeAreaInsets();
            form_->setFrame({safe.left, 0, size.width - safe.left - safe.right, size.height});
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
        const auto weak = std::weak_ptr(self());
        const auto &state = Engine::shared().state();
        library_ = state.library;
        service_ = state.service;
        picture_->setURL(state.avatar);
        FormSection account{tr("Account"), {}, {}};
        account.rows.push_back(FormRow::link(tr("Service"), state.service, [] { showServices(); }));
        if (library_) {
            account.rows.push_back(FormRow::content(account_));
            if (!isOnTelevision() && state.service == "Deezer") {
                account.rows.push_back(FormRow::button(tr("Change Photo…"), [] { changePhoto(); }));
            }
            if (state.service == "Deezer") {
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
        // Apple Music plays AAC in its web page and downloads it from its Widevine rendition.
        if (!state.isAppleMusic()) {
            std::vector<MusicQuality> qualities;
            std::vector<PickerOption> options;
            if (state.isSpotify()) {
                qualities = {MusicQualityHigh, MusicQualityStandard};
                options = {{tr("Best Available")}, {"AAC 128 kbps"}};
            } else if (state.isTidal()) {
                qualities = {MusicQualityLossless, MusicQualityHigh, MusicQualityStandard};
                options = {{tr("FLAC Hi-Res")}, {"AAC 320 kbps"}, {"AAC 96 kbps"}};
            } else if (state.isQobuz()) {
                qualities = {MusicQualityLossless, MusicQualityHigh, MusicQualityStandard};
                options = {{"FLAC Hi-Res"}, {"FLAC CD"}, {"MP3 320 kbps"}};
            } else {
                qualities = {MusicQualityLossless, MusicQualityHigh, MusicQualityStandard};
                options = {{tr("Best Available")}, {"MP3 320 kbps"}, {"MP3 128 kbps"}};
            }
            const auto chosen = std::ranges::find_if(qualities, [&](auto quality) { return quality == state.quality; });
            const size_t index = chosen == qualities.end() ? 0 : size_t(chosen - qualities.begin());
            sections.push_back({tr("Audio Quality"), {FormRow::picker(
                tr("Quality"), std::move(options), index,
                [qualities](size_t index) { Engine::shared().perform(MusicActionSetQuality, qualities.at(index)); }
            )}, qualityDetail()});
        }
        sections.push_back({tr("Videos"), {FormRow::toggle(tr("Show Videos"), Engine::shared().settings().showsVideos, [](bool on) {
            auto settings = Engine::shared().settings();
            settings.showsVideos = on;
            Engine::shared().setSettings(settings);
        })}, tr("Behind the songs and the artists that have one. Without them, only pictures.")});
        if (Engine::shared().canPickWidevineDevice()) {
            const auto pick = FormRow::button(tr("Import Widevine Device (.wvd)…"), [] {
                importWidevineDevice([](bool saved) {
                    if (saved) {
                        showNotice({tr("Widevine Device Imported"), tr("Widevine Device (.wvd)"), {}, "checkmark.circle", nullptr});
                    }
                });
            });
            sections.push_back(
                {tr("Downloads"),
                 {pick},
                 tr("Chosen once from your files. Needed for Apple Music offline downloads where the system has no Widevine module of its own.")}
            );
        }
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
        auto &about = sections.back().rows;
        about.insert(about.begin(), FormRow::labeled(tr("Version"), MUSIC_VERSION));
        form_->setSections(std::move(sections));
        // It may answer at once.
        if (library_) {
            readAccount();
        }
    }

    std::string qualityDetail() const {
        if (service_ == "Spotify") {
            return tr("Plays up to AAC 256 kbps with Premium. Downloads use AAC with the browser's Widevine module when Spotify refuses the direct key.");
        }
        if (service_ == "Tidal" || service_ == "Qobuz") {
            return tr("FLAC up to 24-bit/192 kHz where your subscription and the album have it, stepping down when they do not. It counts from the next song.");
        }
        return tr("Up to FLAC, if your account and the song have it, or else the next one below. It counts from the next song, and for new downloads.");
    }

    void move(FocusHeading heading) {
        auto &focus = view()->window()->focusSystem();
        const auto before = focus.focusedView();
        focus.moveFocus(heading);
        if (focus.focusedView() != before) {
            return;
        }
        // The text under a section may leave the next row out of sight, where the focus does not find it.
        const auto size = form_->bounds().size;
        const double step = heading == FocusHeading::Down ? size.height / 3 : -size.height / 3;
        form_->scrollRectToVisible({0, form_->contentOffset().y + step, size.width, size.height}, false);
        form_->layoutIfNeeded();
        focus.moveFocus(heading);
    }

    void readAccount() {
        Engine::shared().page("account", [weak = std::weak_ptr(self())](const Page &page) {
            const auto controller = weak.lock();
            if (!controller) {
                return;
            }
            controller->account_->configure(page.title.empty() ? tr("Your Account") : page.title, controller->service_);
        });
    }

    const bool page_;
    std::shared_ptr<LeadRow> account_;
    std::shared_ptr<AsyncImageView> picture_;
    std::shared_ptr<Form> form_;
    std::shared_ptr<Label> heading_;
    std::shared_ptr<Button> done_;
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
