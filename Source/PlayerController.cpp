#include "PlayerController.h"
#include "Actions.h"
#include "App.h"
#include "Morphglass/Interactions/ToolTipInteraction/ToolTipInteraction.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Controllers/AlertController/AlertController.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Notice.h"
#include "PageController.h"
#include "PlayerTransition.h"
#include "Transport.h"
#include "Words.h"
#include <algorithm>
#include <cstdio>

using namespace morphglass;

namespace music {
namespace {
// A symbol alone, over a capsule of the color of the words while it is chosen.
void setChosen(const std::shared_ptr<Button> &button, const char *name, bool chosen, bool filled, const Shades &shades) {
    ButtonConfiguration configuration;
    configuration.style = chosen || filled ? ButtonConfiguration::Style::Filled : ButtonConfiguration::Style::Plain;
    configuration.cornerRadius = ButtonConfiguration::capsule;
    configuration.image = symbol(name, filled ? 16 : 20);
    configuration.contentInsets = {};
    configuration.foregroundColor = chosen ? shades.back : shades.front.withAlphaComponent(filled ? 1 : 0.7f);
    if (chosen || filled) {
        configuration.backgroundColor = shades.front.withAlphaComponent(chosen ? 0.75f : 0.13f);
    }
    button->setConfiguration(configuration);
    button->setSelected(chosen);
}

// Measured on a recording of an iPhone: how long the controls stay over the words, and how far down they go.
constexpr double patience = 4;
// The seconds of music without the remote after which a television asks, those that it waits for an answer, and between
// two looks.
constexpr double companyTime = 3 * 60 * 60;
constexpr double answerTime = 2 * 60;
constexpr double companyStep = 30;
constexpr double awayDistance = 70;

// What leaves goes at once and a bit down, and what comes rises to its place after it.
void turn(const std::shared_ptr<View> &view, bool shows, bool animated, std::function<void(bool)> done = {}) {
    view->setUserInteractionEnabled(shows);
    const auto below = lightmorph::Transform3D::translation(0, 14, 0);
    const auto changes = [&] {
        view->setAlpha(shows ? 1 : 0);
        view->setTransform(shows ? lightmorph::Transform3D{} : below);
    };
    if (!animated) {
        changes();
        if (done) {
            done(true);
        }
        return;
    }
    if (shows) {
        View::performWithoutAnimation([&] { view->setTransform(below); });
    }
    View::animate(shows ? 0.3 : 0.15, shows ? 0.15 : 0, {}, changes, std::move(done));
}

// How far each press of a remote goes along the song, in milliseconds.
constexpr double seekStep = 10000;

class Seeker final : public Control {
    public:
    std::function<void(bool)> focusChanged;

