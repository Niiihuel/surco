#include "Transport.h"
#include "App.h"
#include "Morphglass/Application/Window.h"
#include "Morphglass/Events/EventDispatcher.h"
#include "Words.h"

using namespace morphglass;

namespace music {
namespace {
constexpr double fullWidth = 700;
constexpr double button = 40;
// The track of the kit's slider is 7 points, and there are two lines of text over it.
constexpr double timelineScale = 0.55;

std::function<void()> perform(MusicAction action) {
    return [action] { Engine::shared().perform(action); };
}
} // namespace

std::shared_ptr<Transport> Transport::create(Handlers handlers) {
    auto view = std::make_shared<Transport>();
    view->handlers_ = std::move(handlers);
    view->install();
    return view;
}

void Transport::install() {
    song_ = std::make_shared<Control>();
    song_->addAction(
        [this](const std::shared_ptr<Control> &) { handlers_.openPlayer(PlayerMode::Cover); },
        ControlEvent::TouchUpInside
    );
    cover_ = makeCover(6);
    title_ = makeLabel(14, FontWeight::Semibold);
    artist_ = makeLabel(12, FontWeight::Regular, Color::secondaryLabel());
    song_->addSubview(cover_);
    song_->addSubview(title_);
    song_->addSubview(artist_);
    addSubview(song_);
    timeline_ = makeTimeline();
    timeline_->setMinimumTrackTintColor(Color::secondaryLabel());
    timeline_->setTransform(lightmorph::Transform3D::scale(1, timelineScale));
    addSubview(timeline_);

    shuffle_ = makeSymbolButton("shuffle", 16, tr("Shuffle"), [] {
        Engine::shared().perform(MusicActionShuffle, !Engine::shared().state().shuffle);
    });
    backward_ = makeSymbolButton("backward.fill", 18, tr("Previous"), perform(MusicActionPrevious));
    play_ = makeSymbolButton("play.fill", 22, tr("Play"), perform(MusicActionToggle));
    forward_ = makeSymbolButton("forward.fill", 18, tr("Next"), perform(MusicActionNext));
    repeat_ = makeSymbolButton("repeat", 16, tr("Repeat"), [] {
        Engine::shared().perform(MusicActionRepeat, !Engine::shared().state().repeat);
    });
    more_ = makeSymbolButton("ellipsis", 17, tr("More"), {});
    more_->setShowsMenuAsPrimaryAction(true);
    lyrics_ = makeSymbolButton("quote.bubble", 17, tr("Lyrics"), [this] { handlers_.openPlayer(PlayerMode::Lyrics); });
    queue_ = makeSymbolButton("list.bullet", 17, tr("Playing Next"), [this] { handlers_.openPlayer(PlayerMode::Queue); });
    volume_ = makeSymbolButton("airplay.audio", 17, "AirPlay", [this] {
        handlers_.openRoutes(volume_);
    });
    for (const auto &view : {shuffle_, backward_, play_, forward_, repeat_, more_, lyrics_, queue_, volume_}) {
        addSubview(view);
    }
    Engine::shared().observe(shared_from_this(), [this] { update(); });
    update();
}

void Transport::update() {
    const auto &state = Engine::shared().state();
    const bool empty = state.address.empty();
    cover_->setURL(smallCover(state.cover));
    title_->setText(state.heading());
    artist_->setText(state.byline());
    play_->setImage(symbol(state.playing ? "pause.fill" : "play.fill", 22));
    setToolTip(play_, state.playing ? tr("Pause") : tr("Play"));
    shuffle_->setTintColor(state.shuffle ? accentColor() : Color::label());
    shuffle_->setSelected(state.shuffle);
    repeat_->setTintColor(state.repeat ? accentColor() : Color::label());
    repeat_->setSelected(state.repeat);
    for (const auto &view : {backward_, play_, forward_, more_, lyrics_, queue_}) {
        view->setEnabled(!empty);
    }
    menu_.update(more_, handlers_.open);
    updateTime();
    setNeedsLayout();
}

void Transport::updateTime() {
    const auto duration = Engine::shared().state().duration;
    if (duration > 0 && !timeline_->isTracking()) {
        timeline_->setValue(float(double(Engine::shared().position()) / double(duration)));
    }
}

void Transport::updateClock() {
    const bool runs = window() && !timeline_->isHidden() && Engine::shared().state().playing;
    if (runs && !clock_) {
        clock_ = Timer::create(1, true, [this](Timer &) {
            // Nothing is drawn under the player.
            if (shell().transport()) {
                updateTime();
            }
        });
        window()->eventDispatcher()->addTimer(clock_);
    } else if (!runs && clock_) {
        std::exchange(clock_, nullptr)->invalidate();
    }
}

void Transport::didMoveToWindow() {
    View::didMoveToWindow();
    if (timeline_) {
        updateClock();
    }
}

lightmorph::Size Transport::sizeThatFits(lightmorph::Size size) const {
    return {std::min({size.width, fullWidth, room_ > 0 ? room_ : fullWidth}), size.height};
}

void Transport::traitCollectionDidChange(const TraitCollection &previous) {
    View::traitCollectionDidChange(previous);
    setNeedsLayout();
}

std::shared_ptr<View> Transport::zoomSource() {
    if (traitCollection().horizontalSizeClass == UserInterfaceSizeClass::Regular) {
        return cover_;
    }
    return shared_from_this();
}

bool Transport::isInline() const {
    return inline_.value_or(traitCollection().tabAccessoryEnvironment == TabAccessoryEnvironment::Inline);
}

std::shared_ptr<Transport> Transport::twin() const {
    auto twin = create({});
    twin->inline_ = isInline();
    twin->cover_->setAlpha(0);
    twin->setUserInteractionEnabled(false);
    return twin;
}

void Transport::layoutSubviews() {
    const auto size = bounds().size;
    // Of the glass it is in: the player grows from here with these corners.
    layer()->setCornerRadius(size.height / 2);
    const bool full = traitCollection().horizontalSizeClass == UserInterfaceSizeClass::Regular && size.width > 560;
    const bool inlined = isInline();
    for (const auto &view : {shuffle_, backward_, repeat_, more_, lyrics_, queue_, volume_}) {
        view->setHidden(!full);
    }
    const auto &state = Engine::shared().state();
    const bool timed = full && !state.address.empty() && state.duration > 0;
    timeline_->setHidden(!timed);
    updateClock();
    // It fades as the bar closes.
    forward_->setAlpha(!full && inlined ? 0 : 1);
    forward_->setUserInteractionEnabled(full || !inlined);
    const double top = (size.height - button) / 2;
    const double cover = full ? 34 : 30;
    const auto placeSong = [&](double left, double right) {
        song_->setFrame({left, 0, std::max(0.0, right - left), size.height});
        cover_->setFrame({0, (size.height - cover) / 2, cover, cover});
        const double text = cover + 10;
        const double width = std::max(0.0, right - left - text - 8);
        const bool alone = artist_->text().empty();
        const double raise = timed ? 4 : 0;
        title_->setFrame({text, alone ? 0 : size.height / 2 - 17 - raise, width, alone ? size.height : 18});
        artist_->setFrame({text, size.height / 2 + 1 - raise, width, 15});
        artist_->setHidden(alone);
        timeline_->setBounds({0, 0, width, 14 / timelineScale});
        timeline_->setCenter({left + text + width / 2, size.height - 8});
    };
    if (full) {
        double left = 14;
        for (const auto &view : {shuffle_, backward_, play_, forward_, repeat_}) {
            view->setFrame({left, top, button, button});
            left += button + 4;
        }
        double right = size.width - 14;
        for (const auto &view : {volume_, queue_, lyrics_, more_}) {
            right -= button;
            view->setFrame({right, top, button, button});
        }
        placeSong(left + 14, right);
        return;
    }
    const double trailing = inlined ? 8 : 12;
    forward_->setFrame({size.width - trailing - button, top, button, button});
    const double play = inlined ? size.width - trailing - button : size.width - trailing - 2 * button - 4;
    play_->setFrame({play, top, button, button});
    placeSong(14, play);
}

} // namespace music
