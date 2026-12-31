#pragma once

#include "App.h"
#include "Cells.h"
#include "LyricsView.h"
#include "MovingLabel.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Gestures/HoverGestureRecognizer/HoverGestureRecognizer.h"
#include "Morphglass/Gestures/LongPressGestureRecognizer/LongPressGestureRecognizer.h"
#include "Morphglass/Views/Slider/Slider.h"

namespace music {

class PageController;
class PlayerTransition;
class Transport;

enum class PlayerMode { Cover, Lyrics, Queue };

// The song that plays over its own picture, with its words or what follows: in its place, or beside it where the
// window is wide. It fills the window.
class PlayerController final : public morphglass::ViewController {
    public:
    // It grows from the capsule that `source` gives. `open` goes to a page, which is not over the player.
    static std::shared_ptr<PlayerController> create(
        PlayerMode mode,
        std::function<std::shared_ptr<Transport>()> source,
        std::function<void(const std::shared_ptr<morphglass::View> &)> openRoutes,
        std::function<void(const Item &)> open
    );
    void setMode(PlayerMode mode, bool animated);

    // Where its picture is, whole or beside the name.
    struct Picture {
        lightmorph::Rect rect;
        bool whole = true;
        std::shared_ptr<const morphglass::Image> image;
    };
    Picture picture() const;
    // While it opens or closes the picture is there, as opaque as this, and all the rest where it was. Without a place
    // it is over.
    void placePicture(const std::optional<lightmorph::Rect> &rect, double alpha = 1);

    morphglass::StatusBarStyle preferredStatusBarStyle() const override {
        return morphglass::StatusBarStyle::LightContent;
    }

    // Where a remote begins.
    std::shared_ptr<morphglass::View> preferredFocusedView() override {
        return play_;
    }
    // Any key of a remote brings the controls back.
    bool handleKeyEvent(const morphglass::KeyEvent &event) override;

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
    // The video of the song, while its picture is in sight.
    void updateFilm();
    void updateTranslation();
    // Its button, over the words that have one.
    void showTranslation();
    // Of lyrics that came without one. `asked` when somebody just did, who is told if there is none.
    void askTranslation(bool asked);
    // Over the words of a phone, on a television, and over a picture alone, the controls leave some time after the last touch, and any other
    // brings them back.
    void updateRest();
    // Every some hours of music without the remote of a television, whose screen the player keeps on, it asks whether
    // somebody is there. Without an answer the music stops.
    void watchCompany();
    void setAway(bool away);
    void touched(morphglass::LongPressGestureRecognizer &gesture);
    // A mouse brings them back without a click.
    void hovered(morphglass::HoverGestureRecognizer &gesture);
    // As large as it is framed. The one of the last song stays until this one is at hand.
    void showCover();
    void place();
    morphglass::EdgeInsets safeArea();
    // As the player of a phone on its side: the picture at the left, and all the rest beside it.
    void placeLow();
    // As the player of an Apple TV: the picture over its name, the words large beside them, and the controls below. A
    // wide window has it for the picture alone.
    void placeAsTelevision();
    // The name of the song leaves one place and comes to the other, and does not cross the cover on its way.
    void moveName(bool down);
    void placeName();
    // The video of a framed cover, from edge to edge: dark from `name` down, and behind the words that begin at `words`.
    void placeFilm(double name, double words);
    // Where the words and the queue go, and the line that is sung. The buttons over the queue have their own top.
    void placeWords(double begin, double room, double above, double below, double anchor, double options, double end);
    bool isLow() const {
        return size_.height < 560 && size_.width > size_.height;
    }
    // Whether the words and the queue go beside the picture, which makes room for them.
    bool isWide() const {
        return size_.width >= 900 && !isLow();
    }
    // Whether the cover is over its name as it is, and does not melt into the page. Only a video fills the page then.
    bool isFramed() const {
        return isWide() || isOnTelevision();
    }
    // Whether the picture is large, and not beside the name.
    bool isWhole() const {
        return !isFramed() && (isLow() || mode_ == PlayerMode::Cover);
    }
    // Or behind all, with a video.
    bool isLarge() const {
        return isWhole() || (isFramed() && artwork_->showsFilm());
    }
    // Whether a wide window has the picture alone, without the words or what follows.
    bool isAlone() const {
        return alone_ && isWide() && !isOnTelevision();
    }
    // Whether nothing but the video is left, with the title below.
    bool isBare() const {
        return away_ && isAlone() && artwork_->showsFilm();
    }
    // What shows. Beside the picture there is the words or, for a song without them, what follows, until both are put
    // out. A television has the picture alone in the middle for such a song.
    PlayerMode shown() const {
        if (isOnTelevision()) {
            return mode_ == PlayerMode::Lyrics && (wordless_ || address_.empty()) ? PlayerMode::Cover : mode_;
        }
        if (!isWide()) {
            return mode_;
        }
        if (alone_) {
            return PlayerMode::Cover;
        }
        return mode_ == PlayerMode::Queue || wordless_ || address_.empty() ? PlayerMode::Queue : PlayerMode::Lyrics;
    }
    // Writes over the picture with its colors.
    void updateColors();

