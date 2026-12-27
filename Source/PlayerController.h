#pragma once

#include "Cells.h"
#include "LyricsView.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/Slider/Slider.h"

namespace music {

class PageController;

enum class PlayerMode { Cover, Lyrics, Queue };

// The song that plays over its own picture, with its words or what follows: in its place, or beside it where the
// window is wide. It fills the window.
class PlayerController final : public morphglass::ViewController {
    public:
    // It grows from what `source` gives. `open` goes to a page, which is not over the player.
    static std::shared_ptr<PlayerController> create(
        PlayerMode mode,
        std::function<std::shared_ptr<morphglass::View>()> source,
        std::function<void(const std::shared_ptr<morphglass::View> &)> openRoutes,
        std::function<void(const Item &)> open
    );
    void setMode(PlayerMode mode, bool animated);

    morphglass::StatusBarStyle preferredStatusBarStyle() const override {
        return morphglass::StatusBarStyle::LightContent;
    }

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;
    void viewDidAppear(bool animated) override;
    void viewWillDisappear(bool animated) override;

    private:
    void stateChanged();
    void updateTime();
    void updateClock();
    void loadLyrics();
    void place();
    // As the player of a phone on its side: the picture at the left, and all the rest beside it.
    void placeLow();
    // Where the words and the queue go. The buttons over the queue have their own top.
    void placeWords(double begin, double room, double above, double below, double options, double end);
    bool isLow() const {
        return size_.height < 560 && size_.width > size_.height;
    }
    // Whether the words and the queue go beside the picture, which makes room for them.
    bool isWide() const {
        return size_.width >= 900 && !isLow();
    }
    // What shows. Beside the picture there is always something: the words or, for a song without them, what follows.
    PlayerMode shown() const {
        if (!isWide()) {
            return mode_;
        }
        return mode_ == PlayerMode::Queue || wordless_ || address_.empty() ? PlayerMode::Queue : PlayerMode::Lyrics;
    }
    // Writes over the picture with its colors.
    void updateColors();

    PlayerMode mode_ = PlayerMode::Cover;
    lightmorph::Size size_{0, 0};
    // Where the picture is whole.
    lightmorph::Rect picture_;
    std::function<void(const std::shared_ptr<morphglass::View> &)> openRoutes_;
    std::function<void(const Item &)> open_;
    std::string address_;
    std::string lyricsAddress_;
    // Whether the last song that was asked for has no lyrics.
    bool wordless_ = false;
    // While it is in sight and a song plays.
    std::shared_ptr<morphglass::Timer> clock_;
    bool appeared_ = false;
    Shades shades_{morphglass::Color(0.12f, 0.12f, 0.13f), morphglass::Color::white()};
    std::shared_ptr<Backdrop> backdrop_;
    std::shared_ptr<Artwork> artwork_;
    // They close it: the one of phones, and the one of wide windows.
    std::shared_ptr<morphglass::Control> grabber_;
    std::shared_ptr<morphglass::Button> close_;
    // Beside the name, while the words or the queue show.
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> artist_;
    std::shared_ptr<morphglass::Button> favorite_;
    // What it shows, and of which song.
    bool favoriteShown_ = false;
    std::string favoriteOf_;
    std::shared_ptr<morphglass::Button> more_;
    PlayingMenu menu_;
    std::shared_ptr<morphglass::Slider> timeline_;
    std::shared_ptr<morphglass::Label> elapsed_;
    std::shared_ptr<morphglass::Label> remaining_;
    std::shared_ptr<morphglass::Button> shuffle_;
    std::shared_ptr<morphglass::Button> backward_;
    std::shared_ptr<morphglass::Button> play_;
    std::shared_ptr<morphglass::Button> forward_;
    std::shared_ptr<morphglass::Button> repeat_;
    std::shared_ptr<morphglass::Button> autoplay_;
    std::shared_ptr<morphglass::Slider> volume_;
    std::shared_ptr<morphglass::Button> lyricsButton_;
    std::shared_ptr<morphglass::Button> routes_;
    std::shared_ptr<morphglass::Button> queueButton_;
    // Its edges fade.
    std::shared_ptr<morphglass::View> lyricsFrame_;
    std::shared_ptr<morphglass::GradientView> lyricsMask_;
    std::shared_ptr<LyricsView> lyrics_;
    std::shared_ptr<PageController> queue_;
};

} // namespace music
