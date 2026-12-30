#include "Services.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/Button/Button.h"
#include "Words.h"
#include <algorithm>
#include <array>

using namespace morphglass;

namespace music {
namespace {
struct Mark {
    const char *service;
    const char *symbol;
    Color color;
};

const std::array<Mark, 5> &marks() {
    static const std::array<Mark, 5> marks{{
        {"Deezer", "deezer", Color(0.64f, 0.22f, 1)},
        {"Spotify", "spotify", Color(0.12f, 0.84f, 0.38f)},
        {"Apple Music", "apple-music", Color(0.98f, 0.24f, 0.37f)},
        {"Tidal", "tidal", Color::label()},
        {"Qobuz", "qobuz", Color(0.36f, 0.56f, 0.98f)},
    }};
    return marks;
}

// Of a tile, and of the text under it.
struct Sizes {
    double side;
    double spacing;
    // Under it. The one that has the remote is larger, and covers a part.
    double gap;
    double name;
    double detail;

    double height() const {
        return side + gap + std::ceil(name * 1.3) + std::ceil(detail * 1.4);
    }
};

Sizes sizes() {
    return isOnTelevision() ? Sizes{220, 48, 36, 28, 22} : Sizes{92, 20, 12, 15, 13};
}

size_t columnsFor(double width) {
    const auto size = sizes();
    return width >= 5 * size.side + 4 * size.spacing ? 5 : 3;
}
} // namespace

class ServiceTiles::Tile final : public Control {
    public:
    explicit Tile(const Mark &mark) : mark_(mark) {}

    const char *service() const {
        return mark_.service;
    }

    void create() {
        const auto size = sizes();
        plate_ = std::make_shared<View>();
        plate_->setBackgroundColor(Color::secondarySystemBackground());
        plate_->setClipsToBounds(true);
        plate_->layer()->setCornerRadius(size.side * 0.2);
        plate_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        // What shows of it is around the plate.
        ring_ = std::make_shared<View>();
        ring_->setBackgroundColor(accentColor());
        ring_->layer()->setCornerRadius(size.side * 0.2 + ringWidth());
        ring_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        icon_ = makeIcon(size.side * 0.5);
        picture_ = AsyncImageView::create();
        badge_ = std::make_shared<View>();
        badge_->setBackgroundColor(Color::systemBackground());
        badge_->layer()->setCornerRadius(size.side * 0.15);
        badgeIcon_ = makeIcon(size.side * 0.19);
        badge_->addSubview(badgeIcon_);
        name_ = makeLabel(size.name, FontWeight::Semibold);
        detail_ = makeLabel(size.detail, FontWeight::Regular, Color::secondaryLabel());
        for (const auto &label : {name_, detail_}) {
            label->setTextAlignment(TextAlignment::Center);
        }
        plate_->addSubview(icon_);
        plate_->addSubview(picture_);
        const std::vector<std::shared_ptr<View>> views{ring_, plate_, badge_, name_, detail_};
        for (const auto &item : views) {
            item->setUserInteractionEnabled(false);
            addSubview(item);
        }
        name_->setText(mark_.service);
        ring_->setHidden(true);
        picture_->setHidden(true);
        badge_->setHidden(true);
        setAccessibilityLabel(mark_.service);
    }

    void configure(const Item &account) {
        const bool pictured = account.enabled && !account.cover.empty();
        picture_->setHidden(!pictured);
        badge_->setHidden(!pictured);
        icon_->setHidden(pictured);
        picture_->setURL(pictured ? account.cover : std::string());
        const bool named = account.enabled && !account.subtitle.empty();
        name_->setText(named ? account.subtitle : mark_.service);
        detail_->setText(named ? mark_.service : account.enabled ? std::string() : tr("Sign In"));
        setAccessibilityLabel(name_->text() + ", " + detail_->text());
    }

    void setChosen(bool chosen) {
        ring_->setHidden(!chosen);
        setSelected(chosen);
    }

    std::optional<FocusEffect> focusEffect() const override {
        return FocusEffect{plate_->frame(), plate_->layer()->cornerRadius(), plate_, FocusStyle::Picture};
    }

    protected:
    void stateDidChange() override {
        Control::stateDidChange();
        setAlpha(isHighlighted() ? 0.6 : 1);
    }

