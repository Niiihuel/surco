#include "App.h"
#include "Actions.h"
#include "DevicesController.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/Presentation/SheetPresentationController.h"
#include "Morphglass/Controllers/RoutePickerController/RoutePickerController.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "Morphglass/Gestures/TapGestureRecognizer/TapGestureRecognizer.h"
#include "News.h"
#include "PageController.h"
#include "PlayerController.h"
#include "Settings.h"
#include "Sidebar.h"
#include "Services.h"
#include "SignInController.h"
#include "Transport.h"
#include "Updates.h"
#include "Welcome.h"
#include "Words.h"

using namespace morphglass;

namespace music {
namespace {

struct Place {
    const char *address;
    const char *name;
    // In the sidebar and among the library's links; the bar has the filled one, if there is one.
    const char *symbol;
    const char *filled;
};

constexpr Place home{"home", "Home", "house", "house.fill"};
constexpr Place fresh{"new", "New", "square.grid.2x2", "square.grid.2x2.fill"};
constexpr Place radio{"radio", "Radio", "dot.radiowaves.left.and.right", nullptr};
constexpr Place recent{"library", "Recently Added", "clock", nullptr};
constexpr Place artists{"library:artists", "Artists", "music.mic", nullptr};
constexpr Place albums{"library:albums", "Albums", "rectangle.stack", nullptr};
constexpr Place songs{"liked", "Songs", "music.note", nullptr};
constexpr Place playlists{"library:playlists", "Playlists", "music.note.list", nullptr};
constexpr Place history{"recent", "Recently Played", "clock", nullptr};
constexpr Place downloads{"downloads", "Downloads", "arrow.down.circle", nullptr};

class App final : public TabBarController, public TabBarControllerDelegate {
    protected:
    void viewDidLoad() override {
        TabBarController::viewDidLoad();
        view()->setBackgroundColor(Color::systemBackground());
        const auto weak = std::weak_ptr(self());
        // The pages ask it what they are on.
        shell().front = [weak] { return weak.lock()->front(); };
        home_ = tab(home);
        new_ = tab(fresh);
        radio_ = tab(radio);
        recent_ = std::make_shared<Tab>(tr(recent.name), symbol(recent.symbol), recent.address, [](Tab &) {
            std::vector<Item> links;
            for (const auto &place : {playlists, artists, albums, songs, history, downloads}) {
                Item link;
                link.address = place.address;
                link.name = tr(place.name);
                link.cover = place.symbol;
                link.kind = MusicKindPlaylist;
                links.push_back(link);
            }
            return makeNavigation(PageController::create(recent.address, tr("Library"), links));
        });
        library_ = std::make_shared<TabGroup>(
            tr("Library"),
            symbol("rectangle.stack.fill"),
            "group:library",
            std::vector{recent_, tab(artists), tab(albums), tab(songs), tab(history), tab(downloads)}
        );
        search_ = std::make_shared<SearchTab>([](Tab &) { return makeNavigation(PageController::createSearch()); });
        search_->setTitle(tr("Search"));
        settings_ = std::make_shared<Tab>(tr("Settings"), symbol("gearshape"), "settings", [](Tab &) {
            return makeNavigation(makeSettings());
        });
        setMode(TabBarControllerMode::TabSidebar);
        setDelegate(self());
        setTabBarMinimizeBehavior(TabBarMinimizeBehavior::WhileScrollingDown);
        setPlaylists({});
        setSelectedTab(home_);

        Transport::Handlers handlers;
        handlers.openPlayer = [weak](PlayerMode mode) { weak.lock()->openPlayer(mode); };
        handlers.openRoutes = [weak](const std::shared_ptr<View> &source) { weak.lock()->openRoutes(source); };
        handlers.open = [weak](const Item &item) { weak.lock()->open(item); };
        transport_ = Transport::create(handlers);
        if (isOnTelevision()) {
            // Its pages have what plays in their bar, where a remote gets to it, and what leads to the sidebar in place of
            // the tabs. That is one of its own.
            setSidebarHidden(true);
            setTabBarHidden(true);
            shell().sidebar = [weak] { weak.lock()->openSidebar(); };
            KeyCommand left;
            left.key = Key::Left;
            left.modifiers = 0;
            left.handler = [weak] {
                const auto app = weak.lock();
                // From the first of a row there is nothing else at that side.
                if (!app->view()->window()->focusSystem().moveFocus(FocusHeading::Left) && app->front() == app) {
                    app->openSidebar();
                }
            };
            addKeyCommand(left);
            KeyCommand right;
            right.key = Key::Right;
            right.modifiers = 0;
            right.handler = [weak] {
                const auto app = weak.lock();
                auto &focus = app->view()->window()->focusSystem();
                const auto song = std::dynamic_pointer_cast<SongCell>(focus.focusedView());
                if (!focus.moveFocus(FocusHeading::Right) && song && app->front() == app) {
                    song->showMenu();
                }
            };
            addKeyCommand(right);
            KeyCommand play;
            play.key = Key::PlayPause;
            play.modifiers = 0;
            play.handler = [] { Engine::shared().perform(MusicActionToggle); };
            addKeyCommand(play);
        } else {
            setBottomAccessory(std::make_shared<TabAccessory>(transport_));
        }

        if (isOnDesktop()) {
            const auto click = std::make_shared<TapGestureRecognizer>();
            click->setCancelsPointersInView(false);
            click->setSimultaneousRecognition([](const auto &) { return true; });
            click->addTarget(self(), &App::clicked);
            view()->addGestureRecognizer(click);
        }

        KeyCommand space;
        space.key = Key::Space;
        space.modifiers = 0;
        space.title = tr("Play or Pause");
        space.handler = [] { Engine::shared().perform(MusicActionToggle); };
        addKeyCommand(space);
        KeyCommand settings;
        settings.input = ",";
        settings.title = tr("Settings…");
        settings.handler = [weak] { weak.lock()->openSettings(); };
        addKeyCommand(settings);

        shell().settings = [weak] { weak.lock()->openSettings(); };
        shell().player = [weak] { weak.lock()->openPlayer(PlayerMode::Cover); };
        shell().open = [weak](const Item &item) { weak.lock()->openFromAnywhere(item); };
        shell().transport = [weak] { return weak.lock()->transportPoint(); };
        Engine::shared().setSigningIn([weak](const std::string &login) {
            weak.lock()->front()->present(SignInController::create(login));
        });
        Engine::shared().observe(self(), [weak] { weak.lock()->stateChanged(); });
        stateChanged();
        adapt();
    }

