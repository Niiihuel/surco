#include "PlayerController.h"
#include "Actions.h"
#include "Morphglass/Interactions/ToolTipInteraction/ToolTipInteraction.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "PageController.h"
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
} // namespace

// MARK: PlayerController

std::shared_ptr<PlayerController> PlayerController::create(
    PlayerMode mode,
    std::function<std::shared_ptr<View>()> source,
    std::function<void(const std::shared_ptr<View> &)> openRoutes,
    std::function<void(const Item &)> open
) {
    auto controller = std::make_shared<PlayerController>();
    controller->mode_ = mode;
    controller->openRoutes_ = std::move(openRoutes);
    controller->open_ = std::move(open);
    // Light words over the picture, whatever the system has.
    controller->setOverrideUserInterfaceStyle(UserInterfaceStyle::Dark);
    controller->setModalPresentationStyle(PresentationStyle::OverFullScreen);
    ZoomTransition transition;
    transition.sourceView = [source = std::move(source)](ViewController &) { return source(); };
    // The picture goes to its place.
    transition.alignmentRect = [](ViewController &zoomed) -> std::optional<lightmorph::Rect> {
        auto &player = static_cast<PlayerController &>(zoomed);
        return player.isWide() ? std::optional(player.picture_) : std::nullopt;
    };
    controller->setPreferredTransition(transition);
    closeWithEscape(*controller);
    return controller;
}

void PlayerController::viewDidLoad() {
    ViewController::viewDidLoad();
    view()->setBackgroundColor(shades_.back);
    view()->setClipsToBounds(true);
    backdrop_ = Backdrop::create(BlurEffectStyle::SystemThickMaterialDark);
    // Over the color of the picture.
    backdrop_->setAlpha(0.45);
    view()->addSubview(backdrop_);
    artwork_ = Artwork::create();
    artwork_->setShadesHandler([this](const Shades &shades) {
        shades_ = shades;
        View::animate(0.4, [this] { view()->setBackgroundColor(shades_.back); });
        updateColors();
    });
    view()->addSubview(artwork_);

    lyrics_ = std::make_shared<LyricsView>();
    lyrics_->setShowsVerticalScrollIndicator(false);
    lyricsFrame_ = std::make_shared<View>();
    lyricsFrame_->addSubview(lyrics_);
    lyricsMask_ = GradientView::create(
        Gradient::linear({{Color::clear(), 0}, {Color::black(), 0.12}, {Color::black(), 0.8}, {Color::clear(), 1}})
    );
    lyricsFrame_->setMask(lyricsMask_);
    view()->addSubview(lyricsFrame_);
    queue_ = PageController::create("queue", "Playing Next");
    queue_->setOpener(open_);
    addChild(queue_);
    view()->addSubview(queue_->view());
    queue_->view()->setBackgroundColor(Color::clear());
    queue_->didMoveToParent(std::static_pointer_cast<ViewController>(shared_from_this()));

    cover_ = makeCover(12);
    title_ = makeLabel(20, FontWeight::Semibold);
    artist_ = makeLabel(18, FontWeight::Regular, Color::secondaryLabel());
    const auto time = [] {
        auto label = makeLabel(12, FontWeight::Medium, Color::secondaryLabel());
        return label;
    };
    elapsed_ = time();
    remaining_ = time();
    remaining_->setTextAlignment(TextAlignment::Right);
    const auto slider = [] {
        auto control = std::make_shared<Slider>();
        control->setSliderStyle(SliderStyle::Thumbless);
        control->setMinimumTrackTintColor(Color::white().withAlphaComponent(0.85f));
        control->setMaximumTrackTintColor(Color::white().withAlphaComponent(0.25f));
        return control;
    };
    timeline_ = slider();
    timeline_->addAction(
        [](const std::shared_ptr<Control> &control) {
            const double part = std::static_pointer_cast<Slider>(control)->value();
            Engine::shared().perform(MusicActionSeek, part * double(Engine::shared().state().duration));
        },
        ControlEvent::TouchUpInside | ControlEvent::TouchUpOutside
    );
    volume_ = slider();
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
    favorite_ = makeSymbolButton("star", 20, "Favorite", [] {
        const auto song = Engine::shared().state().song();
        setFavorite(song, !Engine::shared().isFavorite(song));
    });
    more_ = makeSymbolButton("ellipsis", 20, "More", {});
    more_->setShowsMenuAsPrimaryAction(true);
    shuffle_ = makeSymbolButton("shuffle", 18, "Shuffle", [] {
        Engine::shared().perform(MusicActionShuffle, !Engine::shared().state().shuffle);
    });
    backward_ = makeSymbolButton("backward.fill", 30, "Previous", perform(MusicActionPrevious));
    play_ = makeSymbolButton("play.fill", 42, "Play", perform(MusicActionToggle));
    forward_ = makeSymbolButton("forward.fill", 30, "Next", perform(MusicActionNext));
    repeat_ = makeSymbolButton("repeat", 18, "Repeat", [] {
        Engine::shared().perform(MusicActionRepeat, !Engine::shared().state().repeat);
    });
    autoplay_ = makeSymbolButton("infinity", 18, "Similar Songs After the Last One", [] {
        Engine::shared().perform(MusicActionAutoplay, !Engine::shared().state().autoplay);
    });
    const auto toggle = [this](PlayerMode mode) {
        return [this, mode] {
            const auto other = !isWide()                    ? PlayerMode::Cover
                               : mode == PlayerMode::Lyrics ? PlayerMode::Queue
                                                            : PlayerMode::Lyrics;
            setMode(shown() == mode ? other : mode, true);
        };
    };
    lyricsButton_ = makeSymbolButton("quote.bubble", 20, "Lyrics", toggle(PlayerMode::Lyrics));
    queueButton_ = makeSymbolButton("list.bullet", 20, "Playing Next", toggle(PlayerMode::Queue));
    routes_ = makeSymbolButton("airplay.audio", 20, "AirPlay", [this] { openRoutes_(routes_); });

    const std::vector<std::shared_ptr<View>> views{
        cover_,   title_,    artist_, favorite_, more_,   timeline_,     elapsed_, remaining_,   shuffle_, repeat_,
        autoplay_, backward_, play_,  forward_,  volume_, lyricsButton_, routes_,  queueButton_,
    };
    for (const auto &item : views) {
        view()->addSubview(item);
    }
    grabber_ = std::make_shared<Control>();
    grabber_->addInteraction(std::make_shared<ToolTipInteraction>("Close"));
    grabber_->addAction([this](const std::shared_ptr<Control> &) { dismiss(true); }, ControlEvent::TouchUpInside);
    const auto bar = std::make_shared<View>();
    bar->setUserInteractionEnabled(false);
    bar->setFrame({22, 19, 36, 5});
    bar->layer()->setCornerRadius(2.5);
    bar->setBackgroundColor(Color::white().withAlphaComponent(0.4));
    grabber_->addSubview(bar);
    view()->addSubview(grabber_);
    close_ = makeSymbolButton("chevron.down", 18, "Close", [this] { dismiss(true); });
    auto glass = ButtonConfiguration::glass();
    glass.image = symbol("chevron.down", 18);
    glass.contentInsets = {};
    close_->setConfiguration(glass);
    view()->addSubview(close_);
    Engine::shared().observe(shared_from_this(), [this] { stateChanged(); });
    stateChanged();
    setMode(mode_, false);
}