    void layoutSubviews() override {
        Control::layoutSubviews();
        const auto size = sizes();
        const double width = bounds().size.width;
        const double left = (width - size.side) / 2;
        plate_->setFrame({left, 0, size.side, size.side});
        const double ring = ringWidth();
        ring_->setFrame({left - ring, -ring, size.side + 2 * ring, size.side + 2 * ring});
        icon_->setFrame(plate_->bounds());
        picture_->setFrame(plate_->bounds());
        const double badge = size.side * 0.3;
        badge_->setFrame({left + size.side - badge * 0.8, size.side - badge * 0.8, badge, badge});
        badgeIcon_->setFrame(badge_->bounds());
        const double name = std::ceil(size.name * 1.3);
        name_->setFrame({0, size.side + size.gap, width, name});
        detail_->setFrame({0, size.side + size.gap + name, width, std::ceil(size.detail * 1.4)});
    }

    private:
    static double ringWidth() {
        return isOnTelevision() ? 6 : 3;
    }

    std::shared_ptr<ImageView> makeIcon(double side) const {
        const auto icon = std::make_shared<ImageView>(symbol(mark_.symbol, side));
        icon->setContentGravity(lightmorph::ContentGravity::Center);
        icon->setTintColor(mark_.color);
        return icon;
    }

    const Mark mark_;
    std::shared_ptr<View> ring_;
    std::shared_ptr<View> plate_;
    std::shared_ptr<ImageView> icon_;
    std::shared_ptr<AsyncImageView> picture_;
    std::shared_ptr<View> badge_;
    std::shared_ptr<ImageView> badgeIcon_;
    std::shared_ptr<Label> name_;
    std::shared_ptr<Label> detail_;
};

std::shared_ptr<ServiceTiles> ServiceTiles::create(std::function<void(const std::string &)> choose) {
    const auto tiles = std::make_shared<ServiceTiles>();
    for (const auto &mark : marks()) {
        const auto tile = std::make_shared<Tile>(mark);
        tile->create();
        tile->addAction(
            [choose, service = std::string(mark.service)](const std::shared_ptr<Control> &) { choose(service); },
            ControlEvent::TouchUpInside
        );
        tiles->addSubview(tile);
        tiles->tiles_.push_back(tile);
    }
    return tiles;
}

void ServiceTiles::setAccounts(const std::vector<Item> &accounts) {
    for (const auto &tile : tiles_) {
        if (const auto account = std::ranges::find(accounts, tile->service(), &Item::name); account != accounts.end()) {
            tile->configure(*account);
        }
    }
}

void ServiceTiles::setChosen(const std::string &service) {
    chosen_ = service;
    for (const auto &tile : tiles_) {
        tile->setChosen(service == tile->service());
    }
}

std::shared_ptr<View> ServiceTiles::chosen() const {
    const auto tile = std::ranges::find(tiles_, chosen_, [](const auto &tile) { return std::string(tile->service()); });
    return tile == tiles_.end() ? nullptr : *tile;
}

lightmorph::Size ServiceTiles::sizeThatFits(lightmorph::Size size) const {
    const auto tile = sizes();
    const size_t columns = columnsFor(size.width);
    const size_t rows = (tiles_.size() + columns - 1) / columns;
    return {
        columns * tile.side + (columns - 1) * tile.spacing, rows * tile.height() + (rows - 1) * tile.spacing
    };
}

void ServiceTiles::layoutSubviews() {
    View::layoutSubviews();
    const auto tile = sizes();
    const double width = bounds().size.width;
    const size_t columns = columnsFor(width);
    for (size_t at = 0; at < tiles_.size(); ++at) {
        const size_t row = at / columns;
        const size_t count = std::min(columns, tiles_.size() - row * columns);
        const double step = tile.side + tile.spacing;
        // A name may be longer than its picture.
        const double left = (width - count * step) / 2 + (at % columns) * step;
        tiles_[at]->setFrame({left, row * (tile.height() + tile.spacing), step, tile.height()});
    }
}

namespace {
class ServicesController final : public ViewController {
    public:
    ServicesController() {
        setModalPresentationStyle(PresentationStyle::OverFullScreen);
        setModalPresentationCapturesStatusBarAppearance(true);
    }

    std::shared_ptr<View> preferredFocusedView() override {
        return tiles_->chosen();
    }