    // The line itself grows, in place of a plate behind it.
    std::optional<FocusEffect> focusEffect() const override {
        return std::nullopt;
    }
    void focusDidChange(bool focused) override {
        Control::focusDidChange(focused);
        focusChanged(focused);
    }
};

// Not its frame, which its transform is part of.
void put(const std::shared_ptr<View> &view, const lightmorph::Rect &place) {
    view->setBounds({0, 0, place.size.width, place.size.height});
    view->setCenter({place.origin.x + place.size.width / 2, place.origin.y + place.size.height / 2});
}
} // namespace

// MARK: PlayerController

std::shared_ptr<PlayerController> PlayerController::create(
    PlayerMode mode,
    std::function<std::shared_ptr<Transport>()> source,
    std::function<void(const std::shared_ptr<View> &)> openRoutes,
    std::function<void(const Item &)> open
) {
    auto controller = std::make_shared<PlayerController>();
    // A television has the words from the beginning, if there are.
    controller->mode_ = isOnTelevision() && mode == PlayerMode::Cover ? PlayerMode::Lyrics : mode;
    controller->openRoutes_ = std::move(openRoutes);
    controller->open_ = std::move(open);
    // Light words over the picture, whatever the system has.
    controller->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
    controller->setModalPresentationStyle(PresentationStyle::OverFullScreen);
    controller->setModalPresentationCapturesStatusBarAppearance(true);
    controller->transition_ = std::make_shared<PlayerTransition>(controller, source);
    controller->setTransitioningDelegate(controller->transition_);
    // Where it is not as wide as what it grows from.
    ZoomTransition transition;
    transition.sourceView = [source](ViewController &) -> std::shared_ptr<View> {
        const auto transport = source();
        return transport ? transport->zoomSource() : nullptr;
    };
    transition.interactiveDismissShouldBegin = [weak = std::weak_ptr(controller->transition_)](lightmorph::Point) {
        return !weak.lock()->fits();
    };
    // The picture goes to its place.
    transition.alignmentRect = [](ViewController &zoomed) -> std::optional<lightmorph::Rect> {
        auto &player = static_cast<PlayerController &>(zoomed);
        // On a television it does not grow from another one.
        return player.isWide() && !isOnTelevision() ? std::optional(player.picture_) : std::nullopt;
    };
    transition.dragsStraightDown = true;
    controller->setPreferredTransition(transition);
    closeWithEscape(*controller);
    return controller;
}

void PlayerController::viewDidLoad() {
    ViewController::viewDidLoad();
    transition_->attach(view());
    view()->setBackgroundColor(shades_.back);
    view()->setClipsToBounds(true);
    stage_ = view();
    if (isOnTelevision()) {
        stage_ = std::make_shared<View>();
        view()->addSubview(stage_);
    }
    backdrop_ = Backdrop::create();
    // Over the color of the picture.
    backdrop_->setAlpha(0.45);
    stage_->addSubview(backdrop_);
    artwork_ = Artwork::create();
    artwork_->setShadesHandler([this](const Shades &shades) {
        shades_ = shades;
        View::animate(0.4, [this] { view()->setBackgroundColor(shades_.back); });
        updateColors();
    });
    artwork_->setFilmHandler([this] {
        place();
        if (isFramed()) {
            large_ = isLarge();
            artwork_->setHidden(false);
            artwork_->setAlpha(large_ ? 1 : 0);
            cover_->setAlpha(large_ ? 0 : 1);
        }
    });
    stage_->addSubview(artwork_);

    lyrics_ = std::make_shared<LyricsView>();
    lyrics_->setShowsVerticalScrollIndicator(false);
    lyricsFrame_ = std::make_shared<View>();
    lyricsFrame_->addSubview(lyrics_);
    lyricsMask_ = GradientView::create(
        Gradient::linear({{Color::clear(), 0}, {Color::black(), 0.12}, {Color::black(), 0.8}, {Color::clear(), 1}})
    );
    lyricsFrame_->setMask(lyricsMask_);
    lyricsFrame_->setAlpha(0);
    lyricsFrame_->setUserInteractionEnabled(false);
    stage_->addSubview(lyricsFrame_);
    queue_ = PageController::create("queue", tr("Playing Next"));
    queue_->setOpener(open_);
    addChild(queue_);
    // Its cells are already larger. It is in the page only while it shows: all that is there is gone through in each
    // frame, and the words ask for many.
    queueIndex_ = view()->subviews().size();
    queue_->view()->setBackgroundColor(Color::clear());
    queue_->view()->setAlpha(0);
    queue_->view()->setUserInteractionEnabled(false);
    queue_->didMoveToParent(std::static_pointer_cast<ViewController>(shared_from_this()));

    cover_ = makeCover(12);
    title_ = MovingLabel::create(Font::systemFont(20, FontWeight::Semibold));
    artist_ = MovingLabel::create(Font::systemFont(18));
    const auto time = [] {
        auto label = makeLabel(12, FontWeight::Medium, Color::secondaryLabel());
        return label;
    };
    elapsed_ = time();
    remaining_ = time();
    remaining_->setTextAlignment(TextAlignment::Right);
    format_ = time();
    format_->setTextAlignment(TextAlignment::Center);
    timeline_ = makeTimeline();
    volume_ = std::make_shared<Slider>();
    volume_->setSliderStyle(SliderStyle::Thumbless);
    volume_->setMinimumValueImage(symbol("speaker.fill", 13));
    volume_->setMaximumValueImage(symbol("speaker.wave.3.fill", 13));
    volume_->setTintColor(Color::secondaryLabel());
    volume_->addAction(
        [](const std::shared_ptr<Control> &control) {
            Engine::shared().perform(MusicActionVolume, std::static_pointer_cast<Slider>(control)->value());
        },
        ControlEvent::ValueChanged
    );

    const auto perform = [](MusicAction action) { return [action] { Engine::shared().perform(action); }; };
    favorite_ = makeSymbolButton("star", 20, tr("Favorite"), [] {
        const auto song = Engine::shared().state().song();
        setFavorite(song, !Engine::shared().isFavorite(song));
    });
    more_ = makeSymbolButton("ellipsis", 20, tr("More"), {});
    more_->setShowsMenuAsPrimaryAction(true);
    shuffle_ = makeSymbolButton("shuffle", 18, tr("Shuffle"), [] {
        Engine::shared().perform(MusicActionShuffle, !Engine::shared().state().shuffle);
    });
    backward_ = makeSymbolButton("backward.fill", 30, tr("Previous"), perform(MusicActionPrevious));
    play_ = makeSymbolButton("play.fill", 42, tr("Play"), perform(MusicActionToggle));
    forward_ = makeSymbolButton("forward.fill", 30, tr("Next"), perform(MusicActionNext));
    repeat_ = makeSymbolButton("repeat", 18, tr("Repeat"), [] {
        Engine::shared().perform(MusicActionRepeat, !Engine::shared().state().repeat);
    });
    autoplay_ = makeSymbolButton("infinity", 18, tr("Similar Songs After the Last One"), [] {
        Engine::shared().perform(MusicActionAutoplay, !Engine::shared().state().autoplay);
    });
    const auto toggle = [this](PlayerMode mode) {
        return [this, mode] {
            // The button leaves the pointer, and what it says would stay without it.
            const auto &button = mode == PlayerMode::Queue ? queueButton_ : lyricsButton_;
            setToolTip(button, "");
            setToolTip(button, mode == PlayerMode::Queue ? tr("Playing Next") : tr("Lyrics"));
            const bool off = shown() == mode;
            alone_ = off && isWide() && !isOnTelevision();
            const auto other = alone_                                             ? mode_
                               : isOnTelevision() && mode == PlayerMode::Queue ? PlayerMode::Lyrics
                                                                               : PlayerMode::Cover;
            setMode(off ? other : mode, true);
        };
    };
    lyricsButton_ = makeSymbolButton("quote.bubble", 20, tr("Lyrics"), toggle(PlayerMode::Lyrics));
    queueButton_ = makeSymbolButton("list.bullet", 20, tr("Playing Next"), toggle(PlayerMode::Queue));
    routes_ = makeSymbolButton("airplay.audio", 20, "AirPlay", [this] { openRoutes_(routes_); });

    translate_ = makeSymbolButton("translate", 16, tr("Translation"), {});
    translate_->setShowsMenuAsPrimaryAction(true);

    const std::vector<std::shared_ptr<View>> views{
        cover_,   title_,    artist_, favorite_, more_,   timeline_,     elapsed_, remaining_, format_, shuffle_, repeat_,
        autoplay_, backward_, play_,  forward_,  volume_, lyricsButton_, routes_,  queueButton_,
        translate_,
    };
    for (const auto &item : views) {
        stage_->addSubview(item);
    }
    for (const auto &button : {shuffle_, repeat_, autoplay_}) {
        button->setAlpha(0);
        button->setUserInteractionEnabled(false);
    }
    cover_->setAlpha(0);
    grabber_ = std::make_shared<Control>();
    grabber_->addInteraction(std::make_shared<ToolTipInteraction>(tr("Close")));
    grabber_->addAction([this](const std::shared_ptr<Control> &) { dismiss(true); }, ControlEvent::TouchUpInside);
    const auto bar = std::make_shared<View>();
    bar->setUserInteractionEnabled(false);
    bar->setFrame({22, 19, 36, 5});
    bar->layer()->setCornerRadius(2.5);
    bar->setBackgroundColor(Color::white().withAlphaComponent(0.4));
    grabber_->addSubview(bar);
    stage_->addSubview(grabber_);
    close_ = makeSymbolButton("chevron.down", 18, tr("Close"), [this] { dismiss(true); });
    auto glass = ButtonConfiguration::glass();
    glass.image = symbol("chevron.down", 18);
    glass.contentInsets = {};
    close_->setConfiguration(glass);
    stage_->addSubview(close_);
    const auto touch = std::make_shared<LongPressGestureRecognizer>(0);
    touch->setCancelsPointersInView(false);
    touch->setSimultaneousRecognition([](const auto &) { return true; });
    touch->addTarget(std::static_pointer_cast<PlayerController>(shared_from_this()), &PlayerController::touched);
    view()->addGestureRecognizer(touch);
    const auto pointer = std::make_shared<HoverGestureRecognizer>();
    pointer->addTarget(std::static_pointer_cast<PlayerController>(shared_from_this()), &PlayerController::hovered);
    view()->addGestureRecognizer(pointer);
    if (isOnTelevision()) {
        // It has the cover instead, whose colors this one says.
        artwork_->setHidden(true);
        const auto seeker = std::make_shared<Seeker>();
        seeker->setAccessibilityLabel(tr("Position"));
        seeker->focusChanged = [this](bool focused) {
            View::animate(0.2, [&] {
                timeline_->setTransform(lightmorph::Transform3D::scale(1, focused ? 2 : 1));
            });
        };
        seeker_ = seeker;
        stage_->addSubview(seeker_);
        // Its remote has a button to go back and those of the volume, and goes over the line with the seeker.
        for (const auto &view : std::initializer_list<std::shared_ptr<View>>{close_, volume_, routes_, timeline_}) {
            view->setUserInteractionEnabled(false);
        }
    }
    updateTranslation();
    Engine::shared().observe(shared_from_this(), [this] { stateChanged(); });
    stateChanged();
    setMode(mode_, false);
}

void PlayerController::viewDidAppear(bool animated) {
    ViewController::viewDidAppear(animated);
    if (view()->window() && !std::exchange(appeared_, true)) {
        Engine::shared().setPlayerShown(true);
        // Nobody sees the page below, and its glass would be drawn again with every change here. It is not taken away,
        // as with FullScreen: one that comes back to a window of another size cannot be pulled down to.
        if (const auto below = presentingViewController()) {
            below->view()->setHidden(true);
        }
        updateClock();
        updateFilm();
        updateRest();
        watchCompany();
    }
}

void PlayerController::viewWillDisappear(bool animated) {
    ViewController::viewWillDisappear(animated);
    if (std::exchange(appeared_, false)) {
        Engine::shared().setPlayerShown(false);
        if (const auto below = presentingViewController()) {
            below->view()->setHidden(false);
        }
        updateClock();
        updateFilm();
        updateRest();
        watchCompany();
    }
}

void PlayerController::updateClock() {
    const auto window = view()->window();
    const bool runs = appeared_ && window && Engine::shared().state().playing;
    if (runs && !clock_) {
        clock_ = Timer::create(0.25, true, [this](Timer &) { updateTime(); });
        window->eventDispatcher()->addTimer(clock_);
    } else if (!runs && clock_) {
        // The kit gives memory back when nothing is due for a while.
        std::exchange(clock_, nullptr)->invalidate();
    }
}

void PlayerController::setMode(PlayerMode mode, bool animated) {
    mode_ = mode;
    if (!isViewLoaded()) {
        return;
    }
    loadLyrics();
    updateColors();
    const bool lyrics = shown() == PlayerMode::Lyrics;
    const bool queue = shown() == PlayerMode::Queue;
    lyrics_->setActive(lyrics);
    away_ = false;
    // Only what changes, or an animation on its way would begin again.
    if (std::exchange(lyricsShown_, lyrics) != lyrics) {
        turn(lyricsFrame_, lyrics, animated);
    }
    if (std::exchange(queueShown_, queue) != queue) {
        for (const auto &view : std::initializer_list<std::shared_ptr<View>>{shuffle_, repeat_, autoplay_}) {
            turn(view, queue, animated);
        }
        if (queue && !queue_->view()->superview()) {
            // Its rows are in their places before it fades in.
            View::performWithoutAnimation([this] {
                view()->insertSubview(queue_->view(), queueIndex_);
                queue_->view()->layoutIfNeeded();
            });
        }
        // A remote only goes to the page in front, which one on its way out would still be.
        turn(queue_->view(), queue, animated && (queue || !isOnTelevision()),
            [weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()))](bool) {
                if (const auto player = weak.lock(); player && !player->queueShown_) {
                    player->queue_->view()->removeFromSuperview();
                }
            });
    }
    const bool large = isLarge();
    if (std::exchange(large_, large) != large) {
        // The cover is there before it flies to its place beside the name, and until the large one is.
        View::animate(animated ? large ? 0.2 : 0.12 : 0, animated && large ? 0.2 : 0, {}, [&] {
            cover_->setAlpha(large ? 0 : 1);
        });
        View::animate(animated ? 0.3 : 0, [&] { artwork_->setAlpha(large ? 1 : 0); });
        if (animated) {
            moveName(large);
        }
    }
    if (std::exchange(aloneShown_, isAlone()) != isAlone() && animated) {
        moveName(isAlone());
    }
    animated ? void(View::animateSpring(0.45, 0.1, 0, 0, {}, [this] { place(); })) : place();
    updateFilm();
    updateRest();
}

