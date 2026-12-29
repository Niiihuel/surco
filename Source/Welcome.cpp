#include "Welcome.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/SearchController/SearchController.h"
#include "Morphglass/Controllers/WelcomeController/WelcomeController.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Feedback/SelectionFeedbackGenerator/SelectionFeedbackGenerator.h"
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/CollectionViewCompositionalLayout/CollectionViewCompositionalLayout.h"
#include "Morphglass/Views/CollectionViewDiffableDataSource/CollectionViewDiffableDataSource.h"
#include "Morphglass/Views/SearchBar/SearchBar.h"
#include "Morphglass/Views/SearchTextField/SearchTextField.h"
#include "Morphglass/Views/SegmentedControl/SegmentedControl.h"
#include "Morphglass/Views/ShapeView/ShapeView.h"
#include "Scene/ColorMatrixFilter.h"
#include "Scene/GradientLayer.h"
#include "Words.h"
#include <algorithm>
#include <map>
#ifdef __APPLE__
#include <TargetConditionals.h>
#endif

using namespace morphglass;

namespace music {
namespace {
constexpr size_t mostArtists = 10;
constexpr double margin = 24;
// Where the buttons of a bar begin.
constexpr double barMargin = 20;
constexpr double buttonHeight = 50;
// No bar of a system is as high.
constexpr double leastKeyboard = 120;
constexpr double buttonWidth = 220;
// Of what is read or written in the middle of a wide window.
constexpr double column = 460;
constexpr double fading = 0.35;
// After the last letter, before it searches.
constexpr double typingDelay = 0.35;
// A window of one can be as narrow as a phone, and has no finger to swipe it.
#if defined(__ANDROID__) || (defined(__APPLE__) && TARGET_OS_IPHONE)
constexpr bool isComputer = false;
#else
constexpr bool isComputer = true;
#endif

ButtonConfiguration buttonNamed(const std::string &title, bool prominent) {
    auto configuration = ButtonConfiguration::glass(
        prominent ? ButtonConfiguration::Style::ProminentGlass : ButtonConfiguration::Style::Glass
    );
    configuration.title = title;
    configuration.titleFont = Font::systemFont(17, prominent ? FontWeight::Semibold : FontWeight::Regular);
    return configuration;
}

// What the pages share: a title, a line about it and what goes on or leaves.
class Stage : public ViewController {
    public:
    void setFinished(std::function<void()> finished) {
        finished_ = std::move(finished);
    }

    protected:
    Stage() {
        setModalPresentationStyle(PresentationStyle::OverFullScreen);
        setModalPresentationCapturesStatusBarAppearance(true);
    }

    void viewDidLoad() override {
        ViewController::viewDidLoad();
        view()->setTintColor(accentColor());
        // As the greeting's, so that only what is over it changes.
        view()->setBackgroundColor(Color::systemBackground());
        title_ = makeLabel(32, FontWeight::Bold);
        title_->setNumberOfLines(2);
        text_ = makeLabel(17, FontWeight::Regular, Color::secondaryLabel());
        text_->setNumberOfLines(3);
        for (const auto &label : {title_, text_}) {
            label->setTextAlignment(TextAlignment::Center);
        }
        first_ = std::make_shared<Button>();
        second_ = std::make_shared<Button>();
        second_->setConfiguration(buttonNamed(tr("Not Now"), false));
        KeyCommand key;
        key.modifiers = 0;
        key.key = Key::Return;
        first_->setKeyboardShortcut(key);
        key.key = Key::Escape;
        second_->setKeyboardShortcut(key);
        second_->setAction([this](const std::shared_ptr<Control> &) { finish(); });
    }

    bool isWide() {
        return view()->bounds().size.width >= 700 || isLow();
    }

    // A phone on its side.
    bool isLow() {
        const auto size = view()->bounds().size;
        return size.height < 500 && size.width > size.height;
    }

    // What is left free at each side: the camera of a phone on its side is at one of them.
    double edge() {
        const auto safe = view()->safeAreaInsets();
        return std::max({safe.left, safe.right, isLow() ? barMargin : margin});
    }

    // The buttons, at the foot of the page. Gives where they begin.
    double placeButtons() {
        const auto size = view()->bounds().size;
        // A keyboard covers them, and leaves its room to what is looked for.
        const double bottom = view()->safeAreaInsets().bottom;
        const double foot = size.height - (bottom > leastKeyboard ? 34 : std::max(bottom, 16.0)) - 8;
        if (isWide()) {
            const double top = foot - (isLow() ? 0 : 24) - buttonHeight;
            second_->setFrame({size.width / 2 - buttonWidth - 8, top, buttonWidth, buttonHeight});
            first_->setFrame({size.width / 2 + 8, top, buttonWidth, buttonHeight});
            return top;
        }
        const double top = foot - 2 * buttonHeight - 10;
        first_->setFrame({margin, top, size.width - 2 * margin, buttonHeight});
        second_->setFrame({margin, top + buttonHeight + 10, size.width - 2 * margin, buttonHeight});
        return top;
    }