    void viewWillAppear(bool animated) override {
        TabBarController::viewWillAppear(animated);
        // What it presents too.
        view()->window()->setTintColor(accentColor());
        updateAppearance();
        adapt();
    }

    void viewDidAppear(bool animated) override {
        TabBarController::viewDidAppear(animated);
        if (std::exchange(watches_, true)) {
            return;
        }
        // The window that appears for the first time is still hidden here, and presents nothing until it is not.
        view()->window()->eventDispatcher()->addTimer(Timer::create(0, false, [weak = std::weak_ptr(self())](Timer &) {
            const auto app = weak.lock();
            if (!app) {
                return;
            }
            const auto watch = [weak] {
                const auto app = weak.lock();
                if (const auto window = app ? app->view()->window() : nullptr) {
                    watchForUpdates(*window);
                    watchForNews(*window);
                }
            };
            if (!Engine::shared().settings().welcomed) {
                welcome(app, watch);
                return;
            }
            watch();
            if (isOnTelevision()) {
                // Who it is for, where there is more than one to choose from.
                Engine::shared().page("accounts", [](const Page &page) {
                    if (!page.sections.empty() && std::ranges::count_if(page.sections[0].items, &Item::enabled) > 1) {
                        showServices();
                    }
                });
            }
        }));
    }

    void traitCollectionDidChange(const TraitCollection &previous) override {
        TabBarController::traitCollectionDidChange(previous);
        if (previous.userInterfaceStyle != traitCollection().userInterfaceStyle) {
            setNeedsStatusBarAppearanceUpdate();
        }
        if (home_ && (previous.horizontalSizeClass != traitCollection().horizontalSizeClass ||
                      previous.verticalSizeClass != traitCollection().verticalSizeClass)) {
            adapt();
        }
    }

