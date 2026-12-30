#pragma once
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"

#include "Artwork.h"
#include "Engine.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Gestures/PanGestureRecognizer/PanGestureRecognizer.h"
#include "Morphglass/Menus/Menu/Menu.h"
#include "Morphglass/Views/AsyncImageView/AsyncImageView.h"
#include "Morphglass/Views/Slider/Slider.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/Button/Button.h"
#include "Morphglass/Views/CollectionView/CollectionView.h"
#include "Morphglass/Views/GradientView/GradientView.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Morphglass/Views/Label/Label.h"
#include <optional>

namespace music {

morphglass::Color accentColor();

// One of the pictures of the app, in Resources/System.
std::shared_ptr<const morphglass::Image> picture(const std::string &name);

// One of Morphglass's symbols, or of those in Resources.
std::shared_ptr<const morphglass::Image> symbol(
    const std::string &name,
    double size = 17,
    morphglass::ImageSymbolWeight weight = morphglass::ImageSymbolWeight::Regular
);

std::shared_ptr<morphglass::Label>
makeLabel(double size, morphglass::FontWeight weight, morphglass::Color color = morphglass::Color::label());

// A picture with rounded corners, and a note while there is none.
std::shared_ptr<morphglass::AsyncImageView> makeCover(double radius);
// How far the song is, that goes to another part of it once it is let go.
std::shared_ptr<morphglass::Slider> makeTimeline();

// The name of a mix over its cover: Deezer leaves the upper part of those that it makes for someone empty for it.
class CoverName final : public morphglass::View {
    public:
    CoverName();
    // `placed` is told how much of the height of the cover is for it, which is none for most.
    void show(const Item &item, const std::function<void(double part)> &placed = {});

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::Label> label_;
    std::string cover_;
    double part_ = 0;
};

// Such as 3:07.
std::string timeText(uint64_t milliseconds);

// The address of a smaller copy of a picture, for where the whole one is too much.
std::string smallCover(std::string url);

// Shows a view over all of this size, as much larger as a television needs it, and drawn for the pixels that it takes
// there.
void enlarge(morphglass::View &view, lightmorph::Size size);

// A square picture cut to a circle, as wide as this in points.
std::shared_ptr<const morphglass::Image> round(const morphglass::Image &picture, double side);

// That of the largest one, for where it goes from edge to edge.
std::string largeCover(std::string url);
// As large as Deezer has it.
std::string largestCover(std::string url);

// A reason of the engine, which begins in lower case.
std::string sentence(std::string reason);

// What a form is about: its picture, its name and a line about it.
class LeadRow final : public morphglass::View {
    public:
    static constexpr double side = 44;

    // `accessory` goes at the end, if there is one.
    void create(std::shared_ptr<morphglass::View> picture, std::shared_ptr<morphglass::View> accessory = nullptr);
    void configure(const std::string &title, const std::string &detail);
    lightmorph::Size sizeThatFits(lightmorph::Size size) const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::View> picture_;
    std::shared_ptr<morphglass::View> accessory_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> detail_;
};

// The icon of the app, a square of that side.
std::shared_ptr<morphglass::View> makeAppIcon(double side);
// Only its bars, as they are in one of that side.
std::shared_ptr<morphglass::View> makeAppBars(double side);

// Escape takes away what was presented.
void closeWithEscape(morphglass::ViewController &controller);

// Changes what a button of makeSymbolButton says, on hover and to who cannot see it.
void setToolTip(const std::shared_ptr<morphglass::Button> &button, const std::string &label);
// A button with only a symbol, whose label a pointer over it shows.
std::shared_ptr<morphglass::Button> makeSymbolButton(
    const std::string &name, double size, const std::string &label, std::function<void()> action
);

// What can be done with a song. `source` is what a share comes from, and `upcoming` the song's place among those
// that follow, if it is shown there.
std::shared_ptr<morphglass::Menu> songMenu(
    const Item &item,
    std::weak_ptr<morphglass::View> source,
    std::function<void(const Item &)> open,
    std::optional<size_t> upcoming = std::nullopt,
    // One's own that the song is shown in.
    const std::string &playlist = {}
);

// That of what plays, for a button that is there all the time. The engine says each second how far the song is, and
// a new menu each time would shut the one that somebody has open.
class PlayingMenu {
    public:
    void update(const std::shared_ptr<morphglass::Button> &button, const std::function<void(const Item &)> &open);