void PlayerController::moveName(bool down) {
    if (std::exchange(nameMoves_, true)) {
        return;
    }
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    View::animate(
        0.12,
        [&] {
            for (const auto &label : {title_, artist_}) {
                label->setAlpha(0);
                label->setTransform(lightmorph::Transform3D::translation(0, down ? 24 : -24, 0));
            }
        },
        [weak](bool) {
            const auto controller = weak.lock();
            if (!controller) {
                return;
            }
            controller->nameMoves_ = false;
            View::performWithoutAnimation([&] {
                controller->title_->setTransform({});
                controller->artist_->setTransform({});
                controller->placeName();
                // It comes with the title.
                controller->artist_->setAlpha(0);
            });
            View::animate(0.25, [&] {
                controller->title_->setAlpha(1);
                controller->artist_->setAlpha(controller->isBare() ? 0 : 1);
            });
        }
    );
}

void PlayerController::placeName() {
    if (!nameMoves_) {
        for (const auto &label : {title_, artist_}) {
            label->setTextAlignment(nameCentered_ ? TextAlignment::Center : TextAlignment::Natural);
        }
        title_->setFrame(titlePlace_);
        artist_->setFrame(artistPlace_);
        artist_->setAlpha(isBare() ? 0 : 1);
        // Any video can be behind it.
        const bool bare = isBare();
        title_->setTextColor(bare ? Color::white() : front_);
        title_->setShadowOpacity(bare ? 0.6f : 0);
    }
}