    void finish() {
        if (const auto finished = std::exchange(finished_, nullptr)) {
            finished();
        }
    }

    std::shared_ptr<Label> title_;
    std::shared_ptr<Label> text_;
    std::shared_ptr<Button> first_;
    std::shared_ptr<Button> second_;

    private:
    std::function<void()> finished_;
};

// An artist's picture in a circle, with a ring around it once they are chosen.
class ArtistCell final : public CollectionViewCell {
    public:
    static constexpr double textHeight = 30;

    void configure(const Item &item) {
        if (!cover_) {
            ring_ = ShapeView::create(Shape::circle(), std::nullopt);
            ring_->setStroke(accentColor());
            ring_->setStrokeStyle({.lineWidth = 3, .isInside = true});
            ring_->setUserInteractionEnabled(false);
            cover_ = makeCover(0);
            cover_->setClipsToBounds(true);
            mark_ = std::make_shared<ImageView>(symbol("checkmark.circle.fill", 24, ImageSymbolWeight::Semibold));
            mark_->setContentGravity(lightmorph::ContentGravity::Center);
            mark_->setTintColor(accentColor());
            // For the check itself, which is a hole.
            mark_->setBackgroundColor(Color::white());
            mark_->layer()->setCornerRadius(markSide / 2);
            name_ = makeLabel(14, FontWeight::Medium);
            name_->setTextAlignment(TextAlignment::Center);
            const std::vector<std::shared_ptr<View>> views{ring_, cover_, mark_, name_};
            for (const auto &view : views) {
                contentView()->addSubview(view);
            }
        }
        cover_->setURL(smallCover(item.cover));
        name_->setText(item.name);
        setAccessibilityLabel(item.name);
    }

    // `full` is whether no more can be chosen.
    void setChosen(bool chosen, bool full) {
        ring_->setAlpha(chosen ? 1 : 0);
        mark_->setAlpha(chosen ? 1 : 0);
        ring_->setTransform(scaled(chosen ? 1 : 0.85));
        mark_->setTransform(scaled(chosen ? 1 : 0.3));
        cover_->setTransform(scaled(chosen ? 0.88 : 1));
        contentView()->setAlpha(chosen || !full ? 1 : 0.4);
        setAccessibilityTraits(
            chosen ? AccessibilityTraits::Button | AccessibilityTraits::Selected : AccessibilityTraits::Button
        );
    }

    protected:
    void layoutSubviews() override {
        CollectionViewCell::layoutSubviews();
        if (!cover_) {
            return;
        }
        const double side = contentView()->bounds().size.width;
        const auto place = [&](const std::shared_ptr<View> &view, lightmorph::Point center, double side) {
            // Its frame is not its own while it is scaled.
            view->setBounds({0, 0, side, side});
            view->setCenter(center);
        };
        const lightmorph::Point center{side / 2, side / 2};
        place(ring_, center, side);
        place(cover_, center, side);
        cover_->layer()->setCornerRadius(side / 2);
        // On the circle, at 45 degrees.
        const double corner = side / 2 * (1 + std::numbers::sqrt2 / 2) - 3;
        place(mark_, {corner, corner}, markSide);
        name_->setFrame({-4, side + 8, side + 8, 20});
    }

    private:
    static constexpr double markSide = 24;

    static lightmorph::Transform3D scaled(double scale) {
        return lightmorph::Transform3D::scale(scale, scale, 1);
    }

    std::shared_ptr<ShapeView> ring_;
    std::shared_ptr<AsyncImageView> cover_;
    std::shared_ptr<ImageView> mark_;
    std::shared_ptr<Label> name_;
};

// A mouse drags it too: its wheel only goes up and down.
class GenresView final : public ScrollView {
    public:
    GenresView() {
        setSupportsPointerDragScrolling(true);
    }
};

// The artists that Deezer offers, of each genre or found by name. With each one that is chosen come others like them.
class ArtistsPage final : public Stage, public CollectionViewDelegate, public SearchResultsUpdating {
    public:
    void didSelectItemAtIndexPath(CollectionView &, const IndexPath &path) override {
        if (const auto address = source_->itemIdentifierForIndexPath(path)) {
            choose(*address);
        }
    }

    void scrollViewDidScroll(ScrollView &view) override {
        if (&view == genres_.get()) {
            fadeGenres();
        }
    }

    void updateSearchResults(SearchController &) override {
        // It also says when it begins and when it ends.
        if (std::exchange(sought_, words()) != words()) {
            search();
        }
    }

