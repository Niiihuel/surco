#include "PageController.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Menus/Action/Action.h"
#include "Morphglass/Menus/ContextMenuConfiguration/ContextMenuConfiguration.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/CollectionViewListCell/CollectionViewListCell.h"
#include "Morphglass/Views/ContentUnavailable/ContentUnavailableConfiguration.h"
#include "Morphglass/Views/NavigationBar/NavigationBar.h"
#include "Morphglass/Views/NavigationItem/NavigationItem.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "Morphglass/Views/SearchBar/SearchBar.h"
#include <algorithm>
#include <cmath>

using namespace morphglass;

namespace music {
namespace {
constexpr double margin = 20;
// The results of a search that has no words yet.
constexpr const char *searches = "searches";
// How long the field rests before it searches.
constexpr double typingDelay = 0.3;

bool needsAccount(const std::string &address) {
    return address.starts_with("library") || address == "liked" || address == "recent";
}

// Whether the page is of one thing, with a picture and buttons that play it.
bool hasHeader(const std::string &address) {
    return address == "liked" || address.starts_with("radio:") ||
           (address.starts_with("spotify:") && !address.starts_with("spotify:page:"));
}

std::shared_ptr<BarButtonItem> accountItem() {
    auto item = std::make_shared<BarButtonItem>("Account");
    item->setImage(symbol("person.crop.circle.fill", 22)->withTintColor(accentColor()));
    item->setSharesBackground(false);
    const bool in = Engine::shared().state().signedIn;
    item->setMenu(Menu::create({Action::create(in ? "Sign Out" : "Sign In…", [in](Action &) {
        in ? Engine::shared().perform(MusicActionSignOut) : Engine::shared().signIn();
    })}));
    return item;
}
} // namespace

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
    auto controller = create("browse", "Search");
    controller->results_ = create(searches, {});
    return controller;
}