void PlayerController::updateFilm() {
    const auto &state = Engine::shared().state();
    const bool seen = appeared_ && (isWhole() || isFramed());
    artwork_->setFilmPlays(seen && state.playing && !state.buffering);
    const bool shows = Engine::shared().settings().showsVideos;
    // Only a phone held upright gets the tall cover that Apple has. One that is turned asks again.
    const bool upright = !isFramed() && !isOnDesktop() && size_.height > size_.width;
    if (filmAddress_ != state.address || filmUpright_ != upright || !shows) {
        filmAddress_.clear();
        artwork_->setFilm({});
    }
    if (!seen || !shows || state.address.empty() || !filmAddress_.empty()) {
        return;
    }
    filmAddress_ = state.address;
    filmUpright_ = upright;
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    const auto *film = upright ? "motion:" : "canvas:";
    Engine::shared().page(film + state.address, [weak, address = state.address, upright](const Page &page) {
        // Not every song has one.
        if (const auto controller = weak.lock(); controller && controller->filmAddress_ == address && controller->filmUpright_ == upright) {
            controller->artwork_->setFilm(page.detail, page.cover);
        }
    });
}

void PlayerController::updateTranslation() {
    const bool translates = Engine::shared().settings().translatesLyrics;
    lyrics_->setTranslates(translates);
    const auto action = Action::create(tr("Show Translation"), symbol("translate"), {}, [this, translates](Action &) {
        auto settings = Engine::shared().settings();
        settings.translatesLyrics = !translates;
        Engine::shared().setSettings(settings);
        updateTranslation();
        askTranslation(true);
    });
    action->setState(translates ? MenuElementState::On : MenuElementState::Off);
    translate_->setMenu(Menu::create({}, nullptr, {}, MenuOptions::None, {action}));
    updateColors();
}

void PlayerController::showTranslation() {
    const bool can = lyrics_->isTranslated() || translatable_;
    translate_->setAlpha(shown() == PlayerMode::Lyrics && !away_ && can ? 1 : 0);
}

void PlayerController::askTranslation(bool asked) {
    if (!translatable_ || !Engine::shared().settings().translatesLyrics) {
        return;
    }
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    Engine::shared().page("translated:" + lyricsAddress_, [weak, asked, address = lyricsAddress_](const Page &page) {
        const auto controller = weak.lock();
        if (!controller || controller->lyricsAddress_ != address) {
            return;
        }
        if (page.error.empty()) {
            controller->lyrics_->translate(page);
            // Not if they were in one's own language.
            controller->translatable_ = false;
            View::animate(0.3, [&] { controller->showTranslation(); });
        }
        if (asked && !controller->lyrics_->isTranslated()) {
            const auto why = page.error.empty() ? tr("These Lyrics Are in Your Language") : tr("Translation Not Available Now");
            showNotice({.text = why, .symbol = "translate"});
        }
    });
}

void PlayerController::updateRest() {
    const auto window = view()->window();
    // shortcut: they leave under a screen reader too, until something is touched; when Morphglass tells whether there
    // is one, keep them.
    const bool over = isOnTelevision() ? shown() != PlayerMode::Queue
                                       : isAlone() || (mode_ == PlayerMode::Lyrics && !isWide() && !isLow() && !wordless_ && !isOnDesktop());
    const bool rests = appeared_ && window && over && Engine::shared().state().playing;
    if (rest_) {
        std::exchange(rest_, nullptr)->invalidate();
    }
    if (!rests) {
        setAway(false);
        return;
    }
    rest_ = Timer::create(patience, false, [this](Timer &) {
        rest_ = nullptr;
        const bool busy = timeline_->isTracking() || volume_->isTracking() || lyrics_->isDragging() ||
                          translate_->isMenuPresented() || more_->isMenuPresented() || presentedViewController();
        busy ? updateRest() : setAway(true);
    });
    window->eventDispatcher()->addTimer(rest_);
}

void PlayerController::watchCompany() {
    if (company_) {
        std::exchange(company_, nullptr)->invalidate();
    }
    unattended_ = 0;
    const auto window = view()->window();
    if (!appeared_ || !window || !isOnTelevision()) {
        return;
    }
    company_ = Timer::create(companyStep, true, [this](Timer &) {
        if (!Engine::shared().state().playing) {
            // Without music the screen goes off by itself. Somebody paused it, or another device did.
            unattended_ = 0;
            return;
        }
        unattended_ += companyStep;
        const auto question = question_.lock();
        if (question && unattended_ >= companyTime + answerTime) {
            unattended_ = 0;
            question->dismiss();
            Engine::shared().perform(MusicActionToggle);
        } else if (!question && unattended_ >= companyTime) {
            const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
            const auto alert = AlertController::create(tr("Are You Still There?"), tr("The music will pause in two minutes."));
            // What the button to go back does too.
            alert->addAction(AlertAction::create(tr("Keep Listening"), AlertAction::Style::Cancel, [weak](AlertAction &) {
                if (const auto player = weak.lock()) {
                    player->unattended_ = 0;
                }
            }));
            question_ = alert;
            shell().front()->present(alert);
        }
    });
    window->eventDispatcher()->addTimer(company_);
}

