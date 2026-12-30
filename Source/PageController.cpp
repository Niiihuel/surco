#include "PageController.h"
#include "Actions.h"
#include "App.h"
#include "MovingLabel.h"
#include "Settings.h"
#include "Updates.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Menus/Action/Action.h"
#include "Morphglass/Menus/ContextMenuConfiguration/ContextMenuConfiguration.h"
#include "Morphglass/Menus/DeferredMenuElement/DeferredMenuElement.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/CollectionViewListCell/CollectionViewListCell.h"
#include "Morphglass/Views/NavigationBar/NavigationBar.h"
#include "Morphglass/Views/NavigationItem/NavigationItem.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "Morphglass/Views/SearchBar/SearchBar.h"
#include "Words.h"
#include <algorithm>
#include <ranges>
#include <cmath>

using namespace morphglass;

namespace music {
bool hasHeader(const std::string &address) {
    return address == "liked" || address.starts_with("radio:") || isLocal(address) ||
           (isCatalog(address) && address.find(":page:") == std::string::npos);
}

namespace {
constexpr double margin = 20;
// Of an album on a television, in its points: the side of its picture, and how far from the top it is.
constexpr double leadSide = 480;
constexpr double leadTop = 170;
// How far under the end of a picture from side to side its buttons go.
constexpr double wholeBelow = 36;
// How a picture melts that has the color of the page at its sides.
constexpr Artwork::Edge besideColor{64, 64, 70};
// The results of a search that has no words yet.
constexpr const char *searches = "searches";
constexpr const char *searchesTitle = "Recently Searched";
constexpr const char *playlists = "library:playlists";
constexpr const char *card = "card";
// How long the field rests before it searches.
constexpr double typingDelay = 0.3;

bool needsAccount(const std::string &address) {
    // Favorites can include imported recordings without an account.
    return address.starts_with("library") || address == "recent";
}

bool contains(std::string text, std::string words) {
    for (auto *each : {&text, &words}) {
        std::ranges::transform(*each, each->begin(), [](unsigned char letter) { return std::tolower(letter); });
    }
    return text.find(words) != std::string::npos;
}

// Whose the results are, after the words of a search.
constexpr const char *byArtist = " artist:\"";

std::string wordsOf(const std::string &search) {
    const auto begin = search.find(':') + 1;
    return search.substr(begin, search.rfind(byArtist) - begin);
}

// One of the kinds of what was found, and not the best of all of them nor what else could be searched.
bool isKind(const Section &section) {
    return section.look != Look::Mixed && section.look != Look::Queries;
}

// What it is, before whose it is.
Item withKind(Item item) {
    item.subtitle = kindName(item.kind) + (item.subtitle.empty() ? "" : " · " + item.subtitle);
    return item;
}

std::shared_ptr<BarButtonItem> accountItem() {
    // On a phone it is all in the settings.
    auto item = std::make_shared<BarButtonItem>(tr("Account"), isOnDesktop() ? std::function<void()>() : [] { shell().settings(); });
    item->setSharesBackground(false);
    // Whoever signed in, or somebody.
    const auto look = [weak = std::weak_ptr(item), shown = std::make_shared<std::optional<std::string>>()] {
        const auto &avatar = Engine::shared().state().avatar;
        const auto item = weak.lock();
        if (!item || *shown == avatar) {
            return;
        }
        *shown = avatar;
        item->setImage(symbol("person.crop.circle.fill", 22)->withTintColor(accentColor()));
        if (!avatar.empty()) {
            Engine::shared().picture(smallCover(avatar), [weak, shown, avatar](const std::shared_ptr<const Image> &image) {
                const auto item = weak.lock();
                if (item && image && *shown == avatar) {
                    item->setImage(round(*image, 32));
                }
            });
        }
    };
    look();
    Engine::shared().observe(item, look);
    if (isOnDesktop()) {
        // As it is when it opens.
        item->setMenu(Menu::create({DeferredMenuElement::createUncached([](const auto &show) {
            const bool in = Engine::shared().state().library;
            std::vector<std::shared_ptr<MenuElement>> app{
                Action::create(tr("Settings…"), symbol("gearshape"), {}, [](Action &) { shell().settings(); })
            };
            if (canUpdate()) {
                app.push_back(Action::create(updateTitle(), symbol("arrow.clockwise"), {}, [](Action &) { showUpdate(); }));
            }
            std::vector<std::shared_ptr<MenuElement>> groups{
                Menu::create({}, nullptr, {}, MenuOptions::DisplayInline, std::move(app))
            };
            auto account = Action::create(in ? tr("Sign Out") : tr("Sign In…"), symbol("person.crop.circle"), {}, [in](Action &) {
                in ? Engine::shared().perform(MusicActionSignOut) : Engine::shared().signIn();
            });
            groups.push_back(Menu::create({}, nullptr, {}, MenuOptions::DisplayInline, {std::move(account)}));
            show(std::move(groups));
        })}));
    }
    return item;
}

// Over the whole field of a television, so that a remote gets to it from any letter and any tab. Only its picture shows,
// where the magnifying glass was.
class VoiceControl final : public Control {
    public:
    void configure() {
        setAccessibilityLabel(tr("Search by Voice"));
        setAccessibilityTraits(AccessibilityTraits::Button);
        picture_ = std::make_shared<ImageView>(symbol("mic.fill", 44));
        picture_->setContentGravity(lightmorph::ContentGravity::Center);
        picture_->setTintColor(Color::label());
        place_ = std::make_shared<View>();
        place_->setUserInteractionEnabled(false);
        place_->addSubview(picture_);
        addSubview(place_);
    }
    // Only the picture comes closer, on a white plate.
    std::optional<FocusEffect> focusEffect() const override {
        return FocusEffect{place_->bounds(), place_->bounds().size.height / 2, place_};
    }
    void focusDidChange(bool focused) override {
        Control::focusDidChange(focused);
        picture_->setTintColor(focused ? Color::black() : Color::label());
    }

    protected:
    void layoutSubviews() override {
        Control::layoutSubviews();
        const double side = bounds().size.height;
        place_->setBounds({0, 0, side, side});
        place_->setCenter({47, side / 2});
        picture_->setFrame({0, 0, side, side});
    }

    private:
    std::shared_ptr<View> place_;
    std::shared_ptr<ImageView> picture_;
};

// In the bar of a television.
class PlateButton final : public Button {
    public:
    lightmorph::Size sizeThatFits(lightmorph::Size size) const override {
        return {Button::sizeThatFits(size).width, 60};
    }
};

// The buttons of a page on a television, in one glass as the other systems have them: the bar would give one to each.
class BarButtons final : public View {
    public:
    // The first of the items is the one at the end, as in the bar.
    static std::shared_ptr<BarButtons> create(const std::vector<std::shared_ptr<BarButtonItem>> &items) {
        auto view = std::make_shared<BarButtons>();
        for (const auto &item : items | std::views::reverse) {
            const auto button = std::make_shared<PlateButton>();
            ButtonConfiguration configuration;
            configuration.foregroundColor = Color::label();
            configuration.image = item->image()->withConfiguration(ImageSymbolConfiguration::withPointSize(26, ImageSymbolWeight::Medium));
            configuration.contentInsets = {};
            configuration.cornerRadius = ButtonConfiguration::capsule;
            button->setConfiguration(configuration);
            button->setAccessibilityLabel(item->title());
            if (item->menu()) {
                button->setMenu(item->menu());
                button->setShowsMenuAsPrimaryAction(true);
            } else {
                button->addAction([item](const std::shared_ptr<Control> &) { item->performAction(); }, ControlEvent::PrimaryActionTriggered);
            }
            view->addSubview(button);
            view->buttons_.push_back(button);
        }
        return view;
    }

    lightmorph::Size sizeThatFits(lightmorph::Size) const override {
        return {width * double(buttons_.size()) + 2 * edge, height};
    }

    protected:
    void layoutSubviews() override {
        View::layoutSubviews();
        const double top = (bounds().size.height - height) / 2;
        for (size_t i = 0; i < buttons_.size(); ++i) {
            buttons_[i]->setFrame({edge + width * double(i), top, width, height});
        }
    }

    private:
    static constexpr double width = 84;
    static constexpr double height = 60;
    // The plate of what is focused does not touch the end of the glass.
    static constexpr double edge = 5;
    std::vector<std::shared_ptr<Button>> buttons_;
};

} // namespace

std::shared_ptr<BarButtonItem> sidebarItem(const Tab &tab) {
    const auto button = std::make_shared<PlateButton>();
    ButtonConfiguration configuration;
    configuration.title = tab.title();
    configuration.titleFont = Font::systemFont(29, FontWeight::Semibold);
    configuration.foregroundColor = Color::label();
    configuration.image = tab.image()->withConfiguration(ImageSymbolConfiguration::withPointSize(26, ImageSymbolWeight::Medium));
    configuration.imagePadding = 14;
    configuration.contentInsets = {0, 24, 0, 26};
    configuration.cornerRadius = ButtonConfiguration::capsule;
    button->setConfiguration(configuration);
    button->setAccessibilityLabel(tr("Sections"));
    button->addAction([](const std::shared_ptr<Control> &) { shell().sidebar(); }, ControlEvent::PrimaryActionTriggered);
    auto item = std::make_shared<BarButtonItem>(tab.title());
    item->setCustomView(button);
    item->setSharesBackground(false);
    return item;
}

namespace {
class PlayingButton final : public Button {
    public:
    lightmorph::Size sizeThatFits(lightmorph::Size size) const override {
        return {std::min(420.0, Button::sizeThatFits(size).width), 60};
    }

    // Only its picture, where other buttons leave it no room.
    void setSmall(bool small) {
        if (std::exchange(small_, small) != small) {
            shown_.clear();
            update();
        }
    }

    void update() {
        const auto &state = Engine::shared().state();
        if (shown_ == state.address) {
            return;
        }
        shown_ = state.address;
        setAccessibilityLabel(state.heading());
        ButtonConfiguration configuration;
        configuration.title = small_ ? "" : state.heading();
        configuration.titleFont = Font::systemFont(26, FontWeight::Medium);
        configuration.foregroundColor = Color::label();
        configuration.image = symbol("music.note", 26);
        configuration.imagePadding = 12;
        configuration.contentInsets = {0, 12, 0, small_ ? 12.0 : 20.0};
        configuration.cornerRadius = ButtonConfiguration::capsule;
        setConfiguration(configuration);
        const auto weak = std::weak_ptr(std::static_pointer_cast<PlayingButton>(shared_from_this()));
        Engine::shared().picture(smallCover(state.cover), [weak, address = state.address](const auto &image) {
            if (const auto button = weak.lock(); button && image && button->shown_ == address) {
                auto configuration = *button->configuration();
                configuration.image = round(*image, 44);
                button->setConfiguration(configuration);
            }
        });
    }

    protected:
    void layoutSubviews() override {
        Button::layoutSubviews();
        const auto title = titleLabel();
        if (!name_) {
            name_ = MovingLabel::create(Font::systemFont(26, FontWeight::Medium));
            title->superview()->addSubview(name_);
        }
        // In its place, and with the color that the focus gives it.
        title->setHidden(true);
        name_->setFrame(title->frame());
        name_->setTextColor(title->textColor());
        name_->setText(title->text());
    }