    protected:
    void viewDidLoad() override {
        Stage::viewDidLoad();
        const auto weak = std::weak_ptr(self());
        title_->setText(tr("Who Do You Listen To?"));
        // The artists fade at both ends of it, to let the colors be seen behind the words and the buttons.
        room_ = std::make_shared<View>();
        roomMask_ = std::make_shared<lightmorph::GradientLayer>();
        roomMask_->setColors({{0, 0, 0, 0}, {0, 0, 0, 1}, {0, 0, 0, 1}, {0, 0, 0, 0}});
        room_->layer()->setMask(roomMask_);
        field_ = std::make_shared<SearchTextField>();
        // That of a computer is a dark box for its bars, and not the glass that goes over colors.
        if (isComputer) {
            TraitCollection glass;
            glass.userInterfaceIdiom = UserInterfaceIdiom::Pad;
            field_->setTraitOverrides(glass);
        }
        field_->setPlaceholder(tr("Find an Artist"));
        field_->addAction([this](const std::shared_ptr<Control> &) { search(); }, ControlEvent::EditingChanged);
        search_ = SearchController::create();
        search_->setSearchResultsUpdater(self());
        search_->searchBar()->setPlaceholder(tr("Find an Artist"));
        const auto go = [weak] {
            if (const auto page = weak.lock()) {
                page->failed_ ? page->load() : page->save();
            }
        };
        go_ = std::make_shared<BarButtonItem>(tr("Continue"), go);
        go_->setProminent(true);
        navigationItem()->setTitle(tr("Who Do You Listen To?"));
        navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Never);
        navigationItem()->setLeftBarButtonItem(std::make_shared<BarButtonItem>(tr("Not Now"), [weak] {
            if (const auto page = weak.lock()) {
                page->finish();
            }
        }));
        navigationItem()->setPreferredSearchBarPlacement(SearchBarPlacement::IntegratedButton);
        navigationItem()->setSearchBarPlacementAllowsToolbarIntegration(false);
        genres_ = std::make_shared<GenresView>();
        genres_->setShowsHorizontalScrollIndicator(false);
        genres_->setAlwaysBounceHorizontal(true);
        genres_->setDelegate(self());
        genreRoom_ = std::make_shared<View>();
        genreMask_ = std::make_shared<lightmorph::GradientLayer>();
        genreMask_->setStartPoint({0, 0.5});
        genreMask_->setEndPoint({1, 0.5});
        genreRoom_->layer()->setMask(genreMask_);
        genreRoom_->addSubview(genres_);
        message_ = makeLabel(17, FontWeight::Regular, Color::secondaryLabel());
        message_->setTextAlignment(TextAlignment::Center);
        message_->setNumberOfLines(3);
        wheel_ = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Large);
        feedback_ = SelectionFeedbackGenerator::create(view());

        artists_ = std::make_shared<CollectionView>(std::make_shared<CollectionViewCompositionalLayout>(
            [this](size_t, const CollectionLayoutEnvironment &) { return layout(); }
        ));
        artists_->setBackgroundColor(Color::clear());
        artists_->setAlwaysBounceVertical(true);
        artists_->setKeyboardDismissMode(ScrollViewKeyboardDismissMode::OnDrag);
        artists_->setContentInsetAdjustmentBehavior(ScrollViewContentInsetAdjustmentBehavior::Never);
        artists_->registerCellClass<ArtistCell>("artist");
        artists_->setDelegate(self());
        source_ = CollectionViewDiffableDataSource<int, std::string>::make(
            artists_, [this](CollectionView &view, const IndexPath &path, const std::string &address) {
                const auto cell = view.dequeueReusableCell<ArtistCell>("artist", path);
                cell->configure(known_.at(address));
                cell->setChosen(isChosen(address), chosen_.size() == mostArtists);
                return cell;
            }
        );

        room_->addSubview(artists_);
        const std::vector<std::shared_ptr<View>> views{
            room_, message_, wheel_, title_, text_, field_, genreRoom_, first_, second_
        };
        for (const auto &item : views) {
            view()->addSubview(item);
        }
        first_->setAction([go](const std::shared_ptr<Control> &) { go(); });
        updateCount();
        load();
    }