    void viewWillLayoutSubviews() override {
        const auto placeTransport = [this] {
            const auto page = selectedViewController();
            if (!transport_ || !page || traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular) {
                return;
            }
            const auto safe = page->view()->safeAreaInsets();
            const double room = view()->bounds().size.width - safe.left - safe.right;
            transport_->setRoom(room - 2 * transportMargin);
        };
        placeTransport();
        TabBarController::viewWillLayoutSubviews();
        placeTransport();
    }

    void didSelectTab(TabBarController &, const std::shared_ptr<Tab> &, const std::shared_ptr<Tab> &) override {
        view()->setNeedsLayout();
    }

    DropOperation operationForAcceptingItems(
        TabBarController &, const std::shared_ptr<Tab> &tab, const DragSession &session
    ) override {
        return playlistThatTakes(session, *tab) ? DropOperation::Copy : DropOperation::Cancel;
    }

    // Its picture, that lets the playlists be read.
    std::shared_ptr<View> viewForDraggedItem(TabBarController &, const DragItem &dragged) override {
        const auto *item = std::any_cast<Item>(&dragged.localObject);
        if (!item) {
            return nullptr;
        }
        const auto cover = makeCover(6);
        cover->setBounds({0, 0, 36, 36});
        cover->setURL(smallCover(item->cover));
        return cover;
    }

    void acceptItems(TabBarController &, const std::shared_ptr<Tab> &tab, const DragSession &session) override {
        if (const auto playlist = playlistThatTakes(session, *tab)) {
            addToPlaylist(*draggedItem(session), *playlist);
        }
    }

    void sidebarVisibilityDidChange(TabBarController &) override {
        view()->setNeedsLayout();
    }

    private:
    static constexpr double transportMargin = 20;
    // The seconds without a remote after which the player comes back, and between two looks at it.
    static constexpr double idleTime = 30;
    static constexpr double idleStep = 5;

    // Nothing if it comes from another application.
    static const Item *draggedItem(const DragSession &session) {
        return session.items().empty() ? nullptr : std::any_cast<Item>(&session.items().front().localObject);
    }

    // The one of the tab, if it can be changed and is not what is dragged.
    static std::optional<Item> playlistThatTakes(const DragSession &session, const Tab &tab) {
        const auto *item = draggedItem(session);
        const auto &playlists = Engine::shared().playlists();
        const auto playlist = std::ranges::find(playlists, tab.identifier(), &Item::address);
        return item && playlist != playlists.end() && playlist->enabled && playlist->address != item->address
                   ? std::optional(*playlist)
                   : std::nullopt;
    }

    std::shared_ptr<App> self() {
        return std::static_pointer_cast<App>(shared_from_this());
    }

    static std::shared_ptr<Tab> tab(const Place &place) {
        return std::make_shared<Tab>(
            tr(place.name), symbol(place.symbol), place.address, [name = std::string(tr(place.name))](Tab &tab) {
                return makeNavigation(PageController::create(tab.identifier(), name));
            }
        );
    }

    // The bar has filled symbols, and no room for the playlists, which are among the library's links.
    void adapt() {
        const bool compact = traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular;
        home_->setImage(symbol(compact ? home.filled : home.symbol));
        new_->setImage(symbol(compact ? fresh.filled : fresh.symbol));
        playlists_->setHidden(compact);
        // The window of a computer is not black, as a phone's screen is: only what fills the screen is. Nor is a television.
        TraitCollection ground;
        if (traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Mac || isOnTelevision()) {
            ground.userInterfaceLevel = UserInterfaceLevel::Elevated;
        }
        // The pages of an Apple TV do not slide: one fades into the other, which the kit does for whoever asks for it.
        ground.accessibilityPrefersCrossFadeTransitions = isOnTelevision();
        // A phone on its side has the tabs in one row at the top, as a tablet does. At the bottom, with the player over
        // them, they would take a third of the height.
        const auto window = view()->window();
        if (window && window->traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Phone &&
            window->traitCollection().verticalSizeClass == UserInterfaceSizeClass::Compact) {
            ground.userInterfaceIdiom = UserInterfaceIdiom::Pad;
            ground.horizontalSizeClass = UserInterfaceSizeClass::Regular;
            setSidebarHidden(true);
        }
        // On a phone, and in a window as narrow, they are a sheet.
        const bool phone = window && window->traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Phone;
        settings_->setHidden(!isOnTelevision() && (compact || phone));
        if (settings_->isHidden() && selectedTab() == settings_) {
            setSelectedTab(home_);
        }
        setTraitOverrides(ground);
    }

