#include "Settings.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/Form/Form.h"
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

// For a navigation controller of its own.
class SettingsController final : public ViewController {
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
        navigationItem()->setLeftBarButtonItem(BarButtonItem::systemItem(BarButtonSystemItem::Close, close));
        account_ = std::make_shared<LeadRow>();
        picture_ = AsyncImageView::create();
        const auto nobody = std::make_shared<ImageView>(symbol("person.crop.circle.fill", LeadRow::side * pageScale()));
        nobody->setTintColor(Color::secondaryLabel());
        picture_->setPlaceholder(nobody);
        picture_->setClipsToBounds(true);
        picture_->layer()->setCornerRadius(LeadRow::side * pageScale() / 2);
        account_->create(picture_);
        form_ = Form::create({});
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
            if (controller && controller->library_ != state.library) {
                controller->update();
            } else if (controller) {
                controller->picture_->setURL(state.avatar);
            }
        });
    }

    void viewWillAppear(bool animated) override {
        ViewController::viewWillAppear(animated);
        const bool desktop = isOnDesktop();
        navigationController()->setNavigationBarHidden(desktop);
        heading_->setHidden(!desktop);
        done_->setHidden(!desktop);
        view()->setBackgroundColor(Color::systemGroupedBackground());
        update();
    }

    void viewDidLayoutSubviews() override {
        ViewController::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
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
        library_ = Engine::shared().state().library;
        picture_->setURL(Engine::shared().state().avatar);
        FormSection account{tr("Account"), {}, {}};
        if (library_) {
            account.rows.push_back(FormRow::content(account_));
            // A television has no photos.
            if (!isOnTelevision()) {
                account.rows.push_back(FormRow::button(tr("Change Photo…"), [] { Engine::shared().pickAvatar(); }));
            }
            account.rows.push_back(FormRow::button(tr("Choose Artists…"), [] { chooseArtists(); }));
            account.rows.push_back(
                FormRow::button(tr("Sign Out"), [] { Engine::shared().perform(MusicActionSignOut); }, true)
            );
            readAccount();
        } else {
            account.rows.push_back(FormRow::button(tr("Sign In…"), [] { Engine::shared().signIn(); }));
            account.footer = tr("Your library, your playlists and full songs need a Deezer account.");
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
        sections.push_back({tr("About"), {
            FormRow::labeled(tr("Version"), MUSIC_VERSION),
            FormRow::link(tr("Source Code"), "GitHub", [] { Application::openURL(source); }),
            FormRow::link(tr("Licenses"), {}, [] { Application::openURL(licenses); }),
        }, {}});
        form_->setSections(std::move(sections));
    }

    void readAccount() {
        Engine::shared().page("account", [weak = std::weak_ptr(self())](const Page &page) {
            if (const auto controller = weak.lock()) {
                controller->account_->configure(page.title.empty() ? tr("Your Account") : page.title, "Deezer");
            }
        });
    }

    std::shared_ptr<LeadRow> account_;
    std::shared_ptr<AsyncImageView> picture_;
    std::shared_ptr<Form> form_;
    std::shared_ptr<Label> heading_;
    std::shared_ptr<Button> done_;
    bool library_ = false;
};
} // namespace

void showSettings() {
    const auto navigation = std::make_shared<NavigationController>();
    navigation->pushViewController(std::make_shared<SettingsController>(), false);
    navigation->setModalPresentationStyle(PresentationStyle::FormSheet);
    navigation->setPreferredContentSize({460, 600});
    closeWithEscape(*navigation);
    navigation->view()->setTintColor(accentColor());
    shell().front()->present(navigation);
}

} // namespace music