    protected:
    void viewDidLoad() override {
        ViewController::viewDidLoad();
        view()->setTintColor(accentColor());
        view()->setBackgroundColor(Color::systemBackground());
        title_ = makeLabel(isOnTelevision() ? 56 : 32, FontWeight::Bold);
        title_->setText(tr("Who’s Listening?"));
        title_->setTextAlignment(TextAlignment::Center);
        title_->setNumberOfLines(2);
        const auto weak = std::weak_ptr(self());
        tiles_ = ServiceTiles::create([weak](const std::string &service) {
            if (const auto controller = weak.lock()) {
                controller->choose(service);
            }
        });
        close_ = std::make_shared<Button>();
        auto configuration = ButtonConfiguration::glass();
        configuration.title = tr("Cancel");
        configuration.titleFont = Font::systemFont(17, FontWeight::Regular);
        close_->setConfiguration(configuration);
        close_->setAction([weak](const std::shared_ptr<Control> &) {
            if (const auto controller = weak.lock()) {
                controller->dismiss(true);
            }
        });
        // A remote has a button to go back.
        close_->setHidden(isOnTelevision());
        view()->addSubview(title_);
        view()->addSubview(tiles_);
        view()->addSubview(close_);
        closeWithEscape(*this);
        Engine::shared().observe(self(), [weak] {
            if (const auto controller = weak.lock()) {
                controller->update();
            }
        });
        update();
    }

    void viewDidLayoutSubviews() override {
        ViewController::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        const double width = size.width - 2 * margin;
        const double bottom = size.height - std::max(view()->safeAreaInsets().bottom, 16.0) - 8;
        close_->setFrame({(size.width - buttonWidth) / 2, bottom - buttonHeight, buttonWidth, buttonHeight});
        const double end = close_->isHidden() ? size.height : bottom - buttonHeight;
        const double title = title_->sizeThatFits({width, 200}).height;
        const auto tiles = tiles_->sizeThatFits({width, end});
        const double between = isOnTelevision() ? 72 : 32;
        const double top = std::round((end - title - between - tiles.height) / 2);
        title_->setFrame({margin, top, width, title});
        tiles_->setFrame({(size.width - tiles.width) / 2, top + title + between, tiles.width, tiles.height});
    }

    private:
    static constexpr double margin = 24;
    static constexpr double buttonWidth = 220;
    static constexpr double buttonHeight = 50;

    std::shared_ptr<ServicesController> self() {
        return std::static_pointer_cast<ServicesController>(shared_from_this());
    }

    void choose(const std::string &service) {
        wanted_ = service;
        asked_ = false;
        if (Engine::shared().state().service != service) {
            Engine::shared().perform(MusicActionSetService, 0, service);
        }
        advance();
    }

    void update() {
        const auto &state = Engine::shared().state();
        const auto shown = state.service + '\n' + state.avatar + '\n' + (state.library ? "in" : "out");
        if (std::exchange(shown_, shown) != shown) {
            tiles_->setChosen(state.service);
            Engine::shared().page("accounts", [weak = std::weak_ptr(self())](const Page &page) {
                const auto controller = weak.lock();
                if (controller && !page.sections.empty()) {
                    controller->tiles_->setAccounts(page.sections[0].items);
                }
            });
        }
        advance();
    }

    // Once the service that was chosen is the one of the app.
    void advance() {
        const auto &state = Engine::shared().state();
        if (wanted_.empty() || state.service != wanted_) {
            return;
        }
        if (!state.library) {
            if (!std::exchange(asked_, true)) {
                Engine::shared().signIn();
            }
            return;
        }
        // The sheet that says who came in goes first, and tells when it is gone.
        if (presentedViewController() || std::exchange(leaves_, true)) {
            return;
        }
        // That sheet is still ending its own way out.
        view()->window()->eventDispatcher()->addTimer(Timer::create(0, false, [weak = std::weak_ptr(self())](Timer &) {
            if (const auto controller = weak.lock()) {
                controller->dismiss(true);
            }
        }));
    }

    std::shared_ptr<Label> title_;
    std::shared_ptr<ServiceTiles> tiles_;
    std::shared_ptr<Button> close_;
    std::string shown_;
    std::string wanted_;
    bool asked_ = false;
    bool leaves_ = false;
};
} // namespace

void showServices() {
    shell().front()->present(std::make_shared<ServicesController>());
}

} // namespace music