    private:
    std::string shown_;
    bool small_ = false;
    std::shared_ptr<MovingLabel> name_;
};

} // namespace

std::shared_ptr<BarButtonItem> playingItem() {
    auto button = std::make_shared<PlayingButton>();
    button->addAction([](const std::shared_ptr<Control> &) { shell().player(); }, ControlEvent::PrimaryActionTriggered);
    button->update();
    Engine::shared().observe(button, [weak = std::weak_ptr(button)] {
        if (const auto button = weak.lock()) {
            button->update();
        }
    });
    auto item = std::make_shared<BarButtonItem>(tr("Playing"));
    item->setCustomView(std::move(button));
    item->setSharesBackground(false);
    return item;
}

std::shared_ptr<PageController>
PageController::create(std::string address, std::string title, std::vector<Item> links) {
    auto controller = std::make_shared<PageController>();
    controller->address_ = std::move(address);
    controller->links_ = std::move(links);
    controller->setTitle(std::move(title));
    return controller;
}

std::shared_ptr<PageController> PageController::create(Section section) {
    auto controller = create({}, std::exchange(section.title, {}));
    // Songs have more to say than their pictures.
    const bool songs = std::ranges::all_of(section.items, &Item::isSong);
    section.look = songs ? Look::Songs : Look::Grid;
    controller->page_.sections = {std::move(section)};
    controller->loaded_ = true;
    return controller;
}

std::shared_ptr<PageController> PageController::createSearch() {
    auto controller = create("browse", tr("Search"));
    controller->results_ = create(searches, {});
    controller->results_->finds_ = true;
    // There the letters are never away, and nothing else says that it is all written.
    controller->results_->submitted_ = isOnTelevision();
    return controller;
}

std::shared_ptr<PageController> PageController::createPicker(std::string address, std::string title, Chosen chosen) {
    auto controller = create(address, std::move(title));
    controller->base_ = std::move(address);
    controller->chosen_ = std::move(chosen);
    return controller;
}

std::shared_ptr<ViewController> makeNavigation(const std::shared_ptr<ViewController> &page) {
    auto navigation = std::make_shared<NavigationController>();
    navigation->navigationBar()->setPrefersLargeTitles(true);
    navigation->pushViewController(page, false);
    return navigation;
}

std::shared_ptr<PageController> PageController::self() {
    return std::static_pointer_cast<PageController>(shared_from_this());
}

bool PageController::isCompact() const {
    return traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular;
}

bool PageController::isLow() const {
    const auto size = collection_->bounds().size;
    return size.height < 560 && size.width > size.height;
}

void PageController::viewDidLoad() {
    ViewController::viewDidLoad();
    view()->setBackgroundColor(Color::systemBackground());
    const auto weak = std::weak_ptr(self());
    CollectionViewCompositionalLayoutConfiguration configuration;
    // What a search finds is only one list.
    configuration.interSectionSpacing = finds_ ? 0 : 24;
    const auto layout = std::make_shared<CollectionViewCompositionalLayout>(
        [weak](size_t index, const CollectionLayoutEnvironment &environment) {
            return weak.lock()->layout(index, environment);
        },
        configuration
    );
    layout->registerDecorationViewClass<Card>(card);
    collection_ = std::make_shared<CollectionView>(layout);
    // What fades under the bar takes this color, for the title there to be read over covers.
    collection_->setBackgroundColor(hasHeader(address_) || address_ == "queue" ? Color::clear() : Color::systemBackground());
    collection_->setAlwaysBounceVertical(true);
    // What goes under the bar fades, without a line.
    collection_->topEdgeEffect().setStyle(ScrollEdgeEffectStyle::Soft);
    collection_->registerCellClass<CoverCell>("cover");
    collection_->registerCellClass<FeatureCell>("feature");
    collection_->registerCellClass<CategoryCell>("category");
    collection_->registerCellClass<QueryCell>("query");
    collection_->registerCellClass<SongCell>(tr("song"));
    collection_->registerCellClass<HeaderCell>("header");
    collection_->registerCellClass<AddCell>("add");
    collection_->registerCellClass<CollectionViewListCell>("link");
    collection_->registerSupplementaryViewClass<SectionHeader>(CollectionElementKindSectionHeader, "title");
    collection_->registerSupplementaryViewClass<SectionFooter>(CollectionElementKindSectionFooter, "footer");
    collection_->setDataSource(self());
    collection_->setDelegate(self());
    collection_->setDragDelegate(self());
    if (hasHeader(address_)) {
        if (isOnTelevision() && !isArtist() && address_ != "liked") {
            backdrop_ = Backdrop::create();
            backdrop_->setAlpha(0.45);
            view()->addSubview(backdrop_);
            cover_ = makeCover(12);
            view()->addSubview(cover_);
            lead_ = std::make_shared<HeaderCell>();
            // A column of its own: up and down from its buttons are not the songs, which are at their side.
            TraitCollection column;
            column.splitViewControllerContext = SplitViewControllerContext::Primary;
            lead_->setTraitOverrides(column);
            view()->addSubview(lead_);
        }
        artwork_ = Artwork::create();
        artwork_->setKeepsColor(true);
        artwork_->setShadesHandler([weak](const Shades &shades) {
            const auto controller = weak.lock();
            if (!controller || !controller->hasPicture()) {
                return;
            }
            controller->shades_ = shades;
            controller->view()->setBackgroundColor(shades.back);
            if (const auto cell = controller->header()) {
                cell->setShades(shades);
            }
            if (controller->portrait_) {
                controller->portrait_->setPicture(controller->artwork_->image(), shades.back);
                controller->name_->setTextColor(shades.front);
            }
        });
        coverName_ = std::make_shared<CoverName>();
        (lead_ ? std::static_pointer_cast<View>(cover_) : artwork_)->addSubview(coverName_);
        view()->addSubview(artwork_);
        updatePicture();
    }
    view()->addSubview(collection_);
    if (isArtist() && !isOnTelevision()) {
        portrait_ = Portrait::create();
        name_ = makeLabel(22, FontWeight::Bold);
        name_->setTextAlignment(TextAlignment::Center);
        name_->setUserInteractionEnabled(false);
        view()->addSubview(portrait_);
        view()->addSubview(name_);
    }
    setContentScrollView(collection_, ScreenEdge::Top | ScreenEdge::Bottom);
    if (finds_) {
        collection_->setKeyboardDismissMode(ScrollViewKeyboardDismissMode::OnDrag);
        kinds_ = KindBar::create(collection_, [weak](size_t place) {
            const auto controller = weak.lock();
            if (!controller) {
                return;
            }
            const auto &sections = controller->page_.sections;
            const auto kind = std::ranges::find_if(sections, [&](const Section &section) {
                return isKind(section) && place-- == 1;
            });
            controller->kind_ = kind == sections.end() ? std::string() : kind->title;
            controller->rebuild();
            controller->collection_->setContentOffset({0, -controller->collection_->adjustedContentInset().top_}, false);
        });
        kinds_->setHidden(true);
        view()->addSubview(kinds_);
    }

    if (results_) {
        const auto search = SearchController::create(results_);
        search->searchBar()->setPlaceholder(tr("Artists, Songs, and More"));
        search->searchBar()->setScopeButtonTitles({Engine::shared().state().service, tr("Your Library")});
        search->setSearchResultsUpdater(self());
        search->setDelegate(self());
        // The words do not go up beside the tabs, which would cover the long ones.
        search->setHidesNavigationBarDuringPresentation(!isOnTelevision());
        if (!isOnTelevision()) {
            const auto &field = search->searchBar()->searchTextField();
            // Also once it was asked for.
            field->setClearButtonMode(TextFieldViewMode::Always);
            field->addAction([weak](const std::shared_ptr<Control> &) {
                if (const auto controller = weak.lock()) {
                    controller->submit();
                }
            }, ControlEvent::EditingDidEndOnExit);
            field->addAction([weak](const std::shared_ptr<Control> &) {
                if (const auto controller = weak.lock()) {
                    controller->setSubmitted(false);
                }
            }, ControlEvent::EditingDidBegin);
            if (Engine::shared().canListen()) {
                const auto voice = std::make_shared<Button>(ButtonType::System);
                ButtonConfiguration configuration;
                configuration.image = symbol("mic", 17);
                configuration.foregroundColor = Color::label();
                configuration.contentInsets = {0, 10, 0, 14};
                voice->setConfiguration(std::move(configuration));
                voice->addAction([weak](const std::shared_ptr<Control> &) {
                    Engine::shared().listen([weak](const std::string &heard) {
                        if (const auto controller = weak.lock(); controller && !heard.empty()) {
                            controller->submit(heard);
                        }
                    });
                }, ControlEvent::PrimaryActionTriggered);
                field->setRightView(voice);
            }
            where_ = makeLabel(17, FontWeight::Regular, Color::secondaryLabel());
            where_->setUserInteractionEnabled(false);
            where_->setHidden(true);
            field->addSubview(where_);
        }
        navigationItem()->setSearchController(search);
        navigationItem()->setHidesSearchBarWhenScrolling(false);
        results_->setOpener([weak](const Item &item) {
            if (const auto controller = weak.lock()) {
                item.address.empty() ? controller->submit(item.name) : controller->open(item);
            }
        });
    }
    if (chosen_) {
        const auto search = SearchController::create();
        search->searchBar()->setPlaceholder(address_ == playlists ? tr("Find in Playlists") : tr("Artists, Songs, and More"));
        search->setSearchResultsUpdater(self());
        navigationItem()->setSearchController(search);
        navigationItem()->setHidesSearchBarWhenScrolling(false);
        navigationItem()->setPreferredSearchBarPlacement(SearchBarPlacement::Stacked);
    }
    makeFinder();
    if (hasHeader(address_) && address_ != "liked") {
        // The name is below the picture, or over it.
        navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Never);
        navigationItem()->setTitle({});
    }
    library_ = Engine::shared().state().library;
    canDownload_ = Engine::shared().state().canDownload;
    service_ = Engine::shared().state().service;
    own_ = Engine::shared().isOwn(address_);
    change_ = Engine::shared().change().count;
    found_ = Engine::shared().searches();
    Engine::shared().observe(self(), [weak] {
        if (const auto controller = weak.lock()) {
            controller->stateChanged();
        }
    });
    if (loaded_) {
        rebuild();
    } else {
        load();
    }
}

void PageController::placeTabs(bool animated) {
    const auto tabs = tabBarController();
    const auto navigation = navigationController();
    if (tabs && navigation && tabs->selectedViewController() == navigation && navigation->topViewController().get() == this) {
        tabs->setTabBarHidden(
            isOnTelevision() || (navigation->viewControllers().size() > 1 &&
                                 traitCollection().verticalSizeClass == UserInterfaceSizeClass::Compact),
            animated
        );
    }
}

void PageController::viewDidAppear(bool animated) {
    ViewController::viewDidAppear(animated);
    holdBack(finder_ && finder_->isActive());
    const auto cell = isOnTelevision() ? header() : nullptr;
    if (cell && cell->title()) {
        // shortcut: the kit draws the button that gets the remote while its page comes in as if it had not; remove this
        // once the kit draws it again by itself.
        cell->updateButtons();
    }
    appeared_ = true;
    updateFilm();
}

