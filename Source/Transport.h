#pragma once

#include "Cells.h"
#include "PlayerController.h"

namespace music {

// The player in the glass capsule at the bottom: the song and two buttons beside a phone's tabs, and every
// control where there is room.
class Transport final : public morphglass::View {
    public:
    struct Handlers {
        std::function<void(PlayerMode)> openPlayer;
        // From the button.
        std::function<void(const std::shared_ptr<morphglass::View> &)> openRoutes;
        std::function<void(const Item &)> open;
    };
    static std::shared_ptr<Transport> create(Handlers handlers);

    // What the player grows from: all of it, or only the picture where there is much beside it.
    std::shared_ptr<morphglass::View> zoomSource();
    const std::shared_ptr<morphglass::AsyncImageView> &cover() const {
        return cover_;
    }
    // Another that looks like it, without the picture, for what grows from it.
    std::shared_ptr<Transport> twin() const;
    // The widest it can be.
    void setRoom(double room) {
        room_ = room;
    }

    lightmorph::Size sizeThatFits(lightmorph::Size size) const override;

    protected:
    void layoutSubviews() override;
    void traitCollectionDidChange(const morphglass::TraitCollection &previous) override;
    void didMoveToWindow() override;

    private:
    void install();
    void update();
    void updateTime();
    // It runs only while the time shows and changes.
    void updateClock();

    // Whether it is between a phone's tabs, with less room.
    bool isInline() const;

    Handlers handlers_;
    // Of a twin, which is not there itself.
    std::optional<bool> inline_;
    double room_ = 0;
    std::shared_ptr<morphglass::Control> song_;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> artist_;
    std::shared_ptr<morphglass::Slider> timeline_;
    std::shared_ptr<morphglass::Timer> clock_;
    std::shared_ptr<morphglass::Button> shuffle_;
    std::shared_ptr<morphglass::Button> backward_;
    std::shared_ptr<morphglass::Button> play_;
    std::shared_ptr<morphglass::Button> forward_;
    std::shared_ptr<morphglass::Button> repeat_;
    std::shared_ptr<morphglass::Button> more_;
    PlayingMenu menu_;
    std::shared_ptr<morphglass::Button> lyrics_;
    std::shared_ptr<morphglass::Button> queue_;
    std::shared_ptr<morphglass::Button> volume_;
};

} // namespace music
