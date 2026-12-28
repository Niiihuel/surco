#include "Sidebar.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Views/ScrollView/ScrollView.h"
#include "Words.h"

using namespace morphglass;

namespace music {
namespace {
// In the points of a television, by its bars.
constexpr double outside = 40;
constexpr double panelWidth = 520;
constexpr double inside = 28;
constexpr double rowHeight = 70;
constexpr double rowSpacing = 8;
constexpr double pictureSide = 44;

class Sidebar final : public ViewController {
    public:
    std::vector<std::shared_ptr<Tab>> tabs;
    std::shared_ptr<Tab> selected;
    std::function<void(const std::shared_ptr<Tab> &)> choose;

    // Where the app is.
    std::shared_ptr<View> preferredFocusedView() override {
        return chosen_;
    }

    protected:
    void viewDidLoad() override {
        ViewController::viewDidLoad();
        ground_ = std::make_shared<View>();
        ground_->setBackgroundColor(Color::black().withAlphaComponent(0.55f));
        view()->addSubview(ground_);
        panel_ = std::make_shared<View>();
        panel_->setBackgroundColor(Color::tertiarySystemBackground());
        panel_->setClipsToBounds(true);
        panel_->layer()->setCornerRadius(48);
        panel_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        view()->addSubview(panel_);
        list_ = std::make_shared<ScrollView>();
        list_->setShowsVerticalScrollIndicator(false);
        // The panel does, a bit farther: what has the remote is wider than its row.
        list_->setClipsToBounds(false);
        panel_->addSubview(list_);

        const auto &state = Engine::shared().state();
        const auto settings = *std::ranges::find(tabs, "settings", &Tab::identifier);
        const auto account = addRow(
            tr("Account"), symbol("person.crop.circle.fill", 30), [choose = choose, settings] { choose(settings); }, false,
            settings != selected
        );
        setPicture(account, state.avatar);
        Engine::shared().page("account", [row = std::weak_ptr(account)](const Page &page) {
            if (const auto button = row.lock(); button && !page.title.empty()) {
                auto configuration = *button->configuration();
                configuration.title = page.title;
                button->setConfiguration(configuration);
            }
        });
        if (!state.address.empty()) {
            setPicture(addRow(state.heading(), symbol("music.note", 30), [] { shell().player(); }), state.cover);
        }
        addSpace();
        for (const auto &tab : tabs) {
            const auto group = std::dynamic_pointer_cast<TabGroup>(tab);
            if (!group) {
                addTab(tab);
                continue;
            }
            addSpace();
            const auto title = makeLabel(24, FontWeight::Semibold, Color::secondaryLabel());
            title->setText(group->title());
            title->setFrame({20, end_, panelWidth - 2 * inside - 40, 34});
            list_->addSubview(title);
            end_ += 34 + rowSpacing;
            for (const auto &child : group->children()) {
                addTab(child);
            }
        }
        KeyCommand close;
        close.key = Key::Escape;
        close.modifiers = 0;
        close.handler = [this] { leave({}); };
        addKeyCommand(close);
        // To the page, as on an Apple TV.
        close.key = Key::Right;
        addKeyCommand(close);
    }

    void viewDidLayoutSubviews() override {
        ViewController::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        ground_->setFrame({0, 0, size.width, size.height});
        const double height = size.height - 2 * outside;
        // Not its frame, which its transform is part of.
        panel_->setBounds({0, 0, panelWidth, height});
        panel_->setCenter({outside + panelWidth / 2, size.height / 2});
        list_->setFrame({inside, 0, panelWidth - 2 * inside, height});
        list_->setContentInset({inside, 0, inside, 0});
        list_->setContentSize({panelWidth - 2 * inside, end_});
    }

    void viewDidAppear(bool animated) override {
        ViewController::viewDidAppear(animated);
        if (std::exchange(came_, true)) {
            return;
        }
        View::performWithoutAnimation([this] {
            ground_->setAlpha(0);
            panel_->setTransform(away());
        });
        View::animateSpring(0.4, 0, 0, 0, {}, [this] {
            ground_->setAlpha(1);
            panel_->setTransform({});
        });
    }

    private:
    static lightmorph::Transform3D away() {
        return lightmorph::Transform3D::translation(-outside - panelWidth, 0, 0);
    }