    void viewDidLayoutSubviews() override {
        Stage::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        const bool wide = isWide();
        const double foot = placeButtons();
        const double width = std::min(size.width - 2 * margin, column);
        const double left = (size.width - width) / 2;
        const bool low = isLow();
        setLow(low);
        const auto safe = view()->safeAreaInsets();
        const double top = low ? size.height : std::min(foot, size.height - safe.bottom);
        double y = low ? safe.top + 8 : std::max(safe.top, 20.0) + (wide ? 20 : 8);
        if (!low) {
            const auto place = [&](const std::shared_ptr<View> &view, double height, double after) {
                view->setFrame({left, y, width, height});
                y += height + after;
            };
            place(title_, title_->sizeThatFits({width, 100}).height, 6);
            // As high with a count as with what it is about, or the artists would move.
            place(text_, 42, 12);
            place(field_, 44, 12);
        }
        // As wide as the artists.
        genreRoom_->setFrame({(size.width - artistsWidth()) / 2, y, artistsWidth(), 34});
        genres_->setFrame({0, 0, artistsWidth(), 34});
        genreMask_->setFrame({0, 0, artistsWidth(), 34});
        placeGenres();
        y += genreButtons_.empty() ? 0 : 34;
        const double height = std::max(1.0, top - y);
        room_->setFrame({0, y, size.width, height});
        artists_->setFrame({0, 0, size.width, height});
        artists_->setContentInset({ends, 0, low ? std::max(ends, safe.bottom) : ends, 0});
        roomMask_->setFrame({0, 0, size.width, height});
        roomMask_->setLocations(std::vector<double>{0, ends / height, 1 - ends / height, 1});
        const double middle = (y + top) / 2;
        message_->setFrame({left, middle - 40, width, 80});
        wheel_->setCenter({size.width / 2, middle});
        if (!std::exchange(placed_, true)) {
            artists_->setContentOffset({0, -artists_->contentInset().top_});
        }
    }

    private:
    std::shared_ptr<ArtistsPage> self() {
        return std::static_pointer_cast<ArtistsPage>(shared_from_this());
    }

    bool isChosen(const std::string &address) const {
        return std::ranges::find(chosen_, address) != chosen_.end();
    }

    // A phone on its side has no room but for the artists: the rest goes in a bar, where the search is a button.
    void setLow(bool low) {
        if (low_ == low) {
            return;
        }
        if (low_) {
            endSearch();
        }
        low_ = low;
        for (const std::shared_ptr<View> &view :
             std::initializer_list<std::shared_ptr<View>>{title_, text_, field_, first_, second_}) {
            view->setHidden(low);
        }
        navigationItem()->setSearchController(low ? search_ : nullptr);
        if (const auto navigation = navigationController()) {
            navigation->setNavigationBarHidden(!low);
        }
    }

    // What is looked for.
    std::string words() const {
        return low_ == true ? search_->searchBar()->text() : std::string(field_->text());
    }

    void endSearch() {
        field_->setText("");
        field_->resignFirstResponder();
        sought_.clear();
        search_->searchBar()->setText("");
        search_->setActive(false);
        if (typing_) {
            typing_->invalidate();
        }
        found_.clear();
    }

    // Those of the genre, or what was found.
    std::vector<std::string> &shown() {
        return words().empty() ? lists_[genre_] : found_;
    }

    // The addresses of the artists, each once, which are known from then on.
    std::vector<std::string> take(const std::vector<Item> &items) {
        std::vector<std::string> addresses;
        for (const auto &item : items) {
            if (item.kind == MusicKindArtist && std::ranges::find(addresses, item.address) == addresses.end()) {
                known_[item.address] = item;
                addresses.push_back(item.address);
            }
        }
        return addresses;
    }

    void show(bool animated) {
        DiffableDataSourceSnapshot<int, std::string> snapshot;
        snapshot.appendSections({0});
        snapshot.appendItems(shown(), 0);
        source_->apply(snapshot, animated);
        wheel_->stopAnimating();
    }

    void say(const std::string &message) {
        message_->setText(message);
        message_->setHidden(message.empty());
    }

    // Reads artists for what shows now. An answer that comes after something else was asked for is not shown.
    void ask(const std::string &address, std::function<void(const Page &)> answered) {
        say({});
        wheel_->startAnimating();
        Engine::shared().page(
            address, [weak = std::weak_ptr(self()), now = ++request_, answered = std::move(answered)](const Page &page) {
                const auto controller = weak.lock();
                if (controller && controller->request_ == now) {
                    answered(page);
                    controller->show(false);
                }
            }
        );
    }

    void load() {
        failed_ = false;
        updateCount();
        ask(genre_.empty() ? "artists" : genre_, [this](const Page &page) {
            failed_ = !page.error.empty();
            say(failed_ ? sentence(page.error) : "");
            updateCount();
            for (const auto &section : page.sections) {
                if (section.look == Look::Categories) {
                    setGenres(section.items);
                } else {
                    lists_[genre_] = take(section.items);
                }
            }
        });
    }

    void search() {
        if (typing_) {
            typing_->invalidate();
        }
        const auto words = this->words();
        if (words.empty()) {
            ++request_;
            found_.clear();
            say({});
            show(false);
            return;
        }
        typing_ = Timer::create(typingDelay, false, [weak = std::weak_ptr(self()), words](Timer &) {
            const auto page = weak.lock();
            if (!page) {
                return;
            }
            page->ask("search:" + words, [raw = page.get()](const Page &found) {
                raw->found_.clear();
                for (const auto &section : found.sections) {
                    if (const auto artists = raw->take(section.items); !artists.empty()) {
                        raw->found_ = artists;
                    }
                }
                raw->say(!found.error.empty() ? sentence(found.error) : raw->found_.empty() ? tr("No Artists Found") : "");
            });
        });
        if (const auto window = view()->window()) {
            window->eventDispatcher()->addTimer(typing_);
        }
    }