void PlayerController::touched(LongPressGestureRecognizer &) {
    setAway(false);
    updateRest();
}

void PlayerController::hovered(HoverGestureRecognizer &gesture) {
    // What moves under a pointer that is still says it too.
    const auto place = gesture.locationInView(view()).value_or(pointer_);
    if (std::exchange(pointer_, place) != place && isAlone()) {
        setAway(false);
        updateRest();
    }
}

bool PlayerController::handleKeyEvent(const KeyEvent &event) {
    if (!isOnTelevision() || !event.pressed || event.key == Key::Escape) {
        return ViewController::handleKeyEvent(event);
    }
    const bool away = away_;
    unattended_ = 0;
    setAway(false);
    updateRest();
    const bool left = event.key == Key::Left;
    const bool right = event.key == Key::Right;
    if (away) {
        // The first press only shows them, but that of the middle, which plays or pauses.
        if (event.key == Key::Return) {
            Engine::shared().perform(MusicActionToggle);
        }
        return left || right || event.key == Key::Up || event.key == Key::Down || event.key == Key::Return;
    }
    if (seeker_->isFocused() && (left || right)) {
        // shortcut: one step for each press, also held; go faster when somebody misses it.
        if (!event.repeats) {
            const double to = double(Engine::shared().position()) + (left ? -seekStep : seekStep);
            Engine::shared().perform(MusicActionSeek, std::clamp(to, 0.0, double(Engine::shared().state().duration)));
            updateTime();
        }
        return true;
    }
    return ViewController::handleKeyEvent(event);
}

void PlayerController::setAway(bool away) {
    const bool bare = isBare();
    if (std::exchange(away_, away) != away) {
        if (bare != isBare()) {
            moveName(away);
        }
        View::animateSpring(0.45, 0, 0, 0, {}, [this] { place(); });
    }
}

void PlayerController::loadLyrics() {
    const auto address = Engine::shared().state().address;
    // Beside the picture they are always asked for, to know whether there are.
    if (address.empty() || address == lyricsAddress_ || !(isWide() || mode_ == PlayerMode::Lyrics)) {
        return;
    }
    lyricsAddress_ = address;
    lyrics_->showMessage("…");
    translatable_ = false;
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    Engine::shared().page("lyrics:" + address, [weak, address](Page page) {
        const auto controller = weak.lock();
        if (!controller || controller->lyricsAddress_ != address) {
            return;
        }
        const bool wordless = !page.error.empty() || page.sections.empty();
        controller->translatable_ = !wordless && page.description == "translatable";
        wordless ? controller->lyrics_->showMessage(tr("There are no lyrics for this song."))
                 : controller->lyrics_->show(page);
        if (std::exchange(controller->wordless_, wordless) != wordless && controller->isWide()) {
            controller->setMode(controller->mode_, true);
        } else {
            View::animate(0.3, [&] { controller->showTranslation(); });
            controller->updateRest();
        }
        controller->askTranslation(false);
    });
}

void PlayerController::stateChanged() {
    const auto &state = Engine::shared().state();
    if (state.address != address_) {
        address_ = state.address;
        setMode(mode_, view()->window() != nullptr);
    }
    if (const bool plays = state.playing && !state.buffering; std::exchange(played_, plays) != plays) {
        updateFilm();
        updateRest();
    }
    backdrop_->setURL(state.cover);
    artwork_->setURL(state.cover);
    showCover();
    title_->setText(state.heading());
    artist_->setText(state.byline());
    format_->setText(state.streamFormat());
    favorite_->setEnabled(!state.address.empty());
    more_->setEnabled(!state.address.empty());
    menu_.update(more_, open_);
    play_->setImage(symbol(state.playing ? "pause.fill" : "play.fill", 42));
    setToolTip(play_, state.playing ? tr("Pause") : tr("Play"));
    updateColors();
    if (!volume_->isTracking()) {
        volume_->setValue(float(state.volume));
    }
    updateTime();
    updateClock();
    lyrics_->setActive(shown() == PlayerMode::Lyrics);
}

void PlayerController::updateColors() {
    const auto &state = Engine::shared().state();
    const Color front = shades_.front;
    front_ = front;
    title_->setTextColor(isBare() ? Color::white() : front);
    artist_->setTextColor(front.withAlphaComponent(0.75f));
    for (const auto &label : {elapsed_, remaining_, format_}) {
        label->setTextColor(front.withAlphaComponent(0.55f));
    }
    for (const auto &slider : {timeline_, volume_}) {
        slider->setMinimumTrackTintColor(front.withAlphaComponent(0.9f));
        slider->setMaximumTrackTintColor(front.withAlphaComponent(0.3f));
        slider->setTintColor(front.withAlphaComponent(0.6f));
    }
    for (const auto &button : {backward_, play_, forward_}) {
        button->setTintColor(front);
    }
    routes_->setTintColor(front.withAlphaComponent(0.7f));
    const bool favorite = !state.address.empty() && Engine::shared().isFavorite(state.song());
    if (favorite && !favoriteShown_ && favoriteOf_ == state.address) {
        // It was just pressed, here or somewhere else.
        favorite_->imageView()->addSymbolEffect(SymbolEffect::bounce());
    }
    favoriteShown_ = favorite;
    favoriteOf_ = state.address;
    favorite_->setImage(symbol(favorite ? "star.fill" : "star", 20));
    favorite_->setSelected(favorite);
    setToolTip(favorite_, favorite ? tr("Undo Favorite") : tr("Favorite"));
    favorite_->setTintColor(front);
    more_->setTintColor(front);
    setChosen(shuffle_, "shuffle", state.shuffle, true, shades_);
    setChosen(repeat_, "repeat", state.repeat, true, shades_);
    setChosen(autoplay_, "infinity", state.autoplay, true, shades_);
    setChosen(lyricsButton_, "quote.bubble", shown() == PlayerMode::Lyrics, false, shades_);
    setChosen(queueButton_, "list.bullet", shown() == PlayerMode::Queue, false, shades_);
    const bool translates = Engine::shared().settings().translatesLyrics;
    auto configuration = translates ? ButtonConfiguration{} : ButtonConfiguration::glass();
    configuration.cornerRadius = ButtonConfiguration::capsule;
    configuration.image = symbol("translate", 16);
    configuration.contentInsets = {};
    configuration.foregroundColor = translates ? shades_.back : front;
    if (translates) {
        configuration.style = ButtonConfiguration::Style::Filled;
        configuration.backgroundColor = front.withAlphaComponent(0.75f);
    }
    translate_->setConfiguration(configuration);
    translate_->setSelected(translates);
    lyricsButton_->setEnabled(!isWide() || !(wordless_ || address_.empty()));
}