    PlayerMode mode_ = PlayerMode::Cover;
    lightmorph::Size size_{0, 0};
    // Where the picture is whole, or the cover that a video takes the place of.
    lightmorph::Rect picture_;
    std::shared_ptr<PlayerTransition> transition_;
    // The safe area it keeps while it moves over the screen.
    std::optional<morphglass::EdgeInsets> held_;
    std::function<void(const std::shared_ptr<morphglass::View> &)> openRoutes_;
    std::function<void(const Item &)> open_;
    std::string address_;
    std::string lyricsAddress_;
    // Its lyrics are in another language, and came without a translation.
    bool translatable_ = false;
    // Whether the last song that was asked for has no lyrics.
    bool wordless_ = false;
    std::string filmAddress_;
    bool filmUpright_ = false;
    // What was last shown.
    bool lyricsShown_ = false;
    bool queueShown_ = false;
    bool large_ = true;
    bool alone_ = false;
    bool aloneShown_ = false;
    bool hidesPointer_ = false;
    lightmorph::Point pointer_;
    bool nameMoves_ = false;
    morphglass::Color front_ = morphglass::Color::label();
    bool nameCentered_ = false;
    lightmorph::Rect titlePlace_;
    lightmorph::Rect artistPlace_;
    bool away_ = false;
    std::shared_ptr<morphglass::Timer> rest_;
    std::shared_ptr<morphglass::Timer> company_;
    // The seconds of music since somebody used the remote, and what asks.
    double unattended_ = 0;
    std::weak_ptr<morphglass::ViewController> question_;
    // While it is in sight and a song plays.
    std::shared_ptr<morphglass::Timer> clock_;
    bool appeared_ = false;
    bool played_ = false;
    Shades shades_{morphglass::Color(0.12f, 0.12f, 0.13f), morphglass::Color::white()};
    // What all but the queue is in: the view, or one of a television, which shows it larger.
    std::shared_ptr<morphglass::View> stage_;
    std::shared_ptr<Backdrop> backdrop_;
    std::shared_ptr<Artwork> artwork_;
    // They close it: the one of phones, and the one of wide windows.
    std::shared_ptr<morphglass::Control> grabber_;
    std::shared_ptr<morphglass::Button> close_;
    // Beside the name, while the words or the queue show.
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::string coverURL_;
    std::shared_ptr<MovingLabel> title_;
    std::shared_ptr<MovingLabel> artist_;
    std::shared_ptr<morphglass::Button> favorite_;
    // What it shows, and of which song.
    bool favoriteShown_ = false;
    std::string favoriteOf_;
    std::shared_ptr<morphglass::Button> more_;
    PlayingMenu menu_;
    std::shared_ptr<morphglass::Slider> timeline_;
    // Of a television, over the line: with it a remote goes along the song.
    std::shared_ptr<morphglass::Control> seeker_;
    std::shared_ptr<morphglass::Label> elapsed_;
    std::shared_ptr<morphglass::Label> remaining_;
    // The quality that came, between both.
    std::shared_ptr<morphglass::Label> format_;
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
    std::shared_ptr<morphglass::Button> translate_;
    std::shared_ptr<PageController> queue_;
    // Among what the page has.
    size_t queueIndex_ = 0;
};

} // namespace music