void PageController::viewWillDisappear(bool animated) {
    ViewController::viewWillDisappear(animated);
    holdBack(false);
    appeared_ = false;
    updateFilm();
}

void PageController::viewWillAppear(bool animated) {
    ViewController::viewWillAppear(animated);
    resumeSearch();
    placeTabs(animated);
    const auto navigation = navigationController();
    updates_ = hasUpdate();
    std::vector<std::shared_ptr<BarButtonItem>> items;
    if (!chosen_ && navigation && navigation->viewControllers().front() == shared_from_this()) {
        // Its name in the row of the account.
        navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Inline);
        const auto tabs = isOnTelevision() ? tabBarController() : nullptr;
        if (tabs && tabs->selectedTab()) {
            // The sidebar has the account.
            navigationItem()->setTitle({});
            navigationItem()->setLeftBarButtonItem(sidebarItem(*tabs->selectedTab()));
        } else {
            items.push_back(accountItem());
        }
        if (updates_) {
            // As a Mac does it: a button that waits, and nothing that gets in the way.
            items.push_back(std::make_shared<BarButtonItem>(tr("Update"), showUpdate));
        }
    }
    // Its name would have to be written with the letters of the system.
    if (!chosen_ && address_ == playlists && library_ && !isOnTelevision()) {
        items.push_back(std::make_shared<BarButtonItem>(tr("New Playlist"), [] { makePlaylist(); }));
        items.back()->setImage(symbol("plus", 18));
    }
    if (!chosen_ && address_ == "local" && !isOnTelevision() &&
        (Engine::shared().canPickLocalFiles() || Engine::shared().canPickLocalFolder())) {
        auto add = std::make_shared<BarButtonItem>(tr("Import Music"));
        add->setImage(symbol("plus", 18));
        std::vector<std::shared_ptr<MenuElement>> actions;
        if (Engine::shared().canPickLocalFiles()) {
            actions.push_back(Action::create(tr("Import Files…"), symbol("music.note"), {}, [](Action &) {
                Engine::shared().pickLocalFiles();
            }));
        }
        if (Engine::shared().canPickLocalFolder()) {
            actions.push_back(Action::create(tr("Add Folder…"), symbol("folder"), {}, [](Action &) {
                Engine::shared().pickLocalFolder();
            }));
        }
        actions.push_back(Action::create(tr("Rescan Library"), symbol("arrow.clockwise"), {}, [](Action &) {
            rescanLocal();
        }));
        add->setMenu(Menu::create(std::move(actions)));
        items.push_back(std::move(add));
    }
    if (!chosen_ && address_ == "downloads") {
        auto more = std::make_shared<BarButtonItem>(tr("More"));
        more->setImage(symbol("ellipsis", 18));
        auto remove = Action::create(tr("Remove All Downloads"), symbol("trash"), {}, [](Action &) {
            Item all;
            all.address = "downloads";
            removeDownload(all);
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        more->setMenu(Menu::create({std::move(remove)}));
        items.push_back(std::move(more));
    }
    if (!items.empty() || isOnTelevision()) {
        setItems(std::move(items));
    }
    updateItems();
}

void PageController::setItems(std::vector<std::shared_ptr<BarButtonItem>> items, bool animated) {
    if (isOnTelevision() && !Engine::shared().state().address.empty()) {
        if (!playing_) {
            playing_ = playingItem();
        }
        std::static_pointer_cast<PlayingButton>(playing_->customView())->setSmall(items.size() > 1);
        items.push_back(playing_);
    }
    if (isOnTelevision()) {
        // What has words, or a view of its own, stays apart.
        std::vector<std::shared_ptr<BarButtonItem>> together;
        std::ranges::copy_if(items, std::back_inserter(together), [](const auto &item) { return item->image() && !item->customView(); });
        if (together.size() > 1) {
            std::erase_if(items, [&](const auto &item) { return std::ranges::find(together, item) != together.end(); });
            auto item = std::make_shared<BarButtonItem>(tr("More"));
            item->setCustomView(BarButtons::create(together));
            items.insert(items.begin(), std::move(item));
        }
    }
    navigationItem()->setRightBarButtonItems(std::move(items), animated);
}

// Where a remote begins: what the page is for, instead of its bar or the name of a section.
std::shared_ptr<View> PageController::firstToFocus() {
    if (!collection_ || !loaded_) {
        return nullptr;
    }
    if (leads() && !lead_->play()->isHidden()) {
        return lead_->play();
    }
    collection_->layoutIfNeeded();
    for (size_t section = 0; section < sections_.size(); ++section) {
        const auto cell = collection_->cellForItemAtIndexPath({.section = section, .item = 0});
        const auto header = std::dynamic_pointer_cast<HeaderCell>(cell);
        if (header && !header->play()->isHidden()) {
            return header->play();
        }
        if (cell && !header) {
            return cell;
        }
    }
    return nullptr;
}

// Only the first time: after that it is where it was. A search begins at its letters.
std::shared_ptr<View> PageController::preferredFocusedView() {
    const auto first = focused_ ? nullptr : results_ ? navigationItem()->searchController()->searchBar() : firstToFocus();
    focused_ = focused_ || first;
    return first;
}

// When the page comes after its bar, unless the remote already went somewhere else.
void PageController::focusFirst() {
    const auto window = view()->window();
    const auto navigation = navigationController();
    if (!isOnTelevision() || results_ || !window || !navigation || navigation->topViewController().get() != this) {
        return;
    }
    if (const auto now = window->focusSystem().focusedView(); now && !now->isDescendantOfView(navigation->view())) {
        return;
    }
    if (const auto first = firstToFocus()) {
        window->focusSystem().focus(first);
    }
}

void PageController::updateItems(bool animated) {
    if (results_) {
        navigationItem()->setPreferredSearchBarPlacement(
            isCompact() ? SearchBarPlacement::Stacked : SearchBarPlacement::Automatic
        );
        // The categories stay until there is something in place of them.
        navigationItem()->searchController()->setShowsSearchResultsController(isCompact() && !found_.empty());
        makeVoice();
    }
    if (!hasHeader(address_) || (page_.sections.empty() && !(own_ && loaded_))) {
        return;
    }
    auto more = std::make_shared<BarButtonItem>(tr("More"));
    more->setImage(symbol("ellipsis", 18));
    more->setMenu(pageMenu(subject(), view(), more));
    std::vector items{more};
    if (finder_ && traitCollection().userInterfaceIdiom != UserInterfaceIdiom::Phone && !navigationItem()->searchController()) {
        items.push_back(std::make_shared<BarButtonItem>(tr("Find"), [weak = std::weak_ptr(self())] {
            if (const auto controller = weak.lock()) {
                controller->showFinder();
            }
        }));
        items.back()->setImage(symbol("line.3.horizontal.decrease", 18));
    }
    if (const auto item = subject(); canDownload(item)) {
        items.push_back(std::make_shared<BarButtonItem>(tr("Download"), [item] { download(item); }));
        items.back()->setImage(symbol("arrow.down.circle", 18));
    }
    // There is nobody to send it to from a television.
    if (!linkOf(address_).empty() && !isOnTelevision()) {
        auto send = std::make_shared<BarButtonItem>(tr("Share"));
        send->setPrimaryAction(Action::create(tr("Share"), [weak = std::weak_ptr(self()), button = std::weak_ptr(send)](Action &) {
            const auto controller = weak.lock();
            const auto item = button.lock();
            if (controller && item) {
                share(controller->subject(), item->view() ? item->view() : controller->view());
            }
        }));
        send->setImage(symbol("square.and.arrow.up", 18));
        items.push_back(std::move(send));
    }
    if (playsFromBar() && !page_.sections.empty()) {
        // From the right: the shuffle is before the play, as in a header.
        for (const bool shuffled : {false, true}) {
            items.push_back(std::make_shared<BarButtonItem>(shuffled ? tr("Shuffle") : tr("Play"), [address = address_, shuffled] {
                Engine::shared().play(address, {}, shuffled);
                shell().player();
            }));
            items.back()->setImage(symbol(shuffled ? "shuffle" : "play.fill", 18));
        }
    }
    setItems(std::move(items), animated);
}

Item PageController::subject() const {
    Item item;
    item.address = address_;
    item.name = page_.title.empty() ? std::string(title()) : page_.title;
    item.subtitle = page_.subtitle;
    item.cover = page_.cover;
    item.offline = std::ranges::any_of(page_.sections, [](const auto &section) {
        return std::ranges::any_of(section.items, [](const Item &row) { return row.offline; });
    });
    item.hasLocalSongs = item.offline || (address_ == "liked" && std::ranges::any_of(page_.sections, [](const auto &section) {
        return std::ranges::any_of(section.items, [](const Item &row) { return row.isSong() && isLocal(row.address); });
    }));
    if (isLocal(address_)) {
        item.externalFile = (address_.starts_with("local:playlist:") && !page_.saved) ||
                            std::ranges::any_of(page_.sections, [](const auto &section) {
                                return std::ranges::any_of(section.items, &Item::externalFile);
                            });
    }
    const auto is = [&](const char *kind) { return address_.find(kind) != std::string::npos; };
    item.kind = is(":artist:")     ? MusicKindArtist
                : is(":playlist:") ? MusicKindPlaylist
                                   : MusicKindAlbum;
    return item;
}

bool PageController::playsFromBar() const {
    return isOnTelevision() && hasHeader(address_) && page_.cover.empty() && page_.title.empty();
}

bool PageController::hasPicture() const {
    return hasHeader(address_) && !page_.cover.empty();
}

void PageController::updatePicture() {
    artwork_->setHidden(!hasPicture());
    collection_->setBackgroundColor(hasPicture() ? Color::clear() : Color::systemBackground());
    placeArtwork();
    if (leads()) {
        artwork_->setHidden(true);
        cover_->setHidden(!hasPicture());
        cover_->setURL(largeCover(page_.cover));
        backdrop_->setURL(page_.cover);
    }
    if (hasPicture()) {
        artwork_->setURL(page_.cover);
        coverName_->show({.address = address_, .name = page_.title, .cover = page_.cover});
    } else {
        view()->setBackgroundColor(Color::systemBackground());
    }
}

PageController::Hero PageController::hero() const {
    const auto safe = collection_->safeAreaInsets();
    const double width = collection_->bounds().size.width - safe.left - safe.right;
    const auto page = collection_->bounds().size;
    const bool low = isLow();
    // The buttons show in a low window too.
    const double most = low ? std::max(210.0, page.height * 0.5) : std::max(280.0, page.height * 0.58);
    // From the sidebar, if there is one, with its mirror image under it. What the camera of a phone on its side takes
    // is of the picture too.
    const auto window = collection_->window();
    const double left = safe.left > (window ? window->safeAreaInsets().left : 0) + 1 ? safe.left : 0;
    if (isArtist() && (width >= 720 || low || !isCompact())) {
        // A bit more than all of it, for no side to melt. A face is above the middle.
        const double side = collection_->superview()->bounds().size.width - left + 1;
        const double whole = std::max(low ? 240.0 : 280.0, page.height * (low ? 0.6 : 0.655)) - wholeBelow;
        const double end = std::min({std::max(460.0, side * 0.42), whole, side});
        // The name is over it, and has to be read. All of the color is there where it ends, or its mirror image shows.
        return {left, side, end, 0, {0, std::max(150.0, end * 0.36), 0, (side - end) * 0.22}, true};
    }
    if (width >= 720 && !low && !isCompact() && !isOnTelevision()) {
        const double side = std::round(std::clamp(page.height * 0.34, 220.0, 320.0));
        return {0, side, side, HeaderCell::besideCover(side), {}, false, true};
    }
    // In the middle, with what it is about below it. A square is a bit narrow for a picture that is taller than it is
    // wide.
    const double end = std::min({width * 1.03, width < 720 ? 600.0 : 400.0, most});
    const double side = std::min(width * 1.1, end * 1.083);
    const Artwork::Edge edge = side < width ? besideColor : Artwork::Edge{};
    return {safe.left + (width - side) / 2, side, end, -1, edge};
}

std::shared_ptr<HeaderCell> PageController::header() const {
    return leads() ? lead_
                   : std::dynamic_pointer_cast<HeaderCell>(collection_->cellForItemAtIndexPath({.section = 0, .item = 0}));
}

void PageController::placeLead() {
    const auto size = view()->bounds().size;
    const double left = view()->safeAreaInsets().left;
    const double scale = pageScale();
    backdrop_->setFrame({0, 0, size.width, size.height});
    cover_->setFrame({left, leadTop, leadSide, leadSide});
    cover_->layoutIfNeeded();
    coverName_->setFrame({0, 0, leadSide, leadSide});
    artwork_->setMetrics(0, leadSide, leadSide, 1);
    artwork_->setFrame({0, 0, leadSide, leadSide});
    const double height = HeaderCell::heightFor(page_, leadSide / scale, -1, leadSide / scale + 12) * scale;
    lead_->setFrame({left, leadTop, leadSide, height});
}

void PageController::placeArtwork() {
    const double width = view()->bounds().size.width;
    if (!artwork_ || width <= 0) {
        return;
    }
    if (lead_) {
        // Never as below, also before the page is here: a frame cannot be set to what has a transform.
        if (leads()) {
            placeLead();
        }
        return;
    }
    auto place = hero();
    if (!hasPicture() && !place.framed) {
        place.beside = -1;
    }
    // Then it only gives its colors.
    artwork_->setHidden(!hasPicture() || place.framed);
    const double height = place.end + 110;
    const double moved = scrolled();
    const double scale = 1 + std::max(0.0, -moved) / place.end;
    artwork_->setMetrics(place.left, place.side, place.end, 1);
    artwork_->setEdge(place.edge);
    coverName_->setFrame({place.left, 0, place.side, place.side});
    artwork_->setBounds({0, 0, width, height});
    artwork_->setTransform(lightmorph::Transform3D::scale(scale, scale));
    artwork_->setCenter({width / 2, height * scale / 2 - std::max(0.0, moved)});
    // The sidebar came or went.
    if (std::exchange(beside_, place.beside) != place.beside) {
        if (const auto cell = header()) {
            cell->setBeside(beside_ / pageScale());
        }
        collection_->collectionViewLayout()->invalidateLayout();
    }
    placePortrait();
    updateFilm();
}

void PageController::updateFilm() {
    // shortcut: none on a television, whose pages are drawn slowly already; until its engine is faster.
    if (!isArtist() || !hasPicture() || isOnTelevision() || traitCollection().accessibilityReduceMotion) {
        return;
    }
    if (!Engine::shared().settings().showsVideos) {
        filmed_ = false;
        artwork_->setFilm({});
        return;
    }
    // As in the player.
    const auto size = view()->bounds().size;
    const bool upright = !isOnDesktop() && size.height > size.width;
    if (filmed_ && filmUpright_ != upright) {
        filmed_ = false;
        artwork_->setFilm({});
    }
    const bool seen = appeared_ && !Engine::shared().isPlayerShown();
    // It stops as soon as the picture leaves its place to become a circle, or while it is out of sight.
    const bool leaves = artwork_->alpha() < 1 || (portrait_ && !portrait_->isHidden());
    artwork_->setFilmPlays(seen && !leaves && scrolled() < hero().end);
    if (!seen || std::exchange(filmed_, true)) {
        return;
    }
    filmUpright_ = upright;
    const auto *film = upright ? "motion:" : "canvas:";
    Engine::shared().page(film + address_, [weak = std::weak_ptr(self()), upright](const Page &page) {
        // Not every artist has one.
        if (const auto controller = weak.lock(); controller && controller->filmed_ && controller->filmUpright_ == upright) {
            controller->artwork_->setFilm(page.detail, page.cover);
        }
    });
}

void PageController::placePortrait() {
    if (!portrait_) {
        return;
    }
    const auto cell = header();
    if (cell && cell->title()) {
        cell->layoutIfNeeded();
        if (const auto begin = cell->title()->convertPointToView({}, collection_)) {
            nameFrame_ = {begin->x, begin->y, cell->title()->bounds().size.width, cell->title()->bounds().size.height};
        }
    }
    const double moved = scrolled();
    const bool goes = hasPicture() && moved > 0 && nameFrame_.size.height > 0;
    if (goes && portrait_->isHidden() && shades_) {
        // Of a video, the picture where it stops.
        const auto [image, bars] = artwork_->still();
        portrait_->setPicture(image, shades_->back, bars);
    }
    portrait_->setHidden(!goes);
    name_->setHidden(!goes);
    artwork_->setAlpha(1);
    if (!goes) {
        if (cell && cell->title()) {
            cell->title()->setAlpha(1);
        }
        return;
    }
    const auto mix = [](double from, double to, double t) { return from + (to - from) * t; };
    const double width = view()->bounds().size.width;
    const auto safe = view()->window() ? view()->window()->safeAreaInsets() : EdgeInsets{};
    const double left = view()->safeAreaInsets().left;
    // Of the row of the buttons, and what they leave of it.
    const double row = safe.top + 22;
    const double from = left + 72;
    const double until = width - (isCompact() ? 124 : 172);

    // It goes into the camera, or into the edge of a phone that has it somewhere else. Where there is neither it is
    // gone before it is at the edge. One from side to side stays as it is.
    const bool stays = beside_ >= 0;
    std::optional<lightmorph::Rect> hole;
    if (!stays) {
        hole = shell().camera;
        if (hole && hole->size.width <= 0) {
            hole = lightmorph::Rect{-width, -60, 3 * width, 60};
        }
    }
    drops_ = hole.has_value();
    constexpr double circle = 100;
    constexpr double space = 14;
    constexpr double small = 28;
    const auto place = hero();
    const double middle = hole ? hole->origin.x + hole->size.width / 2 : (left + width) / 2;
    const double top = std::max(hole ? hole->origin.y + hole->size.height + 10 : 0, safe.top);
    const double name = nameFrame_.origin.y - collection_->contentOffset().y;
    const double half = nameFrame_.size.height / 2;
    const double rises = name + moved + half - row;
    rounds_ = std::max(1.0, stays ? rises * 0.6 : name + moved - space - circle - top);
    sinks_ = std::max(rounds_ + 1, rises);
    const double round = std::min(moved / rounds_, 1.0);
    const double shown = std::min(round / 0.12, 1.0);
    const double sinks = std::clamp((moved - rounds_) / (sinks_ - rounds_), 0.0, 1.0);

    // The name, in one line as the title of a page.
    const double size = stays ? 34 : 22;
    const double smaller = 17 / size;
    name_->setText(page_.title);
    name_->setFont(Font::systemFont(size, FontWeight::Bold));
    const auto natural = name_->sizeThatFits({10000, 100});
    const double most = (until - from) / smaller;
    const bool fits = natural.width <= most && nameFrame_.size.height < natural.height * 1.5;
    const double long_ = std::min(std::ceil(natural.width), most);
    const double wide = long_ * smaller;
    // After the button that goes back where it was at that side, and in the middle where it was there.
    const double title =
        stays ? from + wide / 2 : std::clamp((left + width) / 2, from + wide / 2, until - wide / 2);
    const double scale = mix(1, smaller, sinks);
    const double start = stays ? nameFrame_.origin.x + long_ / 2 : nameFrame_.origin.x + nameFrame_.size.width / 2;
    name_->setBounds({0, 0, long_, natural.height});
    name_->setTransform(lightmorph::Transform3D::scale(scale, scale));
    name_->setCenter({fits ? mix(start, title, sinks) : title, std::max(name + half, row)});
    // A name of two lines cannot become the title: one goes and the other comes.
    name_->setAlpha(fits ? 1 : std::clamp((sinks - 0.6) / 0.4, 0.0, 1.0));
    if (cell && cell->title()) {
        cell->title()->setAlpha(fits ? 0 : std::clamp((0.7 - sinks) / 0.4, 0.0, 1.0));
    }

    if (stays) {
        // The picture goes up with the page.
        portrait_->setHidden(true);
        return;
    }
    Portrait::Place now;
    if (sinks <= 0) {
        const double wide = mix(place.side, circle, round);
        const double above = top * round;
        const double high = std::max(1.0, name - space * round - above);
        now.frame = {mix(place.left + place.side / 2, middle, round) - wide / 2, above, wide, high};
        now.corner = std::min(wide, high) / 2 * (0.3 * round + 0.7 * std::pow(round, 5));
        now.melts = 1 - std::pow(round, 3);
    } else {
        // As small as the hole at the end, for it to be all inside.
        const double end = std::min(hole ? hole->size.height : circle, circle * 0.32);
        const double side = mix(circle, end, std::pow(sinks, 1.5));
        const double y = hole ? mix(top + circle / 2, hole->origin.y + hole->size.height - end / 2, sinks)
                              : name - space - side / 2;
        now.frame = {middle - side / 2, y - side / 2, side, side};
        now.corner = side / 2;
        now.sinks = sinks;
        now.hole = hole;
    }
    portrait_->place(now);
    // The one in place of the other, while they are the same.
    portrait_->setAlpha(hole ? shown : shown * std::clamp(1 - sinks / 0.6, 0.0, 1.0));
    artwork_->setAlpha(1 - shown);
    portrait_->setHidden(sinks >= 1);
}

std::function<void(const Item &)> PageController::opening() {
    return [weak = std::weak_ptr(self())](const Item &item) {
        if (const auto controller = weak.lock()) {
            controller->open(item);
        }
    };
}

void PageController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto size = view()->bounds().size;
    // On past the window for as much as the sidebar takes: what moves in when it goes is already there, and what moves
    // out when it comes still is. The safe area leaves it out.
    const double beyond = view()->safeAreaInsets().left;
    // Beside the picture of an album, if it has a place of its own.
    const double begin = leads() ? beyond + leadSide + 60 : 0;
    View::performWithoutAnimation([&] {
        collection_->setFrame({begin, 0, size.width + (leads() ? 0 : beyond) - begin, size.height});
    });
    placeArtwork();
    placeMessage();
    placeKinds();
    placeWhere();
    if (voice_) {
        // As the kit's field, which may get its place after this, but not under what plays.
        voice_->setFrame({0, 0, size.width - beyond - view()->safeAreaInsets().right - 384, 70});
    }
}