    void setPlaylists(const std::vector<Item> &items) {
        // Those that stay keep where they were.
        const auto before = playlists_ ? playlists_->children() : std::vector<std::shared_ptr<Tab>>();
        std::vector<std::shared_ptr<Tab>> children{
            before.empty() ? std::make_shared<Tab>(
                                 tr("All Playlists"), symbol("square.grid.2x2"), playlists.address,
                                 [](Tab &tab) {
                                     return makeNavigation(PageController::create(tab.identifier(), tr("Playlists")));
                                 }
                             )
                           : before.front()
        };
        for (const auto &item : items) {
            if (const auto same = std::ranges::find(before, item.address, &Tab::identifier); same != before.end()) {
                (*same)->setTitle(item.name);
                children.push_back(*same);
                continue;
            }
            children.push_back(std::make_shared<Tab>(
                item.name, symbol(playlists.symbol), item.address, [name = item.name](Tab &tab) {
                    return makeNavigation(PageController::create(tab.identifier(), name));
                }
            ));
        }
        if (playlists_ && children == before) {
            return;
        }
        const auto has = [selected = selectedTab()](const auto &tabs) {
            return std::ranges::find(tabs, selected) != tabs.end();
        };
        if (has(before) && !has(children)) {
            setSelectedTab(children.front());
        }
        playlists_ = std::make_shared<TabGroup>(tr("Playlists"), symbol(playlists.symbol), "group:playlists", children);
        playlists_->setHidden(traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular);
        setTabs({search_, home_, new_, radio_, settings_, library_, playlists_});
    }

    // Of what it presents too.
    void updateAppearance() {
        const auto window = view()->window();
        const auto style = Engine::shared().settings().appearance;
        if (window && window->overrideUserInterfaceStyle() != style) {
            window->setOverrideUserInterfaceStyle(style);
        }
    }

    void stateChanged() {
        updateAppearance();
        const auto &state = Engine::shared().state();
        if (waitsForSong_ && !state.address.empty()) {
            waitsForSong_ = false;
            openPlayer(PlayerMode::Cover);
        }
        watchIdle(isOnTelevision() && state.playing);
        if (state.library != hasLibrary_ || state.service != service_) {
            hasLibrary_ = state.library;
            service_ = state.service;
            setPlaylists({});
            Engine::shared().setPlaylists({});
            if (hasLibrary_) {
                if (isOnTelevision()) {
                    // The first song would wait for all of it.
                    Engine::shared().perform(MusicActionPrepare);
                }
                readPlaylists();
            }
        }
        if (const auto &change = Engine::shared().change(); change.count != change_) {
            change_ = change.count;
            if (hasLibrary_ && change.address != "liked" && change.address != "local" &&
                change.address != "downloads" && !isLocal(change.address)) {
                setPlaylists(Engine::shared().playlists());
                readPlaylists();
            }
        }
        if (state.error != error_) {
            error_ = state.error;
            if (!error_.empty()) {
                showProblem(tr("Cannot Play"), error_);
            }
        }
    }