    void setGenres(const std::vector<Item> &genres) {
        for (const auto &button : genreButtons_) {
            button.second->removeFromSuperview();
        }
        genreButtons_.clear();
        const auto add = [this](const std::string &address, const std::string &name) {
            const auto button = std::make_shared<Button>();
            button->setAction([this, address](const std::shared_ptr<Control> &) { setGenre(address); });
            auto configuration = ButtonConfiguration();
            configuration.title = name;
            configuration.titleFont = Font::systemFont(14, FontWeight::Medium);
            configuration.cornerRadius = ButtonConfiguration::capsule;
            configuration.contentInsets = {7, 14, 7, 14};
            button->setConfiguration(configuration);
            genres_->addSubview(button);
            genreButtons_.emplace_back(address, button);
        };
        add("", tr("All"));
        for (const auto &genre : genres) {
            add(genre.address, genre.name);
        }
        updateGenres();
        view()->setNeedsLayout();
    }

    void updateGenres() {
        for (const auto &[address, button] : genreButtons_) {
            const bool now = address == genre_;
            auto configuration = *button->configuration();
            configuration.style = ButtonConfiguration::Style::Filled;
            configuration.backgroundColor = now ? accentColor() : Color::tertiarySystemFill();
            configuration.foregroundColor = now ? Color::white() : Color::label();
            button->setConfiguration(configuration);
            button->setAccessibilityTraits(
                now ? AccessibilityTraits::Button | AccessibilityTraits::Selected : AccessibilityTraits::Button
            );
        }
    }

    void placeGenres() {
        double x = 0;
        for (const auto &[address, button] : genreButtons_) {
            const double width = std::ceil(button->sizeThatFits({300, 34}).width);
            button->setFrame({x, 0, width, 34});
            x += width + 8;
        }
        const double width = std::max(0.0, x - 8);
        genres_->setContentSize({width, 34});
        // In the middle where all of them fit, but under a bar.
        const double room = low_ == true ? 0 : std::max(0.0, (artistsWidth() - width) / 2);
        genres_->setContentInset({0, room, 0, room});
        if (room > 0) {
            genres_->setContentOffset({-room, 0});
        }
        fadeGenres();
    }

    // At the sides where there are more of them.
    void fadeGenres() {
        const double width = artistsWidth();
        const double before = genres_->contentOffset().x;
        const double after = genres_->contentSize().width - before - width;
        const auto end = [](double hidden) { return float(1 - std::clamp(hidden / ends, 0.0, 1.0)); };
        genreMask_->setColors({{0, 0, 0, end(before)}, {0, 0, 0, 1}, {0, 0, 0, 1}, {0, 0, 0, end(after)}});
        genreMask_->setLocations(std::vector<double>{0, ends / width, 1 - ends / width, 1});
    }

    void setGenre(const std::string &address) {
        genre_ = address;
        updateGenres();
        endSearch();
        artists_->setContentOffset({0, -artists_->contentInset().top_});
        if (lists_[genre_].empty()) {
            show(false);
            load();
        } else {
            ++request_;
            say({});
            show(false);
        }
    }

    void choose(const std::string &address) {
        const bool chosen = isChosen(address);
        if (!chosen && chosen_.size() == mostArtists) {
            // No more fit.
            text_->setTransform(lightmorph::Transform3D::scale(1.2, 1.2, 1));
            View::animateSpring(0.4, 0.5, 0, 0, {}, [this] { text_->setTransform({}); });
            return;
        }
        feedback_->selectionChanged();
        if (chosen) {
            std::erase(chosen_, address);
        } else {
            chosen_.push_back(address);
        }
        if (!words().empty()) {
            // It goes first among those of the genre.
            endSearch();
            ++request_;
            auto &list = lists_[genre_];
            std::erase(list, address);
            list.insert(list.begin(), address);
            show(false);
            artists_->setContentOffset({0, -artists_->contentInset().top_});
        }
        updateCount();
        View::animateSpring(0.35, 0.3, 0, 0, {}, [this] {
            for (const auto &cell : artists_->visibleCells()) {
                const auto path = artists_->indexPathForCell(cell);
                const auto shown = path ? source_->itemIdentifierForIndexPath(*path) : std::nullopt;
                if (shown) {
                    std::static_pointer_cast<ArtistCell>(cell)->setChosen(
                        isChosen(*shown), chosen_.size() == mostArtists
                    );
                }
            }
        });
        if (!chosen && chosen_.size() < mostArtists) {
            addSimilar(address);
        }
    }