// On a television the letters under the field write in it, and pressing it would bring the system's keyboard over them.
void PageController::makeVoice() {
    if (voice_ || !isOnTelevision()) {
        return;
    }
    const auto bar = navigationItem()->searchController()->searchBar();
    bar->searchTextField()->setUserInteractionEnabled(false);
    if (!Engine::shared().canListen()) {
        return;
    }
    if (const auto &glass = bar->searchTextField()->leftView()) {
        glass->setAlpha(0);
    }
    const auto voice = std::make_shared<VoiceControl>();
    voice->configure();
    voice_ = voice;
    voice_->addAction([weak = std::weak_ptr(bar)](const std::shared_ptr<Control> &) {
        Engine::shared().listen([weak](const std::string &heard) {
            if (const auto bar = weak.lock()) {
                bar->setText(heard);
                bar->searchTextField()->sendActionsForControlEvents(ControlEvent::EditingChanged);
            }
        });
    }, ControlEvent::TouchUpInside);
    bar->addSubview(voice_);
}

void PageController::submit() {
    const auto search = navigationItem()->searchController();
    if (search->searchBar()->text().empty()) {
        return;
    }
    setSubmitted(true);
    search->searchBar()->searchTextField()->resignFirstResponder();
    updateSearchResults(*search);
}