    private:
    // All that the menu depends on.
    std::string said_;
};

// What can be done with an album, a playlist or an artist, from the button of a bar if there is one.
std::shared_ptr<morphglass::Menu> pageMenu(
    const Item &item, std::weak_ptr<morphglass::View> source, std::weak_ptr<morphglass::BarButtonItem> button = {}
);

// What an item is, in a word.
const char *kindName(MusicKind kind);

// The card of a song over its menu, when it is held.
std::shared_ptr<morphglass::View> makeSongPreview(const Item &item);

// One of a page, whose content is larger on a television.
class PageCell : public morphglass::CollectionViewCell {
    public:
    // In the points that its cells are written in, whatever its scale.
    std::shared_ptr<morphglass::View> contentView();
    bool canBecomeFocused() const override;

    protected:
    void layoutSubviews() override;
    // On a television, around what the cell shows, which begins at its corner, and `beyond` its sides.
    std::optional<morphglass::FocusEffect>
    focusEffect(const morphglass::View &shown, morphglass::FocusStyle style, double beyond = 0) const;

    private:
    std::shared_ptr<morphglass::View> scaled_;
};

// The picture over the name, in a shelf or a grid.
class CoverCell final : public PageCell {
    public:
    void configure(const Item &item);
    void setHighlighted(bool highlighted) override;
    // Below the picture.
    static constexpr double textHeight = 46;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<CoverName> name_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> subtitle_;
    bool round_ = false;
};

// A large picture with the name over it.
class FeatureCell final : public PageCell {
    public:
    void configure(const Item &item);
    void setHighlighted(bool highlighted) override;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<CoverName> name_;
    std::shared_ptr<morphglass::GradientView> shade_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> subtitle_;
    // How much of its height has the name of a mix.
    double named_ = 0;
};

class CategoryCell final : public PageCell {
    public:
    void configure(const Item &item);
    void setHighlighted(bool highlighted) override;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::View> tile_;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<morphglass::GradientView> shade_;
    std::shared_ptr<morphglass::Label> title_;
};

// How much of a search that is proposed was written already, in bytes.
size_t writtenOf(const std::string &query, const std::string &words);

// A search that is proposed, with what was not written yet dimmed.
class QueryCell final : public PageCell {
    public:
    void configure(const std::string &query, const std::string &words);
    static constexpr double height = 54;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::ImageView> mark_;
    std::shared_ptr<morphglass::Label> query_;
    std::shared_ptr<morphglass::View> separator_;
};

// One of the kinds that what was found can be cut down to. The enabled one is the one that shows.
class KindCell final : public PageCell {
    public:
    void configure(const Item &item);
    void setHighlighted(bool highlighted) override;
    void focusDidChange(bool focused) override;
    static double widthFor(const std::string &name);
    static constexpr double height = 36;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    void updateColors();
    bool chosen_ = false;
    std::shared_ptr<morphglass::Label> title_;
};

// All of them, in a row over what was found, which goes under it.
class KindBar final : public morphglass::View,
                      public morphglass::CollectionViewDataSource,
                      public morphglass::CollectionViewDelegate {
    public:
    // `choose` gets the place of the one that was pressed.
    static std::shared_ptr<KindBar>
    create(const std::shared_ptr<morphglass::ScrollView> &over, std::function<void(size_t)> choose);
    void show(const std::vector<std::string> &names, size_t chosen);
    static constexpr double height = 58;

    size_t numberOfSections(morphglass::CollectionView &) override {
        return kinds_.empty() ? 0 : 1;
    }
    size_t numberOfItemsInSection(morphglass::CollectionView &, size_t) override {
        return kinds_.size();
    }
    std::shared_ptr<morphglass::CollectionViewCell>
    cellForItemAtIndexPath(morphglass::CollectionView &view, const morphglass::IndexPath &path) override;
    void didSelectItemAtIndexPath(morphglass::CollectionView &view, const morphglass::IndexPath &path) override;

    protected:
    void layoutSubviews() override;

    private:
    std::vector<Item> kinds_;
    std::function<void(size_t)> choose_;
    std::shared_ptr<morphglass::CollectionView> list_;
};

class SongCell final : public PageCell {
    public:
    // With its number in place of the picture, if it has one. What is not a song opens, and has no menu.
    void configure(const Item &item, size_t number, std::shared_ptr<morphglass::Menu> menu);
    // A handle in place of the menu, that moves it. Null for none.
    void setDragHandler(std::function<void(morphglass::PanGestureRecognizer &)> handler);
    // A button that adds it in place of the menu, or a mark once it was. Null for neither.
    void setAdder(std::function<void()> add, bool added);
    // Whether it plays and is a favorite.
    void updateState();
    // Opens what its three points do, which no remote gets to. False without a menu.
    bool showMenu();
    static constexpr double height = 56;
    static constexpr double numberedHeight = 50;
    // Of those that are not all songs, which say what they are.
    static constexpr double mixedHeight = 78;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    Item item_;
    std::function<void()> add_;
    std::shared_ptr<morphglass::ImageView> star_;
    bool numbered_ = false;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<morphglass::View> shade_;
    std::shared_ptr<morphglass::Label> percent_;
    std::shared_ptr<morphglass::ActivityIndicatorView> downloadSpinner_;
    std::shared_ptr<morphglass::Label> number_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> explicit_;
    std::shared_ptr<morphglass::Label> subtitle_;
    std::shared_ptr<morphglass::ImageView> playing_;
    std::shared_ptr<morphglass::Button> more_;
    std::shared_ptr<morphglass::ImageView> arrow_;
    std::shared_ptr<morphglass::ImageView> handle_;
    std::shared_ptr<morphglass::PanGestureRecognizer> drag_;
    std::function<void(morphglass::PanGestureRecognizer &)> dragged_;
    std::shared_ptr<morphglass::View> separator_;
    bool round_ = false;