    // Beside the one that was chosen.
    void addSimilar(const std::string &address) {
        const auto number = [](const std::string &address) { return address.substr(address.rfind(':') + 1); };
        std::string names = number(address);
        for (const auto &other : lists_[genre_]) {
            names += other == address ? "" : "," + number(other);
        }
        Engine::shared().page("similar:" + names, [weak = std::weak_ptr(self()), address, genre = genre_](const Page &page) {
            const auto controller = weak.lock();
            if (!controller || page.sections.empty()) {
                // They are as good without them.
                return;
            }
            auto &list = controller->lists_[genre];
            auto similar = controller->take(page.sections[0].items);
            std::erase_if(similar, [&](const std::string &one) { return std::ranges::find(list, one) != list.end(); });
            similar.resize(std::min<size_t>(similar.size(), 3));
            const auto at = std::ranges::find(list, address);
            list.insert(at == list.end() ? at : at + 1, similar.begin(), similar.end());
            if (controller->genre_ == genre && controller->words().empty()) {
                controller->show(true);
            }
        });
    }

    void updateCount() {
        const auto count = chosen_.size();
        text_->setText(
            count == 0 ? tr("Choose up to 10. Deezer adds them to your library and recommends music by them.")
                       : std::to_string(count) + tr(" of ") + std::to_string(mostArtists)
        );
        text_->setTextColor(Color::secondaryLabel());
        navigationItem()->setSubtitle(count == 0 ? tr("Choose up to 10") : text_->text());
        const auto next = failed_ ? tr("Try Again") : tr("Continue");
        const bool goes = failed_ || (count > 0 && !saving_);
        first_->setConfiguration(buttonNamed(next, true));
        first_->setEnabled(goes);
        go_->setTitle(next);
        // One that is off cannot be read over the colors.
        navigationItem()->setRightBarButtonItems(
            goes ? std::vector{go_} : std::vector<std::shared_ptr<BarButtonItem>>(), true
        );
    }

    void save() {
        saving_ = true;
        updateCount();
        wheel_->startAnimating();
        std::string all;
        for (const auto &address : chosen_) {
            all += address + "\n";
        }
        Engine::shared().perform(
            MusicActionChooseArtists, 0, all, [weak = std::weak_ptr(self())](const std::string &error, const std::string &) {
                const auto page = weak.lock();
                if (!page) {
                    return;
                }
                page->saving_ = false;
                page->wheel_->stopAnimating();
                page->updateCount();
                if (!error.empty()) {
                    page->text_->setText(sentence(error));
                    page->text_->setTextColor(Color::systemOrange());
                    page->navigationItem()->setSubtitle(sentence(error));
                    return;
                }
                // What Deezer recommends is another now, and there is more in the library.
                Engine::shared().changed("home");
                page->finish();
            }
        );
    }

    double artistsWidth() {
        return std::min(view()->bounds().size.width, 1000.0) - 2 * edge();
    }

    std::shared_ptr<CollectionLayoutSection> layout() {
        using Dimension = CollectionLayoutDimension;
        const bool wide = isWide();
        const double whole = view()->bounds().size.width;
        const double spacing = wide ? 24 : 16;
        // As many as fit at about their size, from one side to the other.
        const double width = artistsWidth();
        const double columns = wide ? std::round((width + spacing) / (116 + spacing)) : 3;
        const double side = (width - (columns - 1) * spacing) / columns;
        const auto item = CollectionLayoutItem::make({Dimension::absolute(side), Dimension::fractionalHeight(1)});
        const auto group = CollectionLayoutGroup::horizontal(
            {Dimension::absolute(width), Dimension::absolute(side + ArtistCell::textHeight)},
            std::vector<std::shared_ptr<CollectionLayoutItem>>(size_t(columns), item)
        );
        group->setInterItemSpacing(CollectionLayoutSpacing::fixed(spacing));
        auto section = CollectionLayoutSection::make(group);
        section->setInterGroupSpacing(wide ? 20 : 14);
        section->setContentInsetsReference(ContentInsetsReference::None);
        const double room = (whole - width) / 2;
        section->setContentInsets({0, room, 0, room});
        return section;
    }

    // Where they fade, above and below, and the genres at the sides.
    static constexpr double ends = 22;

