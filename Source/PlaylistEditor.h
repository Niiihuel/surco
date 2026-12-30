#pragma once

#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Views/AsyncImageView/AsyncImageView.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/Button/Button.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Morphglass/Views/Label/Label.h"
#include "Morphglass/Views/Switch/Switch.h"
#include "Morphglass/Views/TextField/TextField.h"
#include <array>

namespace music {

// The name of a playlist and what is said of it, for a new one or for one that there is.
class PlaylistEditor final : public morphglass::ViewController {
    public:
    struct Words {
        // Empty for a new one.
        std::string name;
        std::string description;
        // Whether anybody can find it, which only a new one asks.
        bool shown = true;
    };
    // Gets why it was not saved, or nothing.
    using Answer = std::function<void(const std::string &error)>;
    using Save = std::function<void(const Words &words, const Answer &answer)>;

    // For a navigation controller of its own. With the address of the playlist in `photoOf` its picture can be changed.
    static std::shared_ptr<PlaylistEditor> create(Words words, const std::string &cover, Save save, std::string photoOf = {});

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;
    void viewWillAppear(bool animated) override;
    void viewDidAppear(bool animated) override;

    private:
    bool isNew() const {
        return words_.name.empty();
    }
    // What the fields have.
    Words written() const;
    void update();
    void save();
    void close();
    std::shared_ptr<PlaylistEditor> self();

    Words words_;
    std::string url_;
    std::string photoOf_;
    std::shared_ptr<morphglass::Button> photo_;
    // The one that was just uploaded, over the cover that there was.
    std::shared_ptr<morphglass::ImageView> picture_;
    Save save_;
    std::shared_ptr<morphglass::BarButtonItem> close_;
    std::shared_ptr<morphglass::BarButtonItem> done_;
    // On a computer, in place of those and of the bar.
    std::shared_ptr<morphglass::Label> heading_;
    std::shared_ptr<morphglass::Button> cancelButton_;
    std::shared_ptr<morphglass::Button> doneButton_;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<morphglass::TextField> name_;
    std::shared_ptr<morphglass::TextField> description_;
    std::shared_ptr<morphglass::Label> label_;
    std::shared_ptr<morphglass::Switch> shown_;
    std::array<std::shared_ptr<morphglass::View>, 2> lines_;
};

} // namespace music