void PageController::submit(const std::string &words) {
    const auto search = navigationItem()->searchController();
    search->searchBar()->setText(words);
    search->setActive(true, false);
    submit();
}

void PageController::resumeSearch() {
    if (!paused_) {
        return;
    }
    const auto search = navigationItem()->searchController();
    const auto &bar = search->searchBar();
    bar->setText(paused_->words);
    bar->setSelectedScopeButtonIndex(paused_->scope);
    search->setActive(true, false);
    bar->searchTextField()->resignFirstResponder();
    bar->setShowsScopeBar(!paused_->submitted);
    paused_.reset();
    placeWhere();
    if (results_->address_ == searches) {
        // It has one more.
        results_->load();
    }
}

void PageController::setSubmitted(bool submitted) {
    if (!where_ || paused_ || std::exchange(results_->submitted_, submitted) == submitted) {
        return;
    }
    const auto search = navigationItem()->searchController();
    // The kinds take the place of the scopes.
    search->searchBar()->setShowsScopeBar(!submitted && search->isActive());
    results_->kind_.clear();
    results_->rebuild();
    const auto &list = results_->collection_;
    list->setContentOffset({0, -list->adjustedContentInset().top_}, false);
    placeWhere();
}

void PageController::placeWhere() {
    if (!where_) {
        return;
    }
    const auto search = navigationItem()->searchController();
    const auto &bar = search->searchBar();
    const auto &field = bar->searchTextField();
    // The tabs give their room to what is seen, which is another list while something is searched.
    const bool shows = search->isActive() && results_->collection_ && !results_->view()->isHidden();
    if (const auto &list = shows ? results_->collection_ : collection_; contentScrollView(ScreenEdge::Bottom) != list) {
        setContentScrollView(list, ScreenEdge::Bottom);
        if (const auto tabs = tabBarController()) {
            tabs->view()->setNeedsLayout();
        }
    }
    // Beside the title there is not room for all.
    bar->setPlaceholder(isCompact() ? tr("Artists, Songs, Lyrics, and More") : tr("Artists, Songs, and More"));
    where_->setHidden(!results_->submitted_ || bar->text().empty());
    where_->setText(bar->selectedScopeButtonIndex() == 1 ? tr("in Your Library") : Engine::shared().named("in Deezer"));
    where_->setFont(field->font());
    Label words;
    words.setFont(field->font());
    words.setText(bar->text());
    const auto place = field->textRect();
    const double begin = std::min(place.size.width, words.sizeThatFits({1e4, place.size.height}).width + 5);
    where_->setFrame({place.origin.x + begin, place.origin.y, place.size.width - begin, place.size.height});
}

void PageController::placeKinds() {
    if (!kinds_) {
        return;
    }
    const auto &sections = page_.sections;
    std::vector<std::string> names{tr("Top Results")};
    size_t chosen = 0;
    for (const auto &section : sections) {
        if (isKind(section)) {
            chosen = section.title == kind_ ? names.size() : chosen;
            names.push_back(section.title);
        }
    }
    const bool shows = submitted_ && isFound() && names.size() > 1;
    if (shows) {
        kinds_->show(names, chosen);
    }
    kinds_->setHidden(!shows);
    const double height = KindBar::height * pageScale();
    const auto &frame = collection_->frame();
    kinds_->setFrame({frame.origin.x, view()->safeAreaInsets().top, frame.size.width, height});
    auto inset = collection_->contentInset();
    if (const double top = shows ? height : 0; inset.top_ != top) {
        inset.top_ = top;
        collection_->setContentInset(inset);
    }
}

void PageController::traitCollectionDidChange(const TraitCollection &previous) {
    ViewController::traitCollectionDidChange(previous);
    placeTabs(false);
    if (collection_ && previous.horizontalSizeClass != traitCollection().horizontalSizeClass) {
        updateItems();
        if (artwork_) {
            updatePicture();
        }
        rebuild();
    }
}

void PageController::load() {
    if (address_.empty()) {
        return;
    }
    if (address_ == searches) {
        showSearches();
        return;
    }
    if (needsAccount(address_) && !library_) {
        page_ = {};
        rebuild();
        ContentUnavailableConfiguration empty = ContentUnavailableConfiguration::empty();
        empty.image = symbol("music.note.list", 48);
        empty.text = tr("Your Library");
        empty.secondaryText = tr("Sign in to see your songs, albums and playlists.");
        empty.button.configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::ProminentGlass);
        empty.button.configuration.title = tr("Sign In");
        empty.button.action = [] { Engine::shared().signIn(); };
        showMessage(std::move(empty));
        return;
    }
    if (page_.sections.empty() && !loaded_) {
        showLoading();
    }
    Engine::shared().page(address_, [weak = std::weak_ptr(self()), request = ++request_](Page page) {
        if (const auto controller = weak.lock(); controller && controller->request_ == request) {
            controller->show(std::move(page));
        }
    });
}

void PageController::showLoading() {
    page_ = {};
    rebuild();
    auto loading = ContentUnavailableConfiguration::loading();
    loading.text = tr("Loading…");
    showMessage(std::move(loading));
}

void PageController::showMessage(ContentUnavailableConfiguration message) {
    messageTop_ = message.directionalLayoutMargins.top;
    setContentUnavailableConfiguration(std::make_shared<ContentUnavailableConfiguration>(std::move(message)));
}

void PageController::placeMessage() {
    const auto shown =
        std::dynamic_pointer_cast<const ContentUnavailableConfiguration>(contentUnavailableConfiguration());
    if (!shown) {
        return;
    }
    double top = messageTop_;
    if (!sections_.empty()) {
        // In what the links leave.
        collection_->layoutIfNeeded();
        top += collection_->contentSize().height;
    }
    if (top != shown->directionalLayoutMargins.top) {
        auto message = *shown;
        message.directionalLayoutMargins.top = top;
        setContentUnavailableConfiguration(std::make_shared<ContentUnavailableConfiguration>(std::move(message)));
    }
}

void PageController::suggest() {
    if (!own_) {
        return;
    }
    Engine::shared().page("suggested:" + address_, [weak = std::weak_ptr(self())](Page page) {
        const auto controller = weak.lock();
        // The playlist is as good without them.
        if (controller && !page.sections.empty()) {
            controller->suggested_ = std::move(page.sections[0].items);
            controller->rebuild();
        }
    });
}

void PageController::add(const Item &song) {
    if (!added_.insert(song.address).second) {
        return;
    }
    collection_->reloadData();
    const auto answer = [weak = std::weak_ptr(self()), address = song.address](bool done) {
        if (const auto controller = weak.lock(); controller && !done) {
            controller->added_.erase(address);
            controller->collection_->reloadData();
        }
    };
    chosen_ ? chosen_(song, answer) : addToPlaylist(song, subject(), answer);
}

void PageController::show(Page page) {
    if (!page.error.empty()) {
        showFailure(page.error);
        return;
    }
    const bool first = !std::exchange(loaded_, true);
    const auto same = [](const Section &a, const Section &b) {
        return std::ranges::equal(a.items, b.items, {}, &Item::address, &Item::address);
    };
    if (!first && address_ == "queue" && std::ranges::equal(page_.sections, page.sections, same)) {
        // It was moved here already.
        return;
    }
    page_ = std::move(page);
    if (address_ == "liked") {
        // The bar has its name.
        page_.title.clear();
    }
    if (chosen_) {
        // Only what can be chosen, together.
        Section all{address_ == "recent" ? tr("Recently Played") : "", Look::Songs, {}};
        for (const auto &section : page_.sections) {
            if (section.look == Look::Mixed) {
                // The best of what the others have.
                continue;
            }
            std::ranges::copy_if(section.items, std::back_inserter(all.items), [&](const Item &item) {
                return base_ == playlists ? item.enabled : item.isSong();
            });
        }
        if (base_ == playlists) {
            all.look = Look::Mixed;
        }
        page_.sections = {std::move(all)};
    }
    if (address_ == "queue" && !page_.sections.empty()) {
        page_.sections[0].title = tr("Playing Next");
    }
    if (address_ == "queue" && isOnTelevision() && !page_.sections.empty()) {
        page_.sections[0].look = Look::Shelf;
    }
    // Home begins with large cards, as a shop window.
    if (address_ == "home" && !page_.sections.empty() && page_.sections[0].look == Look::Shelf) {
        page_.sections[0].look = Look::Feature;
    }
    if (artwork_) {
        updatePicture();
    }
    updateItems();
    rebuild();
    if (first) {
        focusFirst();
        suggest();
    }
}

void PageController::showSearches() {
    ++request_;
    page_ = {};
    kind_.clear();
    setContentUnavailableConfiguration(nullptr);
    if (const auto &items = Engine::shared().searches(); !items.empty()) {
        page_.sections.push_back({tr(searchesTitle), Look::Mixed, items});
    }
    rebuild();
}

void PageController::showFailure(const std::string &reason) {
    ContentUnavailableConfiguration failure = ContentUnavailableConfiguration::empty();
    failure.image = symbol("exclamationmark.triangle", 44);
    failure.text = tr("Cannot Load This Page");
    failure.secondaryText = reason;
    failure.button.configuration.title = tr("Try Again");
    failure.button.action = [weak = std::weak_ptr(self())] {
        if (const auto controller = weak.lock()) {
            controller->load();
        }
    };
    showMessage(std::move(failure));
}