    std::shared_ptr<View> room_;
    std::shared_ptr<lightmorph::GradientLayer> roomMask_;
    std::shared_ptr<View> genreRoom_;
    std::shared_ptr<lightmorph::GradientLayer> genreMask_;
    std::shared_ptr<SearchTextField> field_;
    std::shared_ptr<SearchController> search_;
    // What it was last looked for in the bar.
    std::string sought_;
    std::shared_ptr<BarButtonItem> go_;
    std::optional<bool> low_;
    std::shared_ptr<ScrollView> genres_;
    std::vector<std::pair<std::string, std::shared_ptr<Button>>> genreButtons_;
    std::shared_ptr<CollectionView> artists_;
    std::shared_ptr<CollectionViewDiffableDataSource<int, std::string>> source_;
    std::shared_ptr<Label> message_;
    std::shared_ptr<ActivityIndicatorView> wheel_;
    std::shared_ptr<SelectionFeedbackGenerator> feedback_;
    std::shared_ptr<Timer> typing_;
    std::map<std::string, Item> known_;
    // Those of each genre by its address, which is empty for all of them, and what was found.
    std::map<std::string, std::vector<std::string>> lists_;
    std::vector<std::string> found_;
    std::vector<std::string> chosen_;
    std::string genre_;
    unsigned request_ = 0;
    bool failed_ = false;
    bool saving_ = false;
    bool placed_ = false;
};

void presentArtists(const std::shared_ptr<ViewController> &over, std::function<void()> finished) {
    const auto artists = std::make_shared<ArtistsPage>();
    artists->setFinished(std::move(finished));
    const auto navigation = std::make_shared<NavigationController>();
    navigation->setModalPresentationStyle(PresentationStyle::OverFullScreen);
    navigation->setModalPresentationCapturesStatusBarAppearance(true);
    navigation->setNavigationBarHidden(true);
    navigation->pushViewController(artists, false);
    navigation->view()->setTintColor(accentColor());
    navigation->view()->setAlpha(0);
    over->present(navigation, false);
    View::animate(fading, [&] { navigation->view()->setAlpha(1); });
}

// Under the greeting: who it is, and then the artists.
class AccountPage final : public Stage {
    public:
    // The greeting is gone.
    void begin() {
        begun_ = true;
        update();
    }

    // Where a remote begins.
    std::shared_ptr<View> preferredFocusedView() override {
        return first_;
    }

    protected:
    void viewDidLoad() override {
        Stage::viewDidLoad();
        const auto weak = std::weak_ptr(self());
        icon_ = std::make_shared<ImageView>();
        icon_->setContentGravity(lightmorph::ContentGravity::Center);
        service_ = std::make_shared<SegmentedControl>();
        service_->setSegments({{"Deezer"}, {"Spotify"}});
        service_->setAccessibilityLabel(tr("Service"));
        service_->addAction([](const std::shared_ptr<Control> &control) {
            const auto chosen = std::static_pointer_cast<SegmentedControl>(control)->selectedSegmentIndex();
            Engine::shared().perform(MusicActionSetService, 0, chosen == 1 ? "Spotify" : "Deezer");
        }, ControlEvent::ValueChanged);
        first_->setConfiguration(buttonNamed(tr("Sign In"), true));
        first_->setAction([](const std::shared_ptr<Control> &) { Engine::shared().signIn(); });
        wheel_ = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Large);
        const std::vector<std::shared_ptr<View>> views{icon_, title_, text_, service_, first_, second_, wheel_};
        for (const auto &item : views) {
            view()->addSubview(item);
        }
        Engine::shared().observe(self(), [weak] {
            if (const auto page = weak.lock()) {
                page->update();
            }
        });
        update();
    }

    void viewDidLayoutSubviews() override {
        Stage::viewDidLayoutSubviews();
        const auto size = view()->bounds().size;
        const double foot = placeButtons();
        const double width = std::min(size.width - 2 * margin, column);
        const double left = (size.width - width) / 2;
        const double titleHeight = title_->sizeThatFits({width, 100}).height;
        const double textHeight = text_->sizeThatFits({width, 100}).height;
        const auto service = service_->sizeThatFits({serviceWidth, 100});
        double y = std::round((foot - iconSide - 28 - titleHeight - 10 - textHeight - 28 - service.height) / 2);
        icon_->setFrame({(size.width - iconSide) / 2, y, iconSide, iconSide});
        y += iconSide + 28;
        title_->setFrame({left, y, width, titleHeight});
        text_->setFrame({left, y + titleHeight + 10, width, textHeight});
        y += titleHeight + 10 + textHeight + 28;
        service_->setFrame({(size.width - serviceWidth) / 2, y, serviceWidth, service.height});
        wheel_->setCenter({size.width / 2, size.height / 2});
    }

    private:
    static constexpr double iconSide = 96;
    static constexpr double serviceWidth = 260;

    std::shared_ptr<AccountPage> self() {
        return std::static_pointer_cast<AccountPage>(shared_from_this());
    }

    void update() {
        const bool library = Engine::shared().state().library;
        title_->setText(Engine::shared().named("Sign In to Deezer"));
        text_->setText(Engine::shared().named("Your library, your playlists and full songs need a Deezer account."));
        const bool spotify = Engine::shared().state().isSpotify();
        service_->setSelectedSegmentIndex(spotify, true);
        icon_->setImage(symbol(spotify ? "spotify" : "deezer", iconSide));
        icon_->setTintColor(spotify ? Color(0.12f, 0.84f, 0.38f) : Color(0.64f, 0.22f, 1));
        // It comes once the greeting is gone, and not for whoever is in already.
        View::animate(fading, [&] {
            for (const auto &item : view()->subviews()) {
                item->setAlpha(item == wheel_ || (begun_ && !library) ? 1 : 0);
            }
        });
        // Once the sheet that says who came in is gone.
        if (!begun_ || !library || presentedViewController() || std::exchange(chooses_, true)) {
            return;
        }
        // That sheet is still ending its own way out.
        view()->window()->eventDispatcher()->addTimer(Timer::create(0, false, [weak = std::weak_ptr(self())](Timer &) {
            if (const auto page = weak.lock()) {
                // Spotify asks for them by itself.
                Engine::shared().state().isSpotify() ? page->finish() : page->askForArtists();
            }
        }));
    }

    // Whoever has some in the library chose them already, here, on another device or in Deezer itself.
    void askForArtists() {
        wheel_->startAnimating();
        Engine::shared().page("library:artists", [weak = std::weak_ptr(self())](const Page &library) {
            const auto page = weak.lock();
            if (!page) {
                return;
            }
            page->wheel_->stopAnimating();
            const auto finish = [weak] {
                if (const auto page = weak.lock()) {
                    page->finish();
                }
            };
            const bool chosen =
                std::ranges::any_of(library.sections, [](const Section &section) { return !section.items.empty(); });
            chosen ? finish() : presentArtists(page, finish);
        });
    }

    std::shared_ptr<ImageView> icon_;
    std::shared_ptr<SegmentedControl> service_;
    std::shared_ptr<ActivityIndicatorView> wheel_;
    bool begun_ = false;
    bool chooses_ = false;
};