    // What was chosen comes once this is gone, which has the remote until then. Another part of the app comes from
    // nothing: the page of this one goes meanwhile.
    void leave(std::function<void()> then, bool changes = false) {
        if (std::exchange(leaves_, true)) {
            return;
        }
        const auto self = std::static_pointer_cast<Sidebar>(shared_from_this());
        View::animate(
            0.2,
            [this, changes] {
                if (changes) {
                    // The one of the page, whose level is not the one of what is over it.
                    const auto &page = presentingViewController()->traitCollection();
                    ground_->setBackgroundColor(Color::systemBackground().resolvedColor(page));
                } else {
                    ground_->setAlpha(0);
                }
                panel_->setTransform(away());
            },
            [self, then = std::move(then)](bool) {
                self->dismiss(false);
                if (then) {
                    then();
                }
            }
        );
    }

    std::shared_ptr<Button>
    addRow(const std::string &title, std::shared_ptr<const Image> image, std::function<void()> action, bool chosen = false, bool changes = false) {
        auto button = std::make_shared<Button>();
        ButtonConfiguration configuration;
        configuration.style = chosen ? ButtonConfiguration::Style::Filled : ButtonConfiguration::Style::Plain;
        configuration.cornerRadius = ButtonConfiguration::capsule;
        configuration.title = title;
        configuration.titleFont = Font::systemFont(29, chosen ? FontWeight::Semibold : FontWeight::Medium);
        configuration.foregroundColor = Color::label();
        if (chosen) {
            configuration.backgroundColor = Color::tertiarySystemFill();
        }
        // All in the middle of one column, for the names to begin at the same place.
        const double beside = std::max(0.0, (pictureSide - image->size().width) / 2);
        configuration.image = std::move(image);
        configuration.imagePadding = 16 + beside;
        configuration.contentInsets = {0, 18 + beside, 0, 20};
        button->setConfiguration(configuration);
        button->setContentHorizontalAlignment(ButtonHorizontalAlignment::Leading);
        button->addAction(
            [this, action = std::move(action), changes](const std::shared_ptr<Control> &) { leave(action, changes); },
            ControlEvent::PrimaryActionTriggered
        );
        button->setFrame({0, end_, panelWidth - 2 * inside, rowHeight});
        list_->addSubview(button);
        end_ += rowHeight + rowSpacing;
        return button;
    }

    void addTab(const std::shared_ptr<Tab> &tab) {
        const bool chosen = tab == selected;
        const auto image =
            tab->image()->withConfiguration(ImageSymbolConfiguration::withPointSize(28, ImageSymbolWeight::Medium));
        const auto button = addRow(tab->title(), image, [choose = choose, tab] { choose(tab); }, chosen, !chosen);
        if (chosen) {
            chosen_ = button;
        }
    }

    void addSpace() {
        end_ += 20;
    }

    static void setPicture(const std::shared_ptr<Button> &button, const std::string &url) {
        if (url.empty()) {
            return;
        }
        Engine::shared().picture(smallCover(url), [row = std::weak_ptr(button)](const std::shared_ptr<const Image> &image) {
            if (const auto button = row.lock(); button && image) {
                auto configuration = *button->configuration();
                configuration.image = round(*image, pictureSide);
                // The kit leaves more room beside a symbol.
                configuration.imagePadding = 25;
                configuration.contentInsets.left = 18;
                button->setConfiguration(configuration);
            }
        });
    }

    std::shared_ptr<View> ground_;
    std::shared_ptr<View> panel_;
    std::shared_ptr<ScrollView> list_;
    std::shared_ptr<Button> chosen_;
    double end_ = 0;
    bool came_ = false;
    bool leaves_ = false;
};
} // namespace

std::shared_ptr<ViewController> makeSidebar(
    std::vector<std::shared_ptr<Tab>> tabs,
    std::shared_ptr<Tab> selected,
    std::function<void(const std::shared_ptr<Tab> &)> choose
) {
    auto controller = std::make_shared<Sidebar>();
    controller->tabs = std::move(tabs);
    controller->selected = std::move(selected);
    controller->choose = std::move(choose);
    controller->setModalPresentationStyle(PresentationStyle::OverFullScreen);
    return controller;
}

} // namespace music