void PlayerController::updateTime() {
    const auto duration = Engine::shared().state().duration;
    auto position = Engine::shared().position();
    if (timeline_->isTracking()) {
        position = uint64_t(timeline_->value() * double(duration));
    } else {
        timeline_->setValue(duration ? float(double(position) / double(duration)) : 0);
    }
    elapsed_->setText(timeText(position));
    remaining_->setText("-" + timeText(duration > position ? duration - position : 0));
}

void PlayerController::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto was = std::pair(isWide(), isWhole());
    const auto whole = view()->bounds().size;
    const double scale = pageScale();
    size_ = {whole.width / scale, whole.height / scale};
    if (stage_ != view()) {
        enlarge(*stage_, whole);
    }
    showCover();
    if (was != std::pair(isWide(), isWhole())) {
        setMode(mode_, false);
        return;
    }
    place();
    // A phone that was turned has another one.
    updateFilm();
}

void PlayerController::showCover() {
    const auto &cover = Engine::shared().state().cover;
    const auto url = isFramed() ? largeCover(cover) : cover;
    if (std::exchange(coverURL_, url) == url) {
        return;
    }
    if (url.empty()) {
        cover_->setURL({});
        return;
    }
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    Engine::shared().picture(url, [weak, url](const std::shared_ptr<const Image> &) {
        if (const auto controller = weak.lock(); controller && controller->coverURL_ == url) {
            controller->cover_->setURL(url);
        }
    });
}

PlayerController::Picture PlayerController::picture() const {
    return {
        isLarge() ? picture_ : cover_->frame(), isLarge(),
        isLarge() || !isFramed() ? artwork_->image() : cover_->imageView()->image()
    };
}

void PlayerController::placePicture(const std::optional<lightmorph::Rect> &rect, double alpha) {
    if (!rect) {
        held_.reset();
        artwork_->setTransform({});
        artwork_->setAlpha(isLarge() ? 1 : 0);
        cover_->setAlpha(isLarge() ? 0 : 1);
        view()->setNeedsLayout();
        return;
    }
    if (!held_) {
        held_ = view()->safeAreaInsets();
    }
    if (!isLarge()) {
        // What flies is in its place.
        cover_->setAlpha(0);
        return;
    }
    artwork_->setAlpha(alpha);
    if (alpha <= 0) {
        return;
    }
    // It is all of the page also while its picture is not as wide, and goes on beside it as it does below.
    const double scale = rect->size.width / std::max(picture_.size.width, 1.0);
    const auto size = view()->bounds().size;
    artwork_->setBounds({0, 0, size.width / scale, size.height / scale});
    artwork_->setCenter({
        rect->origin.x - picture_.origin.x * scale + size.width / 2,
        rect->origin.y - picture_.origin.y * scale + size.height / 2
    });
    artwork_->setTransform(lightmorph::Transform3D::scale(scale, scale));
}

// In the points of what is in the stage.
EdgeInsets PlayerController::safeArea() {
    const auto safe = held_.value_or(view()->safeAreaInsets());
    const double scale = pageScale();
    return {safe.top / scale, safe.left / scale, safe.bottom / scale, safe.right / scale};
}

void PlayerController::placeLow() {
    const auto size = size_;
    const auto safe = safeArea();
    const double side = size.height;
    // It melts into the color at its right side only.
    artwork_->setMetrics(0, side, side * 1.3, 0.85);
    artwork_->setEdge({});
    artwork_->setFrame({0, 0, size.width, size.height});
    // Measured on a photo of an iPhone, from the middle.
    const double begin = std::max(side, safe.left + side * 0.9) + 28;
    const double width = std::min(size.width - begin - std::max(safe.right + 16, 60.0), 520.0);
    const double middle = size.height / 2;
    const bool alone = mode_ == PlayerMode::Cover;
    const double name = alone ? middle - 127 : std::max(safe.top, 20.0) + 12;
    titlePlace_ = {begin, name, width - 90, 26};
    artistPlace_ = {begin, name + 24, width - 90, 25};
    placeName();
    favorite_->setFrame({begin + width - 82, name + 3, 44, 44});
    more_->setFrame({begin + width - 37, name + 3, 44, 44});
    timeline_->setFrame({begin, middle - 63, width, 28});
    elapsed_->setFrame({begin, middle - 38, 80, 16});
    remaining_->setFrame({begin + width - 80, middle - 38, 80, 16});
    format_->setFrame({begin + 80, middle - 38, width - 160, 16});
    const auto put = [&](const std::shared_ptr<Button> &button, double part, double y, double side) {
        button->setFrame({begin + width * part - side / 2, y - side / 2, side, side});
    };
    put(backward_, 0.24, middle + 13, 60);
    put(play_, 0.5, middle + 13, 72);
    put(forward_, 0.76, middle + 13, 60);
    volume_->setFrame({begin, middle + 54, width, 34});
    const double last = std::min(middle + 145, size.height - std::max(safe.bottom, 10.0) - 24);
    put(lyricsButton_, 20 / width, last, 40);
    put(routes_, 0.5, last, 48);
    put(queueButton_, 1 - 20 / width, last, 40);
    placeWords(begin, width, name + 56, last - 28, (last - 84 - name) * 0.17, name + 60, last - 28);
}