// Takes away all that `under` presented, as the greeting goes.
void fadeAway(const std::shared_ptr<ViewController> &under, std::function<void()> finished) {
    std::vector<std::shared_ptr<View>> views;
    for (auto over = under->presentedViewController(); over; over = over->presentedViewController()) {
        views.push_back(over->view());
    }
    View::animate(
        fading, [&] { std::ranges::for_each(views, [](const auto &view) { view->setAlpha(0); }); },
        [under, finished = std::move(finished)](bool) {
            under->dismiss(false);
            if (finished) {
                finished();
            }
        }
    );
}
} // namespace

void welcome(const std::shared_ptr<ViewController> &app, std::function<void()> finished) {
    const auto account = std::make_shared<AccountPage>();
    account->setFinished([weak = std::weak_ptr(app), finished = std::move(finished)] {
        auto settings = Engine::shared().settings();
        settings.welcomed = true;
        Engine::shared().setSettings(settings);
        if (const auto app = weak.lock()) {
            fadeAway(app, finished);
        }
    });
    std::vector<WelcomeGreeting> greetings{
        {"hello", "Get Started", {}, "Swipe up to open"},
        {"hola", "Comenzar", {}, "Desliza hacia arriba para abrir"},
        {"bonjour", "Commencer", {}, "Balayer vers le haut pour ouvrir"},
        {"olá", "Começar", {}, "Deslize para cima para abrir"}
    };
    if (std::string(catalogLanguage()) == "es") {
        std::swap(greetings[0], greetings[1]);
    }
    const auto greeting = WelcomeController::create(std::move(greetings), [weak = std::weak_ptr(account)] {
        if (const auto account = weak.lock()) {
            account->begin();
        }
    });
    if (isComputer) {
        TraitCollection computer;
        computer.userInterfaceIdiom = UserInterfaceIdiom::Mac;
        greeting->setTraitOverrides(computer);
    } else {
        // shortcut: black also in the light theme, as the kit writes "Swipe up" in white; follow the theme once it does not.
        greeting->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
    }
    // Its glass has nothing to show over a plain background: the word is dark over white, and white over black.
    const bool dark = !isComputer || app->traitCollection().userInterfaceStyle == UserInterfaceStyle::Dark;
    const float light = dark ? 2.1f : 0.2f;
    lightmorph::ColorMatrix matrix;
    matrix.m11 = matrix.m22 = matrix.m33 = light;
    const auto ink = std::make_shared<lightmorph::ColorMatrixFilter>();
    ink->setColorMatrix(matrix);
    greeting->handwritingView()->layer()->setFilters({ink});
    app->present(account, false, [account, greeting](bool) { account->present(greeting, false); });
}

void chooseArtists() {
    const auto under = shell().front();
    presentArtists(under, [under] { fadeAway(under, {}); });
}

} // namespace music
