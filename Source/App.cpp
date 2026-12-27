#include "App.h"
#include "Actions.h"
#include "DevicesController.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Application/WindowScene.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/Presentation/SheetPresentationController.h"
#include "Morphglass/Controllers/RoutePickerController/RoutePickerController.h"
#include "Morphglass/Controllers/TabBarController/TabBarController.h"
#include "PageController.h"
#include "PlayerController.h"
#include "Settings.h"
#include "SignInController.h"
#include "Transport.h"
#include "Updates.h"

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
constexpr Place podcasts{"library:podcasts", "Podcasts", "mic", nullptr};
constexpr Place playlists{"library:playlists", "Playlists", "music.note.list", nullptr};
constexpr Place history{"recent", "Recently Played", "clock", nullptr};

class App final : public TabBarController, public TabBarControllerDelegate {
    protected:
    void viewDidLoad() override {
        TabBarController::viewDidLoad();
        view()->setBackgroundColor(Color::systemBackground());
        const auto weak = std::weak_ptr(self());
        home_ = tab(home);
        new_ = tab(fresh);
        radio_ = tab(radio);
        recent_ = std::make_shared<Tab>(recent.name, symbol(recent.symbol), recent.address, [](Tab &) {
            std::vector<Item> links;
            for (const auto &place : {playlists, artists, albums, songs, podcasts, history}) {
                Item link;
                link.address = place.address;
                link.name = place.name;
                link.cover = place.symbol;
                link.kind = MusicKindPlaylist;
                links.push_back(link);
            }
            return makeNavigation(PageController::create(recent.address, "Library", links));
        });
        podcasts_ = tab(podcasts);
        library_ = std::make_shared<TabGroup>(
            "Library",
            symbol("rectangle.stack.fill"),
            "group:library",
            std::vector{recent_, tab(artists), tab(albums), tab(songs), podcasts_, tab(history)}
        );
        search_ = std::make_shared<SearchTab>([](Tab &) { return makeNavigation(PageController::createSearch()); });
        setMode(TabBarControllerMode::TabSidebar);
        setDelegate(self());
        setTabBarMinimizeBehavior(TabBarMinimizeBehavior::OnScrollDown);
        setPlaylists({});
        setSelectedTab(home_);

        Transport::Handlers handlers;
        handlers.openPlayer = [weak](PlayerMode mode) { weak.lock()->openPlayer(mode); };
        handlers.openRoutes = [weak](const std::shared_ptr<View> &source) { weak.lock()->openRoutes(source); };
        handlers.open = [weak](const Item &item) { weak.lock()->open(item); };
        transport_ = Transport::create(handlers);
        setBottomAccessory(std::make_shared<TabAccessory>(transport_));

        KeyCommand space;
        space.key = Key::Space;
        space.modifiers = 0;
        space.title = "Play or Pause";
        space.handler = [] { Engine::shared().perform(MusicActionToggle); };
        addKeyCommand(space);
        KeyCommand settings;
        settings.input = ",";
        settings.title = "Settings…";
        settings.handler = [] { showSettings(); };
        addKeyCommand(settings);

        shell().front = [weak] { return weak.lock()->front(); };
        shell().open = [weak](const Item &item) { weak.lock()->openFromAnywhere(item); };
        shell().transport = [weak] { return weak.lock()->transportPoint(); };
        Engine::shared().setSigningIn([weak](const std::string &cookies) {
            weak.lock()->front()->present(SignInController::create(cookies));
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
        if (!std::exchange(watches_, true)) {
            watchForUpdates(*view()->window());
        }
    }

    void traitCollectionDidChange(const TraitCollection &previous) override {
        TabBarController::traitCollectionDidChange(previous);
        if (home_ && previous.horizontalSizeClass != traitCollection().horizontalSizeClass) {
            adapt();
        }
    }

    // shortcut: Morphglass centers the accessory in the window, under the sidebar; remove this once it centers
    // it in what the sidebar leaves.
    void viewWillLayoutSubviews() override {
        const auto placeTransport = [this] {
            const auto page = selectedViewController();
            if (!transport_ || !page || traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular) {
                return;
            }
            const auto safe = page->view()->safeAreaInsets();
            const double room = view()->bounds().size.width - safe.left - safe.right;
            transport_->setRoom(room - 2 * transportMargin);
            const auto glass = transport_->superview()->superview();
            glass->setCenter({safe.left + room / 2, glass->center().y});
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
        const auto navigation = std::dynamic_pointer_cast<NavigationController>(selectedViewController());
        const auto window = view()->window();
        if (!navigation || !window) {
            return;
        }
        // shortcut: the bar's glass stays where it was while an animation moves the bar's buttons, so it is told of
        // each frame; remove this once Morphglass takes it along.
        const auto follow = [bar = navigation->navigationBar()] { bar->setNeedsAnimationUpdate(); };
        const auto frames = window->windowScene()->createUpdateLink([follow](const UpdateInfo &) { follow(); });
        // The page goes along with the glass of the sidebar, which takes this long.
        View::animateSpring(0.5, 0, 0, 0, {}, [this] { view()->layoutIfNeeded(); }, [follow, frames](bool) { follow(); });
    }

    private:
    static constexpr double transportMargin = 20;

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
            place.name, symbol(place.symbol), place.address, [name = std::string(place.name)](Tab &tab) {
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
        // The window of a computer is not black, as a phone's screen is: only what fills the screen is.
        TraitCollection ground;
        if (traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Mac) {
            ground.userInterfaceLevel = UserInterfaceLevel::Elevated;
        }
        setTraitOverrides(ground);
    }

    void setPlaylists(const std::vector<Item> &items) {
        // Those that stay keep where they were.
        const auto before = playlists_ ? playlists_->children() : std::vector<std::shared_ptr<Tab>>();
        std::vector<std::shared_ptr<Tab>> children{
            before.empty() ? std::make_shared<Tab>(
                                 "All Playlists", symbol("square.grid.2x2"), playlists.address,
                                 [](Tab &tab) {
                                     return makeNavigation(PageController::create(tab.identifier(), "Playlists"));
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
        playlists_ = std::make_shared<TabGroup>("Playlists", symbol(playlists.symbol), "group:playlists", children);
        playlists_->setHidden(traitCollection().horizontalSizeClass != UserInterfaceSizeClass::Regular);
        setTabs({search_, home_, new_, radio_, library_, playlists_});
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
        if (state.library != hasLibrary_ || state.youtube != youtube_) {
            hasLibrary_ = state.library;
            youtube_ = state.youtube;
            // YouTube Music has none that can be kept here.
            if (youtube_ && selectedTab() == podcasts_) {
                setSelectedTab(home_);
            }
            podcasts_->setHidden(youtube_);
            setPlaylists({});
            Engine::shared().setPlaylists({});
            if (hasLibrary_) {
                readPlaylists();
            }
        }
        if (const auto &change = Engine::shared().change(); change.count != change_) {
            change_ = change.count;
            if (change.address != "liked") {
                setPlaylists(Engine::shared().playlists());
                readPlaylists();
            }
        }
        if (state.error != error_) {
            error_ = state.error;
            if (!error_.empty()) {
                showProblem("Cannot Play", error_);
            }
        }
    }

    void readPlaylists() {
        Engine::shared().page(playlists.address, [weak = std::weak_ptr(self()), youtube = youtube_](Page page) {
            const auto app = weak.lock();
            if (app && app->hasLibrary_ && app->youtube_ == youtube && page.error.empty()) {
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

    void openPlayer(PlayerMode mode) {
        if (Engine::shared().state().address.empty()) {
            return;
        }
        const auto weak = std::weak_ptr(self());
        present(PlayerController::create(
            mode,
            [weak]() -> std::shared_ptr<View> {
                const auto app = weak.lock();
                return app ? app->transport_->zoomSource() : nullptr;
            },
            [weak](const std::shared_ptr<View> &source) { weak.lock()->openRoutes(source); },
            [weak](const Item &item) {
                weak.lock()->openFromAnywhere(item);
            }
        ));
    }

    void openRoutes(const std::shared_ptr<View> &source) {
        Engine::shared().page("devices", [weak = std::weak_ptr(self()), source](Page page) {
            const auto app = weak.lock();
            if (!app || page.sections.empty()) {
                return;
            }
            const auto front = app->front();
            if (isOnDesktop()) {
                const auto devices = DevicesController::create(std::move(page.sections[0].items), source);
                // Over the player, whose picture is dark.
                if (front != app) {
                    devices->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
                }
                front->present(devices);
                return;
            }
            const auto &state = Engine::shared().state();
            std::vector<AudioRoute> routes;
            std::vector<std::string> devices;
            size_t selected = 0;
            for (const auto &item : page.sections[0].items) {
                if (item.enabled) {
                    selected = routes.size();
                }
                routes.push_back({item.name, symbol(deviceSymbol(item.subtitle), 20), std::nullopt, state.volume});
                devices.push_back(item.address);
            }
            const auto picker = RoutePickerController::create(routes, selected);
            picker->setSourceView(source);
            closeWithEscape(*picker);
            picker->setPlaying(state.playing);
            picker->setSelectionHandler([devices](size_t index) {
                Engine::shared().perform(MusicActionDevice, 0, devices[index]);
            });
            picker->setVolumeHandler([](size_t, double volume) {
                Engine::shared().perform(MusicActionVolume, volume);
            });
            const auto show = [app, front, picker, title = state.title, artist = state.artist](
                                  std::shared_ptr<const Image> image
                              ) {
                picker->setNowPlaying(std::move(image), title.empty() ? "Not Playing" : title, artist);
                Engine::shared().observe(picker, [raw = picker.get()] {
                    const auto &state = Engine::shared().state();
                    raw->setPlaying(state.playing);
                    if (state.error.empty()) {
                        return;
                    }
                    // The one that was chosen did not answer: back to the one that sounds.
                    const auto &name = state.device.empty() ? "This Device" : state.device;
                    const auto routes = raw->routes();
                    const auto at = std::ranges::find(routes, name, &AudioRoute::name);
                    if (at != routes.end()) {
                        raw->setRoutes(routes, size_t(at - routes.begin()));
                    }
                });
                if (front != app) {
                    picker->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
                }
                front->present(picker);
            };
            state.cover.empty() ? show(nullptr) : Engine::shared().picture(state.cover, show);
        });
    }

    std::shared_ptr<Tab> home_;
    std::shared_ptr<Tab> new_;
    std::shared_ptr<Tab> radio_;
    std::shared_ptr<Tab> recent_;
    std::shared_ptr<Tab> podcasts_;
    std::shared_ptr<TabGroup> library_;
    std::shared_ptr<TabGroup> playlists_;
    std::shared_ptr<SearchTab> search_;
    std::shared_ptr<Transport> transport_;
    std::string error_;
    bool hasLibrary_ = false;
    bool youtube_ = false;
    unsigned change_ = 0;
    bool watches_ = false;
};
} // namespace

Shell &shell() {
    static Shell shell;
    return shell;
}

bool isOnDesktop() {
    return shell().front()->traitCollection().userInterfaceIdiom == UserInterfaceIdiom::Mac;
}

std::shared_ptr<ViewController> makeApp() {
    AsyncImageView::setLoader([](const std::string &url, AsyncImageView::Completion completion) {
        Engine::shared().picture(url, std::move(completion));
    });
    return std::make_shared<App>();
}

} // namespace music