    // While something plays, pages where nobody does anything give their place to the player.
    void watchIdle(bool watches) {
        const auto window = view()->window();
        if (!watches || !window) {
            if (idle_) {
                std::exchange(idle_, nullptr)->invalidate();
            }
            return;
        }
        if (idle_) {
            return;
        }
        quiet_ = 0;
        idle_ = Timer::create(idleStep, true, [weak = std::weak_ptr(self())](Timer &) {
            const auto app = weak.lock();
            const auto window = app ? app->view()->window() : nullptr;
            if (!window) {
                return;
            }
            // shortcut: what a remote does is known by what it leaves focused; ask the kit for its last key once it tells.
            const auto focused = window->focusSystem().focusedView();
            const bool same = app->idleFocus_.lock() == focused;
            app->idleFocus_ = focused;
            // Neither over a menu nor over what somebody writes.
            const bool rests = same && app->front() == app && !window->firstResponder() &&
                               (!focused || focused->isDescendantOfView(app->view()));
            app->quiet_ = rests ? app->quiet_ + idleStep : 0;
            if (app->quiet_ >= idleTime) {
                app->quiet_ = 0;
                app->openPlayer(PlayerMode::Cover);
            }
        });
        window->eventDispatcher()->addTimer(idle_);
    }

    void readPlaylists() {
        Engine::shared().page(playlists.address, [weak = std::weak_ptr(self()), service = service_](Page page) {
            const auto app = weak.lock();
            if (app && app->hasLibrary_ && app->service_ == service && page.error.empty()) {
                auto items = page.sections.empty() ? std::vector<Item>() : std::move(page.sections[0].items);
                app->setPlaylists(items);
                Engine::shared().setPlaylists(std::move(items));
            }
        });
    }

    // What is over everything else.
    std::shared_ptr<ViewController> front() {
        std::shared_ptr<ViewController> controller = self();
        while (const auto next = controller->presentedViewController()) {
            controller = next;
        }
        return controller;
    }

    void openFromAnywhere(const Item &item) {
        if (presentedViewController()) {
            dismiss();
        }
        open(item);
    }

    std::optional<lightmorph::Point> transportPoint() {
        for (auto next = presentedViewController(); next; next = next->presentedViewController()) {
            if (std::dynamic_pointer_cast<PlayerController>(next)) {
                return std::nullopt;
            }
        }
        const auto size = transport_->bounds().size;
        return transport_->convertPointToView({size.width / 2, 0}, view());
    }

    void open(const Item &item) {
        if (const auto navigation = std::dynamic_pointer_cast<NavigationController>(selectedViewController())) {
            navigation->pushViewController(PageController::create(item.address, item.name));
        }
    }

    void openSidebar() {
        const auto weak = std::weak_ptr(self());
        present(makeSidebar(tabs(), selectedTab(), [weak](const std::shared_ptr<Tab> &tab) { weak.lock()->go(tab); }), false);
    }

    void openSettings() {
        if (settings_->isHidden()) {
            showSettings();
            return;
        }
        if (presentedViewController()) {
            dismiss();
        }
        isOnTelevision() ? go(settings_) : setSelectedTab(settings_);
    }

    // Of a television, to another part of the app or to where this one begins.
    void go(const std::shared_ptr<Tab> &tab) {
        const auto navigation = std::dynamic_pointer_cast<NavigationController>(selectedViewController());
        if (tab == selectedTab()) {
            if (navigation) {
                navigation->popToRootViewController();
            }
            return;
        }
        setSelectedTab(tab);
        // As the tabs of an Apple TV: it comes from a side while it appears. The colors of a playlist reach the sides, and
        // only appear. What cannot be seen has no remote.
        const auto page = selectedViewController()->view();
        const double beside = hasHeader(tab->identifier()) ? 0 : 113;
        View::performWithoutAnimation([&] {
            page->setAlpha(0.02);
            page->setTransform(lightmorph::Transform3D::translation(beside, 0, 0));
        });
        View::animate(0.37, [&] { page->setAlpha(1); });
        View::animateSpring(0.628, -1.0 / 3, 0, 0, {}, [&] { page->setTransform({}); });
    }

    void openPlayer(PlayerMode mode) {
        if (Engine::shared().state().address.empty()) {
            // On a television the first song that is chosen opens it, once it is known.
            waitsForSong_ = isOnTelevision();
            return;
        }
        if (const auto writing = view()->window()->firstResponder()) {
            // The player covers the search field: neither the keyboard nor the keys are for it any more.
            writing->resignFirstResponder();
        }
        const auto weak = std::weak_ptr(self());
        present(PlayerController::create(
            mode,
            [weak]() -> std::shared_ptr<Transport> {
                const auto app = weak.lock();
                return app ? app->transport_ : nullptr;
            },
            [weak](const std::shared_ptr<View> &source) { weak.lock()->openRoutes(source); },
            [weak](const Item &item) {
                weak.lock()->openFromAnywhere(item);
            }
        ));
    }