void PlayerController::placeAsTelevision() {
    // Measured on pictures of tvOS 27, as parts of the screen.
    const auto size = size_;
    const auto mode = shown();
    const bool alone = mode == PlayerMode::Cover;
    const double edge = size.width * 0.077;
    // In a low window its name does not reach the line.
    const double side = alone ? std::min(size.height * 0.52, size.height * 0.85 - 208) : size.height * 0.485;
    const double left = alone ? (size.width - side) / 2 : edge;
    const double top = size.height * (alone ? 0.15 : 0.2);
    picture_ = {left, top, side, side};
    cover_->setFrame(picture_);
    cover_->layoutIfNeeded();
    // In one row, below the line.
    const double away = away_ ? awayDistance : 0;
    const double row = size.height - std::max(safeArea().bottom, 24.0) - 34 + away;
    const double line = row - 66;
    const double end = size.width - edge;
    const auto middle = [row](const std::shared_ptr<Button> &button, double x, double width, double height) {
        put(button, {x - width / 2, row - height / 2, width, height});
    };
    // Its transform is that of the focus.
    put(timeline_, {edge, line - 14, end - edge, 28});
    elapsed_->setFrame({edge, line + 10, 80, 16});
    remaining_->setFrame({end - 80, line + 10, 80, 16});
    // The buttons are in the middle.
    format_->setFrame({end - 240, line + 10, 160, 16});
    middle(backward_, size.width / 2 - 86, 60, 60);
    middle(play_, size.width / 2, 68, 68);
    middle(forward_, size.width / 2 + 86, 60, 60);
    const double begin = size.width * 0.438;
    const double room = size.width - begin - 90;
    const double list = left + side + 20;
    const bool film = artwork_->showsFilm();
    placeFilm(line - away - 100, alone ? 0 : mode == PlayerMode::Queue ? list : begin);
    // Over the line, where the video leaves it.
    titlePlace_ = film ? lightmorph::Rect{edge, line - away - 76, begin - edge - 40, 25}
                       : lightmorph::Rect{left - 40, top + side + 14, side + 80, 25};
    artistPlace_ = {titlePlace_.origin.x, titlePlace_.origin.y + 25, titlePlace_.size.width, 24};
    nameCentered_ = !film;
    if (isBare()) {
        titlePlace_ = {edge, size.height - std::max(safeArea().bottom, 24.0) - 30, end - edge, 30};
        nameCentered_ = true;
    }
    placeName();
    middle(lyricsButton_, edge + 20, 40, 40);
    middle(queueButton_, edge + 74, 40, 40);
    middle(more_, end - 22, 44, 44);
    middle(favorite_, end - 76, 44, 44);
    if (!isOnTelevision()) {
        // The words and what follows leave from where they were.
        volume_->setFrame({edge + 112, row - 17, 130, 34});
        middle(routes_, end - 130, 48, 48);
        showTranslation();
        return;
    }
    seeker_->setFrame({edge, line - 14, end - edge, 28});
    seeker_->setUserInteractionEnabled(!away_);
    placeWords(begin, room, 0, away_ ? size.height : line - 16, size.height * 0.27, 0, size.height);
    double x = edge + 142;
    for (const auto &button : {shuffle_, repeat_, autoplay_}) {
        middle(button, x, 56, 36);
        x += 66;
    }
    middle(translate_, end - 130, 34, 34);
    // A row of covers, whose middle is that of the picture.
    const double scale = pageScale();
    put(queue_->view(), {list * scale, (top + 20) * scale, (size.width - list) * scale, (side + 60) * scale});
}

void PlayerController::placeFilm(double name, double words) {
    if (!artwork_->showsFilm() && artwork_->alpha() <= 0) {
        // Its picture is not seen, and only gives its colors.
        artwork_->setMetrics(0, picture_.size.width, picture_.size.width, 1);
        artwork_->setFrame({0, 0, picture_.size.width, picture_.size.width});
        return;
    }
    // At once in its place, where it comes and goes.
    View::performWithoutAnimation([&] {
        // A little of it is out of sight: its dark copy is drawn small, and fades in the last of its pixels.
        constexpr double hidden = 8;
        artwork_->setMetrics(0, size_.width + hidden, name, 0.85);
        artwork_->setEdge({.words = words});
        if (!held_) {
            put(artwork_, {0, 0, size_.width + hidden, size_.height + hidden});
        }
        artwork_->layoutIfNeeded();
    });
}

void PlayerController::placeWords(
    double begin, double room, double above, double below, double anchor, double options, double end
) {
    const lightmorph::Size words{room + 2 * LyricsView::margin, std::max(1.0, below - above)};
    put(lyricsFrame_, {begin - LyricsView::margin, above, words.width, words.height});
    lyricsMask_->setFrame({0, 0, words.width, words.height});
    lyrics_->setAnchor(anchor);
    lyrics_->setFrame({0, 0, words.width, words.height});
    constexpr double circle = 34;
    translate_->setFrame({isWide() ? begin + room - circle : begin, end - circle - (isWide() ? 30 : 0), circle, circle});
    showTranslation();
    constexpr double spacing = 12;
    constexpr double capsule = 36;
    const double option = (room - 2 * spacing) / 3;
    double x = begin;
    for (const auto &button : {shuffle_, repeat_, autoplay_}) {
        put(button, {x, options, option, capsule});
        x += option + spacing;
    }
    const double list = options + capsule + 8;
    const double scale = pageScale();
    put(queue_->view(), {(begin - 20) * scale, list * scale, (room + 40) * scale, std::max(0.0, end - list) * scale});
}