void PageController::rebuild() {
    sections_.clear();
    // The user's files and links to them are available even without a session.
    if (!links_.empty() && isCompact()) {
        if (library_) {
            sections_.push_back({{}, Look::Links, links_});
        } else {
            std::vector<Item> offline;
            std::ranges::copy_if(links_, std::back_inserter(offline), [](const Item &item) {
                return item.address == "liked" || item.address == "downloads";
            });
            if (!offline.empty()) {
                sections_.push_back({{}, Look::Links, std::move(offline)});
            }
        }
    }
    if (results_ && !isCompact() && !found_.empty()) {
        sections_.push_back({tr(searchesTitle), Look::Shelf, found_});
    }
    const bool changes = own_ && loaded_;
    if (lead_) {
        lead_->setHidden(!leads());
        // The list gives it its place, or takes it.
        view()->setNeedsLayout();
    }
    if (leads()) {
        configureHeader(*lead_);
        placeLead();
    } else if (hasHeader(address_) && !playsFromBar() && (changes || !page_.sections.empty())) {
        sections_.push_back({{}, Look::Header, {Item{}}});
    }
    if (changes && !isOnDesktop()) {
        // A computer adds from the menu of what is added, as Apple Music does there.
        Item add;
        add.name = tr("Add Music");
        sections_.push_back({{}, Look::Add, {std::move(add)}});
    }
    // shortcut: only among what is found first; ask it for the kind once the engine can.
    if (!std::ranges::any_of(page_.sections, [&](const Section &section) { return isKind(section) && section.title == kind_; })) {
        kind_.clear();
    }
    const bool found = finds_ && isFound();
    for (Section section : page_.sections) {
        if (found) {
            const bool shows = !kind_.empty()                   ? isKind(section) && section.title == kind_
                               : section.look == Look::Queries ? !submitted_
                                                               : section.look == Look::Mixed;
            if (!shows) {
                continue;
            }
            section.title.clear();
            if (isKind(section)) {
                section.look = isCompact() ? Look::Mixed : section.look == Look::Songs ? Look::Songs : Look::Grid;
            }
        }
        std::erase_if(section.items, [&](const Item &item) {
            return !contains(item.name, filter_) && !(item.isSong() && contains(item.subtitle, filter_));
        });
        if (!section.items.empty()) {
            sections_.push_back(std::move(section));
        }
    }
    if (changes && !suggested_.empty()) {
        sections_.push_back({tr("Suggested Songs"), Look::Suggested, suggested_});
    }
    placeKinds();
    collection_->reloadData();
    if (!loaded_ || address_ == searches || !sections_.empty()) {
        setContentUnavailableConfiguration(nullptr);
        return;
    }
    ContentUnavailableConfiguration empty =
        isFound() || !filter_.empty()
            ? ContentUnavailableConfiguration::search(isFound() ? wordsOf(address_) : filter_)
            : ContentUnavailableConfiguration::empty();
    if (!isFound() && filter_.empty()) {
        if (address_ == "local") {
            empty.image = symbol("folder", 48);
            empty.text = tr("Local Music");
            empty.secondaryText = tr("Import audio files or a folder with your music and M3U playlists to listen offline.");
            if (Engine::shared().canPickLocalFiles() || Engine::shared().canPickLocalFolder()) {
                empty.button.configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::ProminentGlass);
                empty.button.configuration.title = tr("Import Music…");
                empty.button.action = [] {
                    Engine::shared().canPickLocalFiles() ? Engine::shared().pickLocalFiles()
                                                         : Engine::shared().pickLocalFolder();
                };
            }
        } else if (address_ == "downloads") {
            empty.image = symbol("arrow.down.circle", 48);
            empty.text = tr("No Downloads");
            if (!library_) {
                empty.secondaryText = Engine::shared().named("Sign in to Deezer to download music.");
            } else if (!canDownload_) {
                empty.secondaryText = Engine::shared().named("Downloads from Deezer are unavailable for this account or device.");
            } else {
                empty.secondaryText = tr("Download songs, albums and playlists to listen without a connection.");
            }
        } else {
            empty.text = address_ == "queue" ? tr("The Queue Is Empty") : tr("Nothing Here Yet");
        }
    }
    showMessage(std::move(empty));
}

void PageController::stateChanged() {
    const auto &state = Engine::shared().state();
    if (std::exchange(canDownload_, state.canDownload) != state.canDownload) {
        updateItems();
        if (address_ == "downloads") {
            rebuild();
        }
    }
    if (updates_ != hasUpdate()) {
        viewWillAppear(false);
    }
    if (state.service != service_ || state.library != library_) {
        const bool moved = std::exchange(service_, state.service) != state.service;
        library_ = state.library;
        const auto navigation = moved ? navigationController() : nullptr;
        if (navigation && navigation->viewControllers().front() != self()) {
            // What it is about is only in the other service.
            navigation->popToRootViewController(false);
            return;
        }
        if (moved && results_) {
            navigationItem()->searchController()->searchBar()->setScopeButtonTitles({state.service, tr("Your Library")});
        }
        if (!address_.empty() && !hasHeader(address_)) {
            load();
        }
        viewWillAppear(false);
    }
    if (isOnTelevision() && bool(playing_) == state.address.empty()) {
        playing_ = nullptr;
        viewWillAppear(false);
    }
    for (const auto &cell : collection_->visibleCells()) {
        if (const auto song = std::dynamic_pointer_cast<SongCell>(cell)) {
            song->updateState();
        }
    }
    if (results_ && !std::ranges::equal(found_, Engine::shared().searches(), {}, &Item::address, &Item::address)) {
        found_ = Engine::shared().searches();
        updateItems();
        rebuild();
    }
    libraryChanged();
    updateFilm();
    if (address_ == "queue" && state.queue != queue_) {
        queue_ = state.queue;
        load();
    }
}

void PageController::libraryChanged() {
    if (const bool own = Engine::shared().isOwn(address_); own != own_) {
        own_ = own;
        if (loaded_) {
            updateItems();
            rebuild();
            suggest();
        }
    }
    const auto &change = Engine::shared().change();
    if (std::exchange(change_, change.count) == change.count) {
        return;
    }
    const bool library = address_.starts_with("library") && change.address != "liked" && change.address != "local" && change.address != "downloads";
    const bool local = change.address == "local" && (address_ == "local" || isLocal(address_));
    if (change.address != address_ && !library && !local) {
        return;
    }
    if (!change.gone || library || (local && change.address != address_)) {
        load();
        return;
    }
    // Under the sidebar its tab goes too.
    const auto navigation = navigationController();
    if (navigation && navigation->viewControllers().size() > 1 && navigation->viewControllers().back() == self()) {
        navigation->popViewController();
    }
}

void PageController::open(const Item &item) {
    if (opener_ && !item.isSong()) {
        opener_(item);
        return;
    }
    if (item.isSong()) {
        // A page's own songs follow it.
        const bool own = !(address_.empty() && from_.empty()) && std::ranges::any_of(sections_, [&](const Section &section) {
            return (section.look == Look::Songs || address_ == "queue") &&
                   std::ranges::any_of(section.items, [&](const Item &other) { return other.address == item.address; });
        });
        own ? Engine::shared().play(from_.empty() ? address_ : from_, item.address) : Engine::shared().play(item.address);
        if (isOnTelevision() && address_ != "queue") {
            shell().player();
        }
        return;
    }
    const auto navigation = navigationController();
    if (navigation && item.kind != MusicKindOther) {
        navigation->pushViewController(create(item.address, item.name));
    }
}

void PageController::configureHeader(HeaderCell &cell) {
    std::function<void(bool)> save;
    if (canSave()) {
        save = [weak = std::weak_ptr(self())](bool saved) {
            if (const auto controller = weak.lock()) {
                controller->page_.saved = saved;
                setSaved(controller->subject(), saved);
            }
        };
    }
    cell.configure(page_, address_, leads() ? -1 : beside_ / pageScale(), std::move(save));
    if (shades_ && hasPicture()) {
        cell.setShades(*shades_);
    }
}

// MARK: CollectionViewDataSource

size_t PageController::numberOfSections(CollectionView &) {
    return sections_.size();
}

size_t PageController::numberOfItemsInSection(CollectionView &, size_t section) {
    return sections_[section].items.size();
}

std::shared_ptr<CollectionViewCell>
PageController::cellForItemAtIndexPath(CollectionView &view, const IndexPath &path) {
    const auto &section = sections_[path.section];
    const auto &item = section.items[path.item];
    switch (section.look) {
        case Look::Feature: {
            auto cell = view.dequeueReusableCell<FeatureCell>("feature", path);
            cell->configure(item);
            return cell;
        }
        case Look::Categories: {
            auto cell = view.dequeueReusableCell<CategoryCell>("category", path);
            cell->configure(item);
            return cell;
        }
        case Look::Queries: {
            auto cell = view.dequeueReusableCell<QueryCell>("query", path);
            cell->configure(item.name, wordsOf(address_));
            return cell;
        }
        case Look::Header: {
            auto cell = view.dequeueReusableCell<HeaderCell>("header", path);
            configureHeader(*cell);
            return cell;
        }
        case Look::Add: {
            auto cell = view.dequeueReusableCell<AddCell>("add", path);
            cell->configure(item);
            return cell;
        }
        case Look::Mixed:
        case Look::Suggested:
        case Look::Songs: {
            auto cell = view.dequeueReusableCell<SongCell>(tr("song"), path);
            const bool numbered = address_.find(":album:") != std::string::npos;
            const bool adds = section.look == Look::Suggested || chosen_;
            Item shown = item;
            if (section.look == Look::Mixed) {
                // Not where all are the same.
                shown = kind_.empty() ? withKind(item) : item;
            } else if (numbered && item.subtitle == page_.subtitle) {
                // An album says once whose it is.
                shown.subtitle.clear();
            }
            cell->configure(
                shown, numbered ? path.item + 1 : 0,
                item.isSong() && !adds
                    ? songMenu(item, cell, opening(), std::nullopt, own_ ? address_ : std::string())
                    : nullptr
            );
            if (adds) {
                std::function<void()> press;
                if (item.isSong()) {
                    press = [weak = std::weak_ptr(self()), item] {
                        if (const auto controller = weak.lock()) {
                            controller->add(item);
                        }
                    };
                }
                cell->setAdder(std::move(press), added_.contains(item.address));
            }
            if (address_ == "queue") {
                cell->setDragHandler([weak = std::weak_ptr(self())](PanGestureRecognizer &gesture) {
                    if (const auto controller = weak.lock()) {
                        controller->moveUpcoming(gesture);
                    }
                });
            }
            return cell;
        }
        case Look::Links: {
            auto cell = view.dequeueReusableCell<CollectionViewListCell>("link", path);
            auto content = cell->defaultContentConfiguration();
            content.text = item.name;
            content.image = symbol(item.cover, 20);
            content.imageProperties.tintColor = accentColor();
            cell->setContentConfiguration(std::make_shared<ListContentConfiguration>(content));
            cell->setAccessories({CellAccessory::disclosureIndicator()});
            return cell;
        }
        default: {
            auto cell = view.dequeueReusableCell<CoverCell>("cover", path);
            cell->configure(results_ ? withKind(item) : item);
            return cell;
        }
    }
}