void PlayerController::viewDidAppear(bool animated) {
    ViewController::viewDidAppear(animated);
    const auto window = view()->window();
    if (!window || clock_) {
        return;
    }
    Engine::shared().setPlayerShown(true);
    clock_ = Timer::create(0.25, true, [this](Timer &) { updateTime(); });
    window->eventDispatcher()->addTimer(clock_);
}

void PlayerController::viewWillDisappear(bool animated) {
    ViewController::viewWillDisappear(animated);
    if (const auto clock = std::exchange(clock_, nullptr)) {
        Engine::shared().setPlayerShown(false);
        clock->invalidate();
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
    const auto changes = [this, lyrics, queue] {
        lyricsFrame_->setAlpha(lyrics ? 1 : 0);
        queue_->view()->setAlpha(queue ? 1 : 0);
        for (const auto &button : {shuffle_, repeat_, autoplay_}) {
            button->setAlpha(queue ? 1 : 0);
        }
        place();
    };
    for (const auto &button : {shuffle_, repeat_, autoplay_}) {
        button->setUserInteractionEnabled(queue);
    }
    lyricsFrame_->setUserInteractionEnabled(lyrics);
    queue_->view()->setUserInteractionEnabled(queue);
    animated ? void(View::animateSpring(0.45, 0.1, 0, 0, {}, changes)) : changes();
}

void PlayerController::loadLyrics() {
    const auto address = Engine::shared().state().address;
    // Beside the picture they are always asked for, to know whether there are.
    if (address.empty() || address == lyricsAddress_ || !(isWide() || mode_ == PlayerMode::Lyrics)) {
        return;
    }
    lyricsAddress_ = address;
    lyrics_->showMessage("…");
    const auto weak = std::weak_ptr(std::static_pointer_cast<PlayerController>(shared_from_this()));
    Engine::shared().page("lyrics:" + address, [weak, address](Page page) {
        const auto controller = weak.lock();
        if (!controller || controller->lyricsAddress_ != address) {
            return;
        }
        const bool wordless = !page.error.empty() || page.sections.empty();
        wordless ? controller->lyrics_->showMessage("There are no lyrics for this song.")
                 : controller->lyrics_->show(page);
        if (std::exchange(controller->wordless_, wordless) != wordless && controller->isWide()) {
            controller->setMode(controller->mode_, true);
        }
    });
}

void PlayerController::stateChanged() {
    const auto &state = Engine::shared().state();
    if (state.address != address_) {
        address_ = state.address;
        setMode(mode_, view()->window() != nullptr);
    }
    backdrop_->setURL(state.cover);
    artwork_->setURL(state.cover);
    cover_->setURL(state.cover);
    title_->setText(state.address.empty() ? "Not Playing" : state.title);
    artist_->setText(state.artist);
    favorite_->setEnabled(!state.address.empty());
    more_->setEnabled(!state.address.empty());
    more_->setMenu(state.address.empty() ? nullptr : songMenu(state.song(), more_, open_));
    play_->setImage(symbol(state.playing ? "pause.fill" : "play.fill", 42));
    setToolTip(play_, state.playing ? "Pause" : "Play");
    updateColors();
    if (!volume_->isTracking()) {
        volume_->setValue(float(state.volume));
    }
    updateTime();
    lyrics_->setActive(shown() == PlayerMode::Lyrics);
}

void PlayerController::updateColors() {
    const auto &state = Engine::shared().state();
    const Color front = shades_.front;
    title_->setTextColor(front);
    artist_->setTextColor(front.withAlphaComponent(0.75f));
    for (const auto &label : {elapsed_, remaining_}) {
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
    setToolTip(favorite_, favorite ? "Undo Favorite" : "Favorite");
    favorite_->setTintColor(front);
    more_->setTintColor(front);
    setChosen(shuffle_, "shuffle", state.shuffle, true, shades_);
    setChosen(repeat_, "repeat", state.repeat, true, shades_);
    setChosen(autoplay_, "infinity", state.autoplay, true, shades_);
    setChosen(lyricsButton_, "quote.bubble", shown() == PlayerMode::Lyrics, false, shades_);
    setChosen(queueButton_, "list.bullet", shown() == PlayerMode::Queue, false, shades_);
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
    const bool was = isWide();
    size_ = view()->bounds().size;
    was == isWide() ? place() : setMode(mode_, false);
}

void PlayerController::placeLow() {
    const auto size = size_;
    const auto safe = view()->safeAreaInsets();
    const double side = size.height;
    // It melts into the color at its right side only.
    artwork_->setMetrics(0, side, side * 1.3, 0.85);
    artwork_->setFrame({0, 0, size.width, size.height});
    // Measured on a photo of an iPhone, from the middle.
    const double begin = std::max(side, safe.left + side * 0.9) + 28;
    const double width = std::min(size.width - begin - std::max(safe.right + 16, 60.0), 520.0);
    const double middle = size.height / 2;
    const bool alone = mode_ == PlayerMode::Cover;
    const double name = alone ? middle - 127 : std::max(safe.top, 20.0) + 12;
    title_->setFrame({begin, name, width - 90, 26});
    artist_->setFrame({begin, name + 24, width - 90, 25});
    favorite_->setFrame({begin + width - 82, name + 3, 44, 44});
    more_->setFrame({begin + width - 37, name + 3, 44, 44});
    timeline_->setFrame({begin, middle - 63, width, 28});
    elapsed_->setFrame({begin, middle - 38, 80, 16});
    remaining_->setFrame({begin + width - 80, middle - 38, 80, 16});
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
    placeWords(begin, width, name + 56, last - 28, name + 60, last - 28);
}

void PlayerController::placeWords(
    double begin, double room, double above, double below, double options, double end
) {
    const lightmorph::Size words{room + 2 * LyricsView::margin, std::max(1.0, below - above)};
    lyricsFrame_->setFrame({begin - LyricsView::margin, above, words.width, words.height});
    lyricsMask_->setFrame({0, 0, words.width, words.height});
    lyrics_->setAnchor(isWide() ? 0.36 : 0.17);
    lyrics_->setFrame({0, 0, words.width, words.height});
    constexpr double spacing = 12;
    constexpr double capsule = 36;
    const double option = (room - 2 * spacing) / 3;
    double x = begin;
    for (const auto &button : {shuffle_, repeat_, autoplay_}) {
        button->setFrame({x, options, option, capsule});
        x += option + spacing;
    }
    const double list = options + capsule + 8;
    queue_->view()->setFrame({begin - 20, list, room + 40, std::max(0.0, end - list)});
}

void PlayerController::place() {
    const auto size = size_;
    const auto safe = view()->safeAreaInsets();
    backdrop_->setFrame({0, 0, size.width, size.height});
    const bool wide = isWide();
    const bool whole = wide || isLow() || mode_ == PlayerMode::Cover;
    artwork_->setAlpha(whole ? 1 : 0);
    cover_->setAlpha(whole ? 0 : 1);
    grabber_->setHidden(wide);
    close_->setHidden(!wide);
    close_->setFrame({safe.left + 20, std::max(safe.top, 20.0), 46, 46});
    grabber_->setFrame({size.width / 2 - 40, std::max(safe.top - (isLow() ? 26 : 16.5), -6.5), 80, 44});
    // Beside a low picture there is only room for them or for the words.
    const double controls = isLow() && mode_ != PlayerMode::Cover ? 0 : 1;
    for (const auto &view : std::initializer_list<std::shared_ptr<View>>{
             timeline_, elapsed_, remaining_, backward_, play_, forward_, volume_
         }) {
        view->setAlpha(controls);
    }
    if (isLow()) {
        placeLow();
        return;
    }

    // Those of a phone are measured on a recording of an iPhone, and those of a wide window on the player of a Mac.
    const double width = wide ? std::clamp(size.height * 0.6, 400.0, 660.0) : std::min(size.width - 58, 440.0);
    const double center = wide ? std::max(width / 2 + 60, size.width * 0.275) : size.width / 2;
    const double left = center - width / 2;
    const double tight = size.height < 780 ? 16 : 0;
    double y = size.height - std::max(safe.bottom + 10, 44.0);
    const auto middle = [&](const std::shared_ptr<Button> &button, double part, double side) {
        button->setFrame({left + width * part - side / 2, y - side / 2, side, side});
    };
    if (wide) {
        // All in a line, for the picture to be larger.
        middle(lyricsButton_, 20 / width, 40);
        volume_->setFrame({left + 64, y - 17, width - 184, 34});
        middle(routes_, 1 - 76 / width, 48);
        middle(queueButton_, 1 - 20 / width, 40);
    } else {
        middle(lyricsButton_, 0.19, 40);
        middle(routes_, 0.5, 48);
        middle(queueButton_, 0.81, 40);
        y -= 50;
        volume_->setFrame({left, y - 17, width, 34});
    }
    y -= wide ? 82 : 94 - 2 * tight;
    middle(backward_, 0.21, 60);
    middle(play_, 0.5, 72);
    middle(forward_, 0.79, 60);
    y -= 75 - tight;
    elapsed_->setFrame({left, y - 8, 80, 16});
    remaining_->setFrame({left + width - 80, y - 8, 80, 16});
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
    if (whole) {
        title_->setFrame({left, name, width - buttons, 26});
        artist_->setFrame({left, name + 24, width - buttons, 25});
        placeButtons(name + 25);
        cover_->setFrame({0, 0, size.width, size.width});
        // Without its edges, if it has to be larger to reach the name. A wide window has it whole.
        const double side = wide ? name - 30 : std::clamp(name - 40, size.width, size.width * 1.25);
        artwork_->setMetrics(center - side / 2, side, name + 10, 0.85);
        artwork_->setFrame({0, 0, size.width, size.height});
        picture_ = {center - side / 2, 0, side, side};
    } else {
        constexpr double side = 60;
        cover_->setFrame({left, top, side, side});
        title_->setFrame({left + side + 12, top + 6, width - side - 12 - buttons, 24});
        artist_->setFrame({left + side + 12, top + 31, width - side - 12 - buttons, 22});
        placeButtons(top + side / 2);
        artwork_->setFrame({0, 0, size.width, size.height});
    }

    // Where the words and the queue go.
    const double begin = wide ? std::max(center + width / 2 + 72, size.width * 0.51) : left;
    const double room = wide ? std::min(size.width - begin - 56, 720.0) : width;
    const double above = wide ? std::max(safe.top, 20.0) : top + 66;
    const double below = wide ? size.height - 20 : y - 10;
    placeWords(begin, room, above, below, wide ? above + 24 : top + 80, wide ? size.height : y - 24);
}

} // namespace music