std::shared_ptr<ViewController> makeNavigation(const std::shared_ptr<PageController> &page) {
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

void PageController::viewDidLoad() {
    ViewController::viewDidLoad();
    view()->setBackgroundColor(Color::systemBackground());
    const auto weak = std::weak_ptr(self());
    CollectionViewCompositionalLayoutConfiguration configuration;
    configuration.interSectionSpacing = 24;
    const auto layout = std::make_shared<CollectionViewCompositionalLayout>(
        [weak](size_t index, const CollectionLayoutEnvironment &environment) {
            return weak.lock()->layout(index, environment);
        },
        configuration
    );
    collection_ = std::make_shared<CollectionView>(layout);
    // What fades under the bar takes this color, for the title there to be read over covers.
    collection_->setBackgroundColor(hasHeader(address_) || address_ == "queue" ? Color::clear() : Color::systemBackground());
    collection_->setAlwaysBounceVertical(true);
    // What goes under the bar fades, without a line.
    collection_->topEdgeEffect().setStyle(ScrollEdgeEffectStyle::Soft);
    collection_->registerCellClass<CoverCell>("cover");
    collection_->registerCellClass<FeatureCell>("feature");
    collection_->registerCellClass<CategoryCell>("category");
    collection_->registerCellClass<SongCell>("song");
    collection_->registerCellClass<HeaderCell>("header");
    collection_->registerCellClass<CollectionViewListCell>("link");
    collection_->registerSupplementaryViewClass<SectionHeader>(CollectionElementKindSectionHeader, "title");
    collection_->registerSupplementaryViewClass<SectionFooter>(CollectionElementKindSectionFooter, "footer");
    collection_->setDataSource(self());
    collection_->setDelegate(self());
    if (hasHeader(address_)) {
        artwork_ = Artwork::create();
        artwork_->setShadesHandler([weak](const Shades &shades) {
            const auto controller = weak.lock();
            if (!controller || !controller->hasPicture()) {
                return;
            }
            controller->shades_ = shades;
            controller->view()->setBackgroundColor(shades.back);
            if (const auto cell = std::dynamic_pointer_cast<HeaderCell>(
                    controller->collection_->cellForItemAtIndexPath({.section = 0, .item = 0})
                )) {
                cell->setShades(shades);
            }
        });
        view()->addSubview(artwork_);
        updatePicture();
    }
    view()->addSubview(collection_);
    setContentScrollView(collection_, ScreenEdge::Top | ScreenEdge::Bottom);

    if (results_) {
        const auto search = SearchController::create(results_);
        search->searchBar()->setPlaceholder("Artists, Songs, Podcasts, and More");
        search->searchBar()->setScopeButtonTitles({"Spotify", "Your Library"});
        search->setShowsSearchResultsController(true);
        search->setSearchResultsUpdater(self());
        search->setDelegate(self());
        navigationItem()->setSearchController(search);
        results_->setOpener([weak](const Item &item) {
            if (const auto controller = weak.lock()) {
                controller->open(item);
            }
        });
    }
    if (hasHeader(address_) && address_ != "liked") {
        // The name is beside the picture.
        navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Never);
        navigationItem()->setTitle({});
    }
    signedIn_ = Engine::shared().state().signedIn;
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

void PageController::viewWillAppear(bool animated) {
    ViewController::viewWillAppear(animated);
    const auto navigation = navigationController();
    if (navigation && navigation->viewControllers().front() == shared_from_this()) {
        // Its name in the row of the account.
        navigationItem()->setLargeTitleDisplayMode(LargeTitleDisplayMode::Inline);
        navigationItem()->setRightBarButtonItem(accountItem());
    }
    updateItems();
}

void PageController::updateItems() {
    if (results_) {
        navigationItem()->setPreferredSearchBarPlacement(
            isCompact() ? SearchBarPlacement::Stacked : SearchBarPlacement::Automatic
        );
    }
    if (!hasHeader(address_) || page_.sections.empty()) {
        return;
    }
    auto more = std::make_shared<BarButtonItem>("More");
    more->setImage(symbol("ellipsis", 18));
    more->setMenu(pageMenu(subject(), view()));
    std::vector items{more};
    if (address_.starts_with("spotify:")) {
        auto send = std::make_shared<BarButtonItem>("Share", [weak = std::weak_ptr(self())] {
            if (const auto controller = weak.lock()) {
                share(controller->subject(), *controller->view());
            }
        });
        send->setImage(symbol("square.and.arrow.up", 18));
        items.push_back(std::move(send));
    }
    navigationItem()->setRightBarButtonItems(std::move(items));
}

Item PageController::subject() const {
    Item item;
    item.address = address_;
    item.name = page_.title.empty() ? std::string(title()) : page_.title;
    item.subtitle = page_.subtitle;
    item.cover = page_.cover;
    item.kind = MusicKindAlbum;
    return item;
}

bool PageController::hasPicture() const {
    return hasHeader(address_) && !page_.cover.empty();
}

void PageController::updatePicture() {
    artwork_->setHidden(!hasPicture());
    collection_->setBackgroundColor(hasPicture() ? Color::clear() : Color::systemBackground());
    if (hasPicture()) {
        placeArtwork();
        artwork_->setURL(page_.cover);
    } else {
        view()->setBackgroundColor(Color::systemBackground());
    }
}

PageController::Hero PageController::hero() const {
    const auto safe = collection_->safeAreaInsets();
    const double width = collection_->bounds().size.width - safe.left - safe.right;
    // The buttons show in a low window too.
    const double low = std::max(280.0, collection_->bounds().size.height * 0.58);
    if (width < 720) {
        // A square is a bit narrow for a picture that is taller than it is wide.
        const double end = std::min({width * 1.03, 480.0, low});
        const double side = std::min(width * 1.1, end * 1.083);
        return {safe.left + (width - side) / 2, side, end, 0};
    }
    // It melts under the sidebar, if there is one, and what is beside it begins where it is almost gone.
    const double end = std::min(400.0, low);
    const double side = end * 1.15;
    const double left = std::max(0.0, safe.left - 60);
    return {left, side, end, left + side - 40 - safe.left - margin};
}

void PageController::placeArtwork() {
    const double width = view()->bounds().size.width;
    if (!artwork_ || artwork_->isHidden() || width <= 0) {
        return;
    }
    const auto place = hero();
    const double height = place.end + 110;
    const double moved = collection_->contentOffset().y + collection_->adjustedContentInset().top_;
    const double scale = 1 + std::max(0.0, -moved) / place.end;
    artwork_->setMetrics(place.left, place.side, place.end, 1);
    artwork_->setBounds({0, 0, width, height});
    artwork_->setTransform(lightmorph::Transform3D::scale(scale, scale));
    artwork_->setCenter({width / 2, height * scale / 2 - std::max(0.0, moved)});
    // The sidebar came or went.
    if (std::exchange(beside_, place.beside) != place.beside) {
        if (const auto cell =
                std::dynamic_pointer_cast<HeaderCell>(collection_->cellForItemAtIndexPath({.section = 0, .item = 0}))) {
            cell->setBeside(beside_);
        }
        collection_->collectionViewLayout()->invalidateLayout();
    }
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
    collection_->setFrame({0, 0, size.width, size.height});
    placeArtwork();
}

void PageController::traitCollectionDidChange(const TraitCollection &previous) {
    ViewController::traitCollectionDidChange(previous);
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
    if (needsAccount(address_) && !signedIn_) {
        page_ = {};
        rebuild();
        ContentUnavailableConfiguration empty = ContentUnavailableConfiguration::empty();
        empty.image = symbol("music.note.list", 48);
        empty.text = "Your Library";
        empty.secondaryText = "Sign in to see your songs, albums and playlists.";
        empty.button.configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::ProminentGlass);
        empty.button.configuration.title = "Sign In";
        empty.button.action = [] { Engine::shared().signIn(); };
        setContentUnavailableConfiguration(std::make_shared<ContentUnavailableConfiguration>(empty));
        return;
    }
    if (page_.sections.empty()) {
        setContentUnavailableConfiguration(
            std::make_shared<ContentUnavailableConfiguration>(ContentUnavailableConfiguration::loading())
        );
    }
    Engine::shared().page(address_, [weak = std::weak_ptr(self()), request = ++request_](Page page) {
        if (const auto controller = weak.lock(); controller && controller->request_ == request) {
            controller->show(std::move(page));
        }
    });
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
    if (address_ == "queue" && !page_.sections.empty()) {
        page_.sections[0].title = "Playing Next";
    }
    // Home begins with large cards, as a shop window.
    if (address_ == "home" && !page_.sections.empty() && page_.sections[0].look == Look::Shelf) {
        page_.sections[0].look = Look::Feature;
    }
    if (artwork_) {
        updatePicture();
    }
    updateItems();
    setContentUnavailableConfiguration(nullptr);
    rebuild();
    if (sections_.empty()) {
        const bool found = address_.starts_with("search:") || address_.starts_with("find:");
        ContentUnavailableConfiguration empty =
            found ? ContentUnavailableConfiguration::search(address_.substr(address_.find(':') + 1))
                  : ContentUnavailableConfiguration::empty();
        if (!found) {
            empty.text = address_ == "queue" ? "The Queue Is Empty" : "Nothing Here Yet";
        }
        setContentUnavailableConfiguration(std::make_shared<ContentUnavailableConfiguration>(empty));
    }
}