std::shared_ptr<CollectionReusableView> PageController::viewForSupplementaryElementOfKind(
    CollectionView &view, const std::string &kind, const IndexPath &path
) {
    if (kind == CollectionElementKindSectionFooter) {
        auto footer = std::static_pointer_cast<SectionFooter>(
            view.dequeueReusableSupplementaryView(kind, "footer", path)
        );
        footer->configure(sections_[path.section]);
        return footer;
    }
    auto header = std::static_pointer_cast<SectionHeader>(
        view.dequeueReusableSupplementaryView(kind, "title", path)
    );
    const auto &section = sections_[path.section];
    std::function<void()> open;
    // The others show all they have, and so does the row of a television, where only the covers take the remote.
    if (!isOnTelevision() && (section.look == Look::Shelf || section.look == Look::Feature)) {
        open = [weak = std::weak_ptr(self()), section] {
            const auto controller = weak.lock();
            if (const auto navigation = controller ? controller->navigationController() : nullptr) {
                navigation->pushViewController(create(section));
            }
        };
    }
    if (section.title == tr(searchesTitle)) {
        header->configure(section.title, {}, tr("Clear"), [weak = std::weak_ptr(self())] {
            Engine::shared().forgetSearches();
            if (const auto controller = weak.lock(); controller && controller->address_ == searches) {
                controller->load();
            }
        }, finds_ ? HeaderStyle::List : HeaderStyle::Title);
    } else if (section.look == Look::Suggested) {
        header->configure(section.title, {}, tr("Refresh"), [weak = std::weak_ptr(self())] {
            if (const auto controller = weak.lock()) {
                controller->suggest();
            }
        });
    } else if (address_ == "queue") {
        header->configure(
            section.title, {}, tr("Clear"), [] { Engine::shared().perform(MusicActionClearUpcoming); }, HeaderStyle::Quiet
        );
    } else {
        header->configure(section.title, std::move(open));
    }
    return header;
}

bool PageController::canMoveItemAtIndexPath(CollectionView &, const IndexPath &) {
    return address_ == "queue";
}

void PageController::moveItemAtIndexPath(CollectionView &, const IndexPath &from, const IndexPath &to) {
    if (from.item == to.item) {
        return;
    }
    for (auto *sections : {&page_.sections, &sections_}) {
        auto &items = (*sections)[from.section].items;
        auto item = std::move(items[from.item]);
        items.erase(items.begin() + std::ptrdiff_t(from.item));
        items.insert(items.begin() + std::ptrdiff_t(to.item), std::move(item));
    }
    Engine::shared().perform(MusicActionMoveUpcoming, double(from.item), std::to_string(to.item));
}

void PageController::moveUpcoming(PanGestureRecognizer &gesture) {
    const auto point = gesture.locationInView(collection_);
    switch (gesture.state()) {
        case GestureState::Began:
            if (const auto path = point ? collection_->indexPathForItemAtPoint(*point) : std::nullopt) {
                collection_->beginInteractiveMovementForItemAtIndexPath(*path);
            }
            break;
        case GestureState::Changed:
            if (point) {
                collection_->updateInteractiveMovementTargetPosition({collection_->bounds().size.width / 2, point->y});
            }
            break;
        case GestureState::Ended:
            collection_->endInteractiveMovement();
            break;
        case GestureState::Possible:
            break;
        default:
            collection_->cancelInteractiveMovement();
            break;
    }
}

// MARK: CollectionViewDelegate

void PageController::didSelectItemAtIndexPath(CollectionView &view, const IndexPath &path) {
    view.deselectItemAtIndexPath(path, true);
    const auto &section = sections_[path.section];
    if (section.look == Look::Header) {
        return;
    }
    if (address_ == "queue") {
        Engine::shared().perform(MusicActionSkipTo, double(path.item));
        return;
    }
    if (section.look == Look::Add) {
        chooseSongs(subject());
        return;
    }
    const Item item = section.items[path.item];
    if (section.look == Look::Queries) {
        opener_(item);
        return;
    }
    if (chosen_) {
        item.isSong() ? add(item) : chosen_(item, [](bool) {});
        return;
    }
    if (opener_ && address_ != "queue") {
        // Of a search.
        Engine::shared().rememberSearch(item);
    }
    open(item);
}

// A remote goes to the buttons of the header instead of all of it.
bool PageController::shouldHighlightItemAtIndexPath(CollectionView &, const IndexPath &path) {
    return sections_[path.section].look != Look::Header;
}

std::shared_ptr<ContextMenuConfiguration> PageController::contextMenuConfigurationForItemsAtIndexPaths(
    CollectionView &, const std::vector<IndexPath> &paths, lightmorph::Point
) {
    if (paths.size() != 1) {
        return nullptr;
    }
    const auto &section = sections_[paths[0].section];
    const auto &item = section.items[paths[0].item];
    if (chosen_ || section.look == Look::Header || section.look == Look::Links || section.look == Look::Add ||
        section.look == Look::Categories || section.look == Look::Queries) {
        return nullptr;
    }
    const std::weak_ptr<View> source = collection_->cellForItemAtIndexPath(paths[0]);
    previewed_ = item;
    if (!item.isSong()) {
        return ContextMenuConfiguration::create({}, [item, source](const auto &) { return pageMenu(item, source); });
    }
    // The card goes to the album.
    previewed_.address = item.albumAddress;
    previewed_.name = item.detail;
    previewed_.kind = MusicKindAlbum;
    const auto upcoming = address_ == "queue" ? std::optional(paths[0].item) : std::nullopt;
    return ContextMenuConfiguration::create(
        {}, [item] { return makeSongPreview(item); },
        [item, source, upcoming, open = opening(),
         playlist = own_ && section.look == Look::Songs ? address_ : std::string()](const auto &) {
            return songMenu(item, source, open, upcoming, playlist);
        }
    );
}

void PageController::willPerformPreviewActionForMenuWithConfiguration(
    CollectionView &, const ContextMenuConfiguration &
) {
    if (!previewed_.address.empty()) {
        open(Item(previewed_));
    }
}

// MARK: CollectionViewDragDelegate

std::vector<DragItem> PageController::itemsForBeginningDrag(CollectionView &, const IndexPath &path) {
    const auto &section = sections_[path.section];
    // The playlists of the sidebar take them. What waits to play moves by its handle.
    if (isCompact() || chosen_ || address_ == "queue" || section.look == Look::Header || section.look == Look::Links ||
        section.look == Look::Add || section.look == Look::Categories || section.look == Look::Queries) {
        return {};
    }
    // To hold the button of a remote is for the menu, and there is nowhere to take it.
    if (isOnTelevision()) {
        return {};
    }
    // The mouse drags the whole row.
    if (isOnDesktop() && (section.look == Look::Shelf || section.look == Look::Feature)) {
        return {};
    }
    const auto &item = section.items[path.item];
    return canAddToPlaylist(item) ? std::vector{DragItem{SharedItem{item.name}, item}} : std::vector<DragItem>();
}

std::optional<PreviewParameters>
PageController::dragPreviewParametersForItemAtIndexPath(CollectionView &view, const IndexPath &path) {
    const auto cell = std::dynamic_pointer_cast<SongCell>(view.cellForItemAtIndexPath(path));
    if (!cell) {
        return std::nullopt;
    }
    // The beginning of the row, which is as wide as the page and has no color of its own.
    const auto size = cell->bounds().size;
    const lightmorph::Rect shown{-8, 0, std::min(size.width, 300.0) + 8, size.height};
    return PreviewParameters{
        .visiblePath = lightmorph::Path::roundedRectangle(shown, 10),
        .backgroundColor = Color::secondarySystemBackground(),
        .liftedCornerRadius = 10
    };
}

// MARK: SearchControllerDelegate

// shortcut: the kit moves the bar's accessory without a layout of the app, which has to put it back; remove this
// with App::viewWillLayoutSubviews.
void PageController::placeTransport() {
    if (const auto tabs = tabBarController()) {
        tabs->view()->setNeedsLayout();
    }
}

void PageController::willPresentSearchController(SearchController &search) {
    search.searchBar()->setShowsScopeBar(isCompact() || !search.searchBar()->text().empty());
    placeTransport();
}

void PageController::willDismissSearchController(SearchController &search) {
    const auto navigation = navigationController();
    const std::string words(search.searchBar()->text());
    // A computer has nothing in place of the categories until something is written.
    if (results_ && navigation && navigation->topViewController().get() != this && (isCompact() || !words.empty())) {
        paused_ = {words, search.searchBar()->selectedScopeButtonIndex(), results_->submitted_};
        if (where_) {
            where_->setHidden(true);
        }
    }
    search.searchBar()->setShowsScopeBar(false);
    placeTransport();
}

void PageController::didDismissSearchController(SearchController &search) {
    if (&search == finder_.get() && traitCollection().userInterfaceIdiom != UserInterfaceIdiom::Phone) {
        holdBack(false);
        // The button is there again. The others take the place of the field first: what is new in the bar would come from
        // its corner in this animation.
        View::animateSpring(0.35, 0.05, 0, 0, {}, [this] {
            navigationItem()->setSearchController(nullptr);
            if (const auto navigation = navigationController()) {
                navigation->view()->layoutIfNeeded();
            }
        });
        updateItems(true);
    }
}

// MARK: Finder

void PageController::makeFinder() {
    const bool artist = isArtist();
    if (chosen_ || !(artist || address_ == "liked" || address_ == "local" || address_ == "downloads" || address_.find(":playlist:") != std::string::npos)) {
        return;
    }
    const auto weak = std::weak_ptr(self());
    matches_ = create({}, {});
    matches_->loaded_ = true;
    matches_->from_ = artist ? "" : address_;
    matches_->finds_ = matches_->submitted_ = true;
    matches_->setOpener([weak](const Item &item) {
        if (const auto controller = weak.lock()) {
            controller->open(item);
        }
    });
    finder_ = SearchController::create(matches_);
    finder_->searchBar()->setPlaceholder(
        artist ? tr("Find in Artist") : (address_ == "liked" || address_ == "local" || address_ == "downloads") ? tr("Find in Songs") : tr("Find in Playlist")
    );
    finder_->setSearchResultsUpdater(self());
    finder_->setDelegate(self());
    KeyCommand find;
    find.input = "f";
    find.modifiers = KeyCommand::Primary | InputModifier::Option;
    find.title = tr("Find in Page");
    find.handler = [weak] {
        if (const auto controller = weak.lock()) {
            controller->showFinder();
        }
    };
    addKeyCommand(find);
}

void PageController::showFinder() {
    // It opens from where its button is, and closes to it.
    navigationItem()->setPreferredSearchBarPlacement(
        isCompact() ? SearchBarPlacement::Stacked : SearchBarPlacement::IntegratedButton
    );
    navigationItem()->setSearchController(finder_);
    updateItems(true);
    // Its field has to be there to be written in.
    navigationController()->view()->layoutIfNeeded();
    finder_->setActive(true);
    holdBack(true);
}

// Its letters are all of the bar there, and the button of the remote that goes back the only way out of them.
void PageController::holdBack(bool holds) {
    const auto window = view()->window();
    if (!isOnTelevision() || !window) {
        return;
    }
    const auto leave = [weak = std::weak_ptr(finder_)] {
        if (const auto finder = weak.lock()) {
            finder->setActive(false);
        }
    };
    window->setKeyCommand(this, holds ? std::optional(KeyCommand{.key = Key::Escape, .modifiers = 0, .handler = leave}) : std::nullopt);
}

double PageController::scrolled() const {
    return collection_->contentOffset().y + collection_->adjustedContentInset().top_ - finderHeight_;
}