void PlayerController::place() {
    const auto size = size_;
    const auto safe = safeArea();
    backdrop_->setFrame({0, 0, size.width, size.height});
    const bool wide = isWide();
    // Where there is room for all of one, it is not cut into a square: the picture stays.
    artwork_->setNeedsWideFilm(isFramed());
    artwork_->setBare(isBare());
    grabber_->setHidden(wide);
    close_->setHidden(!wide || isOnTelevision());
    volume_->setHidden(isOnTelevision());
    routes_->setHidden(isOnTelevision());
    close_->setFrame({safe.left + 20, std::max(safe.top, 20.0), 46, 46});
    grabber_->setFrame({size.width / 2 - 40, std::max(safe.top - (isLow() ? 26 : 16.5), -6.5), 80, 44});
    // Beside a low picture there is only room for them or for the words.
    const double controls = away_ || (isLow() && mode_ != PlayerMode::Cover) ? 0 : 1;
    for (const auto &view : std::initializer_list<std::shared_ptr<View>>{
             timeline_, elapsed_, remaining_, format_, backward_, play_, forward_, volume_
         }) {
        view->setAlpha(controls);
    }
    for (const auto &button : {lyricsButton_, routes_, queueButton_}) {
        button->setAlpha(away_ ? 0 : 1);
    }
    const bool asTelevision = isOnTelevision() || isAlone();
    for (const auto &button : {favorite_, more_}) {
        button->setAlpha(away_ && asTelevision ? 0 : 1);
    }
    close_->setAlpha(away_ ? 0 : 1);
    const bool hides = away_ && isAlone();
    if (std::exchange(hidesPointer_, hides) != hides && shell().showPointer) {
        shell().showPointer(!hides);
    }
    nameCentered_ = false;
    if (asTelevision) {
        placeAsTelevision();
        return;
    }
    if (isLow()) {
        placeLow();
        return;
    }

    // Those of a phone are measured on a recording of an iPhone, and those of a wide window on the player of a Mac.
    // As wide as the cover, which has all the height that the rest leaves it.
    const double width = wide ? std::clamp(size.height - 424, 360.0, std::min(800.0, size.width * 0.42))
                              : std::min(size.width - 58, 440.0);
    const double center = wide ? std::max(width / 2 + 84, size.width * 0.275) : size.width / 2;
    const double left = center - width / 2;
    const double begin = wide ? std::max(center + width / 2 + 72, size.width * 0.51) : left;
    const double tight = size.height < 780 ? 16 : 0;
    const double away = away_ ? awayDistance : 0;
    double y = size.height - std::max(safe.bottom + 10, 44.0) + away;
    const auto middle = [&](const std::shared_ptr<Button> &button, double part, double side) {
        button->setFrame({left + width * part - side / 2, y - side / 2, side, side});
    };
    middle(lyricsButton_, 0.19, 40);
    middle(routes_, 0.5, 48);
    middle(queueButton_, 0.81, 40);
    y -= 50;
    volume_->setFrame({left, y - 17, width, 34});
    y -= 94 - 2 * tight;
    middle(backward_, 0.21, 60);
    middle(play_, 0.5, 72);
    middle(forward_, 0.79, 60);
    y -= 75 - tight;
    elapsed_->setFrame({left, y - 8, 80, 16});
    remaining_->setFrame({left + width - 80, y - 8, 80, 16});
    format_->setFrame({left + 80, y - 8, width - 160, 16});
    y -= 20;
    timeline_->setFrame({left, y - 14, width, 28});

    // The star and the menu, with their middle there.
    const auto placeButtons = [&](double center) {
        more_->setFrame({left + width - 37, center - 22, 44, 44});
        favorite_->setFrame({left + width - 82, center - 22, 44, 44});
    };
    constexpr double buttons = 90;
    const double top = safe.top + 33;
    const double name = y - 81;
    if (wide || isWhole()) {
        titlePlace_ = {left, name, width - buttons, 26};
        artistPlace_ = {left, name + 24, width - buttons, 25};
        placeButtons(name + 25);
    }
    if (wide) {
        constexpr double gap = 28;
        const double side = std::min(width, name - gap - std::max(safe.top, 20.0));
        picture_ = {center - side / 2, name - gap - side, side, side};
        cover_->setFrame(picture_);
        cover_->layoutIfNeeded();
        placeFilm(name + 10, begin);
    } else if (isWhole()) {
        cover_->setFrame({0, 0, size.width, size.width});
        cover_->layoutIfNeeded();
        // Without its edges, if it has to be larger to reach the name.
        const double side = std::clamp(name - 40, size.width, size.width * 1.25);
        artwork_->setMetrics(center - side / 2, side, name + 10, 0.85, name + 50);
        artwork_->setEdge({});
        if (!held_) {
            put(artwork_, {0, 0, size.width, size.height});
        }
        picture_ = {center - side / 2, 0, side, side};
    } else {
        constexpr double side = 60;
        cover_->setFrame({left, top, side, side});
        cover_->layoutIfNeeded();
        titlePlace_ = {left + side + 12, top + 6, width - side - 12 - buttons, 24};
        artistPlace_ = {left + side + 12, top + 31, width - side - 12 - buttons, 22};
        placeButtons(top + side / 2);
        artwork_->setFrame({0, 0, size.width, size.height});
    }
    placeName();

    // Where the words and the queue go.
    const double room = wide ? std::min(size.width - begin - 56, 720.0) : width;
    const double above = wide ? std::max(safe.top, 20.0) : top + 66;
    const double below = wide ? size.height - 20 : away_ ? size.height : y - 10;
    const double anchor = wide ? (below - above) * 0.36 : (y - away - 10 - above) * 0.17;
    placeWords(begin, room, above, below, anchor, wide ? above + 24 : top + 80, wide ? size.height : y - 24);
}

} // namespace music