void PageController::showSearches() {
    ++request_;
    page_ = {};
    setContentUnavailableConfiguration(nullptr);
    if (const auto &items = Engine::shared().searches(); !items.empty()) {
        page_.sections.push_back({"Recently Searched", Look::Mixed, items});
    }
    rebuild();
}

void PageController::showFailure(const std::string &reason) {
    ContentUnavailableConfiguration failure = ContentUnavailableConfiguration::empty();
    failure.image = symbol("exclamationmark.triangle", 44);
    failure.text = "Cannot Load This Page";
    failure.secondaryText = reason;
    failure.button.configuration.title = "Try Again";
    failure.button.action = [weak = std::weak_ptr(self())] {
        if (const auto controller = weak.lock()) {
            controller->load();
        }
    };
    setContentUnavailableConfiguration(std::make_shared<ContentUnavailableConfiguration>(failure));
}

void PageController::rebuild() {
    sections_.clear();
    if (!links_.empty() && isCompact()) {
        sections_.push_back({{}, Look::Links, links_});
    }
    if (hasHeader(address_) && !page_.sections.empty()) {
        sections_.push_back({{}, Look::Header, {Item{}}});
    }
    std::ranges::copy(page_.sections, std::back_inserter(sections_));
    collection_->reloadData();
}

void PageController::stateChanged() {
    const auto &state = Engine::shared().state();
    if (state.signedIn != signedIn_) {
        signedIn_ = state.signedIn;
        if (!address_.empty() && !hasHeader(address_)) {
            load();
        }
        viewWillAppear(false);
    }
    if (state.address != playing_) {
        playing_ = state.address;
        for (const auto &cell : collection_->visibleCells()) {
            if (const auto song = std::dynamic_pointer_cast<SongCell>(cell)) {
                song->updatePlaying();
            }
        }
    }
    if (address_ == "queue" && state.queue != queue_) {
        queue_ = state.queue;
        load();
    }
}