void PageController::scrollViewWillBeginDragging(ScrollView &) {
    const bool phone = traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Phone;
    if (const auto window = view()->window(); window && !isOnDesktop()) {
        // The keyboard makes way for what is looked at.
        if (const auto writing = window->firstResponder(); writing && window->windowScene()->textInput()) {
            writing->resignFirstResponder();
        }
    }
    if (!finder_ || !phone || finderHeight_ > 0 || scrolled() > 1) {
        return;
    }
    const auto offset = collection_->contentOffset();
    const double top = collection_->adjustedContentInset().top_;
    navigationItem()->setPreferredSearchBarPlacement(SearchBarPlacement::Stacked);
    navigationItem()->setSearchController(finder_);
    navigationController()->view()->layoutIfNeeded();
    finderHeight_ = collection_->adjustedContentInset().top_ - top;
    // The header is as tall as it was.
    collection_->collectionViewLayout()->invalidateLayout();
    collection_->layoutIfNeeded();
    collection_->setContentOffset(offset);
    placeFinder();
    placeArtwork();
}

// It grows under the bar as the page comes down, with the same space between them.
void PageController::placeFinder() {
    if (finderHeight_ <= 0) {
        return;
    }
    const auto &bar = finder_->searchBar();
    const double whole = bar->sizeThatFits({}).height;
    const double height = finder_->isActive() ? whole : std::clamp(whole - finderHeight_ - scrolled(), 0.0, whole);
    const auto size = bar->bounds().size;
    const auto center = bar->center();
    bar->setFrame({center.x - size.width / 2, center.y - size.height / 2, size.width, height});
    // Neither a line that comes from nothing, nor words cut in half.
    bar->setAlpha(std::min(height / 8, 1.0));
    bar->searchTextField()->setAlpha(std::max(2 * height / whole - 1, 0.0));
}

// Whole or not at all.
void PageController::scrollViewWillEndDragging(ScrollView &, lightmorph::Point, lightmorph::Point &target) {
    const double shown = -collection_->adjustedContentInset().top_;
    if (finderHeight_ > 0 && target.y > shown && target.y < shown + finderHeight_) {
        target.y = target.y < shown + finderHeight_ / 2 ? shown : shown + finderHeight_;
    }
    // Neither does a drop stay half in, nor where a short page ends before it is in.
    const double rest = shown + finderHeight_;
    if (drops_ && target.y > rest + rounds_ && target.y < rest + sinks_) {
        const bool goesIn = target.y > rest + (rounds_ + sinks_) / 2 && collection_->maximumContentOffset().y >= rest + sinks_;
        target.y = rest + (goesIn ? sinks_ : rounds_);
    }
}

void PageController::hideFinder() {
    if (finderHeight_ <= 0 || finder_->isActive() || scrolled() < -1) {
        return;
    }
    const auto offset = collection_->contentOffset();
    finderHeight_ = 0;
    navigationItem()->setSearchController(nullptr);
    navigationController()->view()->layoutIfNeeded();
    collection_->collectionViewLayout()->invalidateLayout();
    collection_->layoutIfNeeded();
    collection_->setContentOffset(offset);
    placeArtwork();
}

// MARK: SearchResultsUpdating

void PageController::updateSearchResults(SearchController &search) {
    if (paused_) {
        return;
    }
    if (typing_) {
        typing_->invalidate();
    }
    const std::string text(search.searchBar()->text());
    const bool library = search.searchBar()->selectedScopeButtonIndex() == 1;
    if (where_) {
        if (text.empty()) {
            if (results_->submitted_ && search.isActive()) {
                // It was cleared to write another.
                search.searchBar()->searchTextField()->becomeFirstResponder();
            }
            setSubmitted(false);
        }
        placeWhere();
    }
    if (base_ == playlists) {
        if (std::exchange(filter_, text) != text && loaded_) {
            rebuild();
        }
        return;
    }
    if (matches_ && !matches_->from_.empty()) {
        // The whole playlist is here.
        matches_->view();
        matches_->page_.sections = page_.sections;
        matches_->filter_ = text;
        matches_->rebuild();
        return;
    }
    const auto page = matches_ ? matches_ : results_ ? results_ : self();
    std::string address = text.empty() ? (results_ ? searches : base_) : (library ? "find:" : "search:") + text;
    if (matches_ && !text.empty()) {
        address += byArtist + page_.title + '"';
    }
    if (page->address_ == address) {
        if (text.empty() && results_) {
            // It may have one more.
            page->load();
        }
        return;
    }
    const bool asked = where_ && page->submitted_;
    if (page->address_ == searches || asked) {
        // What was searched before is not what is being searched.
        page->showLoading();
    }
    typing_ = Timer::create(asked ? 0 : typingDelay, false, [weak = std::weak_ptr(page), address](Timer &) {
        if (const auto results = weak.lock()) {
            results->address_ = address;
            results->load();
        }
    });
    if (const auto window = view()->window()) {
        window->eventDispatcher()->addTimer(typing_);
    }
}

// MARK: Layout

std::shared_ptr<CollectionLayoutSection>
PageController::layout(size_t index, const CollectionLayoutEnvironment &environment) const {
    using Dimension = CollectionLayoutDimension;
    const auto &section = sections_[index];
    if (section.look == Look::Links) {
        CollectionLayoutListConfiguration list(CollectionLayoutListAppearance::Plain);
        list.backgroundColor = Color::clear();
        return CollectionLayoutSection::list(list, environment);
    }
    const bool compact = isCompact();
    // All is in the points of the cells, which a television shows larger.
    const double scale = pageScale();
    // In whole pixels there, or the edges of the covers would be soft.
    const auto scaled = [scale](double value) { return scale == 1 ? value : std::round(value * scale); };
    const auto points = [scaled](double value) { return Dimension::absolute(scaled(value)); };
    // The edge that a television does not show for sure is already one.
    const double margin = isOnTelevision() && collection_->safeAreaInsets().left > 0 ? 0 : music::margin;
    const double width = std::max(1.0, environment.container.effectiveContentSize().width / scale - 2 * margin);
    // What the remote is on comes closer without going over the others.
    const double spacing = compact ? 12 : isOnTelevision() ? 26 : 20;
    const auto one = [points](Dimension itemWidth, double height) {
        const CollectionLayoutSize size{itemWidth, points(height)};
        return CollectionLayoutSection::make(CollectionLayoutGroup::horizontal(
            size, {CollectionLayoutItem::make({Dimension::fractionalWidth(1), Dimension::fractionalHeight(1)})}
        ));
    };
    // As many columns as fit, each as wide as the others. Beside a sidebar they are counted for a page with half of it,
    // so that they are as many when it goes and the covers do not change places.
    const double counted = compact || isLow() ? width : width + collection_->safeAreaInsets().left / scale - 140;
    const auto grid = [&](double smallest, double proportion, double extra) {
        const double columns = std::max(2.0, std::floor((counted + spacing) / (smallest + spacing)));
        const double itemWidth = std::floor((width - spacing * (columns - 1)) / columns);
        const double height = itemWidth * proportion + extra;
        const auto item =
            CollectionLayoutItem::make({points(itemWidth), Dimension::fractionalHeight(1)});
        const auto group = CollectionLayoutGroup::horizontal(
            {Dimension::fractionalWidth(1), points(height)},
            std::vector<std::shared_ptr<CollectionLayoutItem>>(size_t(columns), item)
        );
        group->setInterItemSpacing(CollectionLayoutSpacing::fixed(scaled(spacing)));
        auto result = CollectionLayoutSection::make(group);
        result->setInterGroupSpacing(scaled(spacing));
        return result;
    };
    std::shared_ptr<CollectionLayoutSection> result;
    switch (section.look) {
        case Look::Header: {
            const auto place = hero();
            result = one(
                Dimension::fractionalWidth(1),
                HeaderCell::heightFor(
                    page_, width, beside_ / scale,
                    (place.end + (place.whole ? wholeBelow : 0) - collection_->adjustedContentInset().top_ + finderHeight_) /
                        scale
                )
            );
            break;
        }
        case Look::Songs: {
            const bool numbered = address_.find(":album:") != std::string::npos;
            result = one(Dimension::fractionalWidth(1), numbered ? SongCell::numberedHeight : SongCell::height);
            break;
        }
        case Look::Add:
            result = one(Dimension::fractionalWidth(1), SongCell::height);
            break;
        case Look::Suggested: {
            result = one(Dimension::fractionalWidth(1), SongCell::height);
            const auto ground = CollectionLayoutDecorationItem::background(card);
            ground->setContentInsets({-6, margin - 14, -8, margin - 14});
            result->setDecorationItems({ground});
            break;
        }
        case Look::Mixed:
            if (compact || isOnTelevision()) {
                result = one(Dimension::fractionalWidth(1), SongCell::mixedHeight);
            } else {
                result = grid(300, 0, SongCell::mixedHeight);
                result->setInterGroupSpacing(0);
            }
            break;
        case Look::Queries:
            result = one(Dimension::fractionalWidth(1), QueryCell::height);
            break;
        case Look::Categories:
            result = grid(compact || isLow() ? 150 : 180, 0.58, 0);
            break;
        case Look::Grid:
            result = grid(compact || isLow() ? 140 : 170, 1, CoverCell::textHeight);
            break;
        case Look::Feature: {
            // Tall on a phone, with what it is about over the picture.
            const bool tall = isOnTelevision() || (compact && !isLow());
            const double side = tall ? 253 : isLow() ? std::round(collection_->bounds().size.height * 0.42) : 280;
            result = one(points(side), tall ? 342 : side);
            break;
        }
        default: {
            const double side = compact || isLow() || isOnTelevision() ? 160 : 190;
            result = one(points(side), side + CoverCell::textHeight);
            break;
        }
    }
    if (section.look == Look::Shelf || section.look == Look::Feature) {
        // A mouse drags it, as its wheel only goes up and down, and leaves it anywhere: a few notches of a wheel would
        // not get to the next cover, and it would come back.
        using Behavior = CollectionLayoutSectionOrthogonalScrollingBehavior;
        result->setOrthogonalScrollingBehavior(
            isOnDesktop() ? Behavior::Continuous : Behavior::ContinuousGroupLeadingBoundary
        );
        result->setOrthogonalScrollingProperties({.supportsPointerDragScrolling = isOnDesktop()});
        result->setInterGroupSpacing(scaled(spacing));
    }
    // Without a name over them, the first covers would come closer over the bar, or touch the line of the kinds.
    const bool begins = section.look == Look::Grid || (section.look == Look::Songs && playsFromBar());
    const double top = !begins || !section.title.empty() ? 0 : isOnTelevision() ? 24 : finds_ ? 12 : 0;
    result->setContentInsets({scaled(top), scaled(margin), 0, scaled(margin)});
    std::vector<std::shared_ptr<CollectionLayoutBoundarySupplementaryItem>> around;
    const auto add = [&](double height, const std::string &kind, RectAlignment edge) {
        around.push_back(CollectionLayoutBoundarySupplementaryItem::make(
            {Dimension::fractionalWidth(1), points(height)}, kind, edge
        ));
    };
    if (!section.title.empty()) {
        // With room for what comes closer below it.
        add(SectionHeader::height + (isOnTelevision() ? 16 : finds_ ? 8 : 0), CollectionElementKindSectionHeader, RectAlignment::Top);
    }
    if (section.look == Look::Songs && section.title.empty() && !chosen_ && (hasHeader(address_) || address_ == "recent")) {
        add(SectionFooter::height, CollectionElementKindSectionFooter, RectAlignment::Bottom);
    }
    result->setBoundarySupplementaryItems(std::move(around));
    return result;
}

} // namespace music