    void handleDrag(morphglass::PanGestureRecognizer &gesture);
};

// What a page is about, and the buttons that play it.
class HeaderCell final : public PageCell {
    public:
    // The picture is behind the page. All is beside it, from there on, or in the middle below it if that is negative.
    // With `besideCover()` the header has it, as it is.
    // `save` is told whether to keep it in the library. Null where it cannot be.
    void configure(const Page &page, const std::string &address, double beside, std::function<void(bool)> save);
    void setBeside(double beside);
    // The colors of the picture that is behind.
    void setShades(const Shades &shades);
    void updateButtons();
    // Its buttons do, also where it is not in a list.
    bool canBecomeFocused() const override {
        return false;
    }
    // Something else can show it, while it goes up.
    const std::shared_ptr<morphglass::Label> &title() const {
        return title_;
    }
    // Where a remote begins.
    const std::shared_ptr<morphglass::Button> &play() const {
        return play_;
    }
    // Of what is in place of the picture that a playlist does not have yet.
    static constexpr double tileSide = 220;
    // Where all begins beside a cover with this side.
    static constexpr double besideCover(double side) {
        return side + coverSpacing;
    }
    // `room` is what the picture takes of it.
    static double heightFor(const Page &page, double width, double beside, double room);

    protected:
    void layoutSubviews() override;

    private:
    static constexpr double coverSpacing = 28;
    // Zero for a picture that is behind.
    double coverSide() const {
        return std::max(0.0, beside_ - coverSpacing);
    }

    std::string address_;
    std::optional<Shades> shades_;
    bool hasCover_ = false;
    std::string coverURL_;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<CoverName> name_;
    // In place of the picture that a playlist does not have yet.
    std::shared_ptr<morphglass::View> tile_;
    std::shared_ptr<morphglass::ImageView> mark_;
    bool plays_ = true;
    double beside_ = -1;
    bool saved_ = false;
    std::function<void(bool)> save_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> subtitle_;
    std::shared_ptr<morphglass::Label> detail_;
    std::shared_ptr<morphglass::Button> play_;
    std::shared_ptr<morphglass::Button> shuffle_;
    std::shared_ptr<morphglass::Button> saveButton_;
};

// Adds songs to a playlist.
class AddCell final : public PageCell {
    public:
    void configure(const Item &item);
    void setHighlighted(bool highlighted) override;

    std::optional<morphglass::FocusEffect> focusEffect() const override;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::View> tile_;
    std::shared_ptr<morphglass::ImageView> mark_;
    std::shared_ptr<morphglass::Label> title_;
};

// Behind the songs that would go well in a playlist.
class Card final : public morphglass::CollectionReusableView {
    protected:
    void layoutSubviews() override;
};

// Of the page, over a picture, or of the only list there is, with a line below it.
enum class HeaderStyle { Title, Quiet, List };

// The name of a section, which opens all of it, and something to do with it at the other end.
class SectionHeader final : public morphglass::CollectionReusableView {
    public:
    void configure(
        const std::string &title,
        std::function<void()> open,
        const std::string &actionTitle = {},
        std::function<void()> action = {},
        HeaderStyle style = HeaderStyle::Title
    );
    static constexpr double height = 44;

    protected:
    void layoutSubviews() override;

    private:
    static double inset();
    std::shared_ptr<morphglass::Button> button_;
    std::shared_ptr<morphglass::Button> actionButton_;
    std::shared_ptr<morphglass::View> line_;
    std::function<void()> open_;
    std::function<void()> action_;
};

// How many songs a page has, and how long they last, below them.
class SectionFooter final : public morphglass::CollectionReusableView {
    public:
    void configure(const Section &section);
    static constexpr double height = 40;

    protected:
    void layoutSubviews() override;

    private:
    std::shared_ptr<morphglass::Label> label_;
};

} // namespace music