void PageController::open(const Item &item) {
    if (opener_ && !item.isSong()) {
        opener_(item);
        return;
    }
    if (item.isSong()) {
        // A page's own songs follow it.
        const bool own = !address_.empty() && std::ranges::any_of(sections_, [&](const Section &section) {
            return section.look == Look::Songs &&
                   std::ranges::any_of(section.items, [&](const Item &other) { return other.address == item.address; });
        });
        own ? Engine::shared().play(address_, item.address) : Engine::shared().play(item.address);
        return;
    }
    const auto navigation = navigationController();
    if (navigation && item.kind != MusicKindOther) {
        navigation->pushViewController(create(item.address, item.name));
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
        case Look::Header: {
            auto cell = view.dequeueReusableCell<HeaderCell>("header", path);
            std::function<void(bool)> save;
            if (canSave()) {
                save = [weak = std::weak_ptr(self())](bool saved) {
                    if (const auto controller = weak.lock()) {
                        controller->page_.saved = saved;
                        Engine::shared().perform(MusicActionSave, saved, controller->address_);
                    }
                };
            }
            cell->configure(page_, address_, beside_, std::move(save));
            if (shades_ && hasPicture()) {
                cell->setShades(*shades_);
            }
            return cell;
        }
        case Look::Mixed:
        case Look::Songs: {
            auto cell = view.dequeueReusableCell<SongCell>("song", path);
            const bool numbered = address_.find(":album:") != std::string::npos;
            Item shown = item;
            if (section.look == Look::Mixed) {
                shown.subtitle = kindName(item.kind) + (item.subtitle.empty() ? "" : " · " + item.subtitle);
            } else if (numbered && item.subtitle == page_.subtitle) {
                // An album says once whose it is.
                shown.subtitle.clear();
            }
            cell->configure(
                shown, numbered ? path.item + 1 : 0, item.isSong() ? songMenu(item, cell, opening()) : nullptr
            );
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
            cell->configure(item);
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
    // The others show all they have.
    if (section.look == Look::Shelf || section.look == Look::Feature || section.look == Look::Tiles) {
        open = [weak = std::weak_ptr(self()), section] {
            const auto controller = weak.lock();
            if (const auto navigation = controller ? controller->navigationController() : nullptr) {
                navigation->pushViewController(create(section));
            }
        };
    }
    if (address_ == searches) {
        header->configure(section.title, {}, "Clear", [weak = std::weak_ptr(self())] {
            Engine::shared().forgetSearches();
            if (const auto controller = weak.lock()) {
                controller->load();
            }
        });
    } else if (address_ == "queue") {
        header->configure(
            section.title, {}, "Clear", [] { Engine::shared().perform(MusicActionClearUpcoming); }, true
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
    const Item item = section.items[path.item];
    if (opener_ && address_ != "queue") {
        // Of a search.
        Engine::shared().rememberSearch(item);
    }
    open(item);
}

std::shared_ptr<ContextMenuConfiguration> PageController::contextMenuConfigurationForItemsAtIndexPaths(
    CollectionView &, const std::vector<IndexPath> &paths, lightmorph::Point
) {
    if (paths.size() != 1) {
        return nullptr;
    }
    const auto &section = sections_[paths[0].section];
    const auto &item = section.items[paths[0].item];
    if (section.look == Look::Header || section.look == Look::Links || section.look == Look::Categories) {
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
        [item, source, upcoming, open = opening()](const auto &) { return songMenu(item, source, open, upcoming); }
    );
}

void PageController::willPerformPreviewActionForMenuWithConfiguration(
    CollectionView &, const ContextMenuConfiguration &
) {
    if (!previewed_.address.empty()) {
        open(Item(previewed_));
    }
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
    search.searchBar()->setShowsScopeBar(isCompact());
    placeTransport();
}

void PageController::willDismissSearchController(SearchController &search) {
    search.searchBar()->setShowsScopeBar(false);
    placeTransport();
}

// MARK: SearchResultsUpdating

void PageController::updateSearchResults(SearchController &search) {
    if (typing_) {
        typing_->invalidate();
    }
    const std::string text(search.searchBar()->text());
    const bool library = search.searchBar()->selectedScopeButtonIndex() == 1;
    const std::string address = text.empty() ? searches : (library ? "find:" : "search:") + text;
    if (results_->address_ == address) {
        if (text.empty()) {
            // It may have one more.
            results_->load();
        }
        return;
    }
    typing_ = Timer::create(typingDelay, false, [weak = std::weak_ptr(results_), address](Timer &) {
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
    const double width = std::max(1.0, environment.container.effectiveContentSize().width - 2 * margin);
    const double spacing = compact ? 12 : 20;
    const auto one = [](Dimension itemWidth, double height) {
        const CollectionLayoutSize size{itemWidth, Dimension::absolute(height)};
        return CollectionLayoutSection::make(CollectionLayoutGroup::horizontal(
            size, {CollectionLayoutItem::make({Dimension::fractionalWidth(1), Dimension::fractionalHeight(1)})}
        ));
    };
    // As many columns as fit, each as wide as the others.
    const auto grid = [&](double smallest, double proportion, double extra) {
        const double columns = std::max(2.0, std::floor((width + spacing) / (smallest + spacing)));
        const double itemWidth = std::floor((width - spacing * (columns - 1)) / columns);
        const double height = itemWidth * proportion + extra;
        const auto item =
            CollectionLayoutItem::make({Dimension::absolute(itemWidth), Dimension::fractionalHeight(1)});
        const auto group = CollectionLayoutGroup::horizontal(
            {Dimension::fractionalWidth(1), Dimension::absolute(height)},
            std::vector<std::shared_ptr<CollectionLayoutItem>>(size_t(columns), item)
        );
        group->setInterItemSpacing(CollectionLayoutSpacing::fixed(spacing));
        auto result = CollectionLayoutSection::make(group);
        result->setInterGroupSpacing(spacing);
        return result;
    };
    std::shared_ptr<CollectionLayoutSection> result;
    switch (section.look) {
        case Look::Header:
            result = one(
                Dimension::fractionalWidth(1),
                HeaderCell::heightFor(page_, width, beside_, hero().end - collection_->adjustedContentInset().top_)
            );
            break;
        case Look::Songs: {
            const bool numbered = address_.find(":album:") != std::string::npos;
            result = one(Dimension::fractionalWidth(1), numbered ? SongCell::numberedHeight : SongCell::height);
            break;
        }
        case Look::Mixed:
            result = one(Dimension::fractionalWidth(1), SongCell::mixedHeight);
            break;
        case Look::Categories:
            result = grid(compact ? 150 : 180, 0.58, 0);
            break;
        case Look::Grid:
            result = grid(compact ? 150 : 170, 1, CoverCell::textHeight);
            break;
        case Look::Feature: {
            // Tall on a phone, with what it is about over the picture.
            const double side = compact ? 253 : 280;
            result = one(Dimension::absolute(side), compact ? 342 : side);
            break;
        }
        default: {
            const double side = compact ? 160 : 190;
            result = one(Dimension::absolute(side), side + CoverCell::textHeight);
            break;
        }
    }
    if (section.look == Look::Shelf || section.look == Look::Tiles || section.look == Look::Feature) {
        result->setOrthogonalScrollingBehavior(
            CollectionLayoutSectionOrthogonalScrollingBehavior::ContinuousGroupLeadingBoundary
        );
        result->setInterGroupSpacing(spacing);
    }
    result->setContentInsets({0, margin, 0, margin});
    std::vector<std::shared_ptr<CollectionLayoutBoundarySupplementaryItem>> around;
    const auto add = [&](double height, const std::string &kind, RectAlignment edge) {
        around.push_back(CollectionLayoutBoundarySupplementaryItem::make(
            {Dimension::fractionalWidth(1), Dimension::absolute(height)}, kind, edge
        ));
    };
    if (!section.title.empty()) {
        add(SectionHeader::height, CollectionElementKindSectionHeader, RectAlignment::Top);
    }
    if (section.look == Look::Songs && section.title.empty() && (hasHeader(address_) || address_ == "recent")) {
        add(SectionFooter::height, CollectionElementKindSectionFooter, RectAlignment::Bottom);
    }
    result->setBoundarySupplementaryItems(std::move(around));
    return result;
}

} // namespace music