    // A click beside the field that is written in leaves it, and with it a search without words. A button of its bar does
    // not: the bar would move under the menu of that button.
    void clicked(GestureRecognizer &click) {
        const auto window = view()->window();
        const auto field = window ? std::dynamic_pointer_cast<View>(window->firstResponder()) : nullptr;
        if (!field || !window->windowScene()->textInput()) {
            return;
        }
        const auto place = click.locationInView(field);
        const auto size = field->bounds().size;
        if (place && (place->x < 0 || place->y < 0 || place->x > size.width || place->y > size.height)) {
            const auto at = click.locationInView(window);
            bool button = false;
            for (auto view = at ? window->hitTest(*at) : nullptr; view; view = view->superview()) {
                button = button || std::dynamic_pointer_cast<Button>(view);
                if (button && std::dynamic_pointer_cast<NavigationBar>(view)) {
                    return;
                }
            }
            field->resignFirstResponder();
        }
    }

    void openRoutes(const std::shared_ptr<View> &source) {
        const auto front = this->front();
        // Over the player, whose picture is dark.
        const bool dark = front.get() != this;
        if (isOnDesktop()) {
            const auto devices = DevicesController::create(source);
            if (dark) {
                devices->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
            }
            front->present(devices);
            return;
        }
        if (Engine::shared().showRoutes()) {
            return;
        }
        const auto &state = Engine::shared().state();
        const auto picker = RoutePickerController::create(
            {AudioRoute{tr("This Device"), symbol("iphone", 20), std::nullopt, state.volume}}, 0
        );
        picker->setSourceView(source);
        closeWithEscape(*picker);
        picker->setPlaying(state.playing);
        picker->setVolumeHandler([](size_t, double volume) { Engine::shared().perform(MusicActionVolume, volume); });
        const auto show = [front, picker, dark, title = state.heading(), artist = state.artist](
                              std::shared_ptr<const Image> image
                          ) {
            picker->setNowPlaying(std::move(image), title, artist);
            Engine::shared().observe(picker, [raw = picker.get()] { raw->setPlaying(Engine::shared().state().playing); });
            if (dark) {
                picker->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
            }
            front->present(picker);
        };
        state.cover.empty() ? show(nullptr) : Engine::shared().picture(state.cover, show);
    }

    std::shared_ptr<Tab> home_;
    std::shared_ptr<Tab> new_;
    std::shared_ptr<Tab> radio_;
    std::shared_ptr<Tab> recent_;
    std::shared_ptr<TabGroup> library_;
    std::shared_ptr<TabGroup> playlists_;
    std::shared_ptr<SearchTab> search_;
    std::shared_ptr<Tab> settings_;
    std::shared_ptr<Transport> transport_;
    std::string error_;
    bool hasLibrary_ = false;
    std::string service_ = Engine::shared().state().service;
    bool waitsForSong_ = false;
    unsigned change_ = 0;
    bool watches_ = false;
    std::shared_ptr<Timer> idle_;
    std::weak_ptr<View> idleFocus_;
    double quiet_ = 0;
};
} // namespace

Shell &shell() {
    static Shell shell;
    return shell;
}

bool isOnDesktop() {
    return shell().front()->traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Mac;
}

bool isOnTelevision() {
    return shell().television || shell().front()->traitCollection().userInterfaceIdiom == UserInterfaceIdiom::TV;
}

double pageScale() {
    return isOnTelevision() ? 1.6 : 1;
}

std::shared_ptr<ViewController> makeApp() {
    AsyncImageView::setLoader([](const std::string &url, AsyncImageView::Completion completion) {
        Engine::shared().picture(url, std::move(completion));
    });
    return std::make_shared<App>();
}

} // namespace music
