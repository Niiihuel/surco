#pragma once

#include "Cells.h"
#include "Portrait.h"
#include "Morphglass/Controllers/SearchController/SearchController.h"
#include "Morphglass/Controllers/TabBarController/Tab.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/CollectionView/CollectionViewDragAndDrop.h"
#include "Morphglass/Views/CollectionViewCompositionalLayout/CollectionViewCompositionalLayout.h"
#include "Morphglass/Views/ContentUnavailable/ContentUnavailableConfiguration.h"
#include <set>

namespace music {

// Any page of the engine: its sections, in a collection.
class PageController final : public morphglass::ViewController,
                             public morphglass::CollectionViewDataSource,
                             public morphglass::CollectionViewDelegate,
                             public morphglass::CollectionViewDragDelegate,
                             public morphglass::SearchControllerDelegate,
                             public morphglass::SearchResultsUpdating {
    public:
    // `links` go before the page, where the width is compact.
    static std::shared_ptr<PageController>
    create(std::string address, std::string title, std::vector<Item> links = {});
    // What is in the section, which was read already.
    static std::shared_ptr<PageController> create(Section section);
    // Finds what the field says over the categories: first while it is written, and then only that, kind by kind.
    static std::shared_ptr<PageController> createSearch();
    // Hears whether what was chosen was done.
    using Chosen = std::function<void(const Item &item, std::function<void(bool done)> answer)>;
    // Its songs, or the playlists that songs can be added to, for `chosen` to get those that are pressed.
    static std::shared_ptr<PageController> createPicker(std::string address, std::string title, Chosen chosen);

    // Goes to what the item is, or plays it.
    void open(const Item &item);
    // What `open` calls for what is not a song, instead of the navigation it is in.
    void setOpener(std::function<void(const Item &)> opener) {
        opener_ = std::move(opener);
    }

    // MARK: CollectionViewDataSource
    size_t numberOfSections(morphglass::CollectionView &) override;
    size_t numberOfItemsInSection(morphglass::CollectionView &, size_t section) override;
    std::shared_ptr<morphglass::CollectionViewCell>
    cellForItemAtIndexPath(morphglass::CollectionView &view, const morphglass::IndexPath &path) override;
    std::shared_ptr<morphglass::CollectionReusableView> viewForSupplementaryElementOfKind(
        morphglass::CollectionView &view, const std::string &kind, const morphglass::IndexPath &path
    ) override;

    // MARK: CollectionViewDelegate
    bool shouldHighlightItemAtIndexPath(morphglass::CollectionView &, const morphglass::IndexPath &path) override;
    void didSelectItemAtIndexPath(morphglass::CollectionView &view, const morphglass::IndexPath &path) override;
    bool implementsContextMenuConfiguration() const override {
        return true;
    }
    bool canMoveItemAtIndexPath(morphglass::CollectionView &, const morphglass::IndexPath &) override;
    void moveItemAtIndexPath(
        morphglass::CollectionView &, const morphglass::IndexPath &from, const morphglass::IndexPath &to
    ) override;
    void willPerformPreviewActionForMenuWithConfiguration(
        morphglass::CollectionView &, const morphglass::ContextMenuConfiguration &configuration
    ) override;
    std::shared_ptr<morphglass::ContextMenuConfiguration> contextMenuConfigurationForItemsAtIndexPaths(
        morphglass::CollectionView &, const std::vector<morphglass::IndexPath> &paths, lightmorph::Point
    ) override;

    void scrollViewDidScroll(morphglass::ScrollView &) override {
        placeFinder();
        placeArtwork();
    }
    void scrollViewWillBeginDragging(morphglass::ScrollView &) override;
    void scrollViewWillEndDragging(
        morphglass::ScrollView &, lightmorph::Point velocity, lightmorph::Point &targetContentOffset
    ) override;
    void scrollViewDidEndDragging(morphglass::ScrollView &, bool willDecelerate) override {
        if (!willDecelerate) {
            hideFinder();
        }
    }
    void scrollViewDidEndDecelerating(morphglass::ScrollView &) override {
        hideFinder();
    }

    // MARK: CollectionViewDragDelegate
    std::vector<morphglass::DragItem>
    itemsForBeginningDrag(morphglass::CollectionView &, const morphglass::IndexPath &path) override;

    std::optional<morphglass::PreviewParameters>
    dragPreviewParametersForItemAtIndexPath(morphglass::CollectionView &, const morphglass::IndexPath &path) override;

    // MARK: SearchControllerDelegate
    void willPresentSearchController(morphglass::SearchController &search) override;
    void willDismissSearchController(morphglass::SearchController &search) override;
    void didDismissSearchController(morphglass::SearchController &search) override;

    // MARK: SearchResultsUpdating
    void updateSearchResults(morphglass::SearchController &search) override;

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;
    void viewWillAppear(bool animated) override;
    void viewDidAppear(bool animated) override;
    void viewWillDisappear(bool animated) override;
    std::shared_ptr<morphglass::View> preferredFocusedView() override;
    void traitCollectionDidChange(const morphglass::TraitCollection &previous) override;

    private:
    void load();
    void show(Page page);
    void rebuild();
    void showFailure(const std::string &reason);
    void showSearches();
    // Until what the page has now comes.
    void showLoading();

    void showMessage(morphglass::ContentUnavailableConfiguration message);

    void placeMessage();
    // Songs that would go well in the playlist.
    void suggest();
    // Puts the song in the playlist, or gives it to whom it is chosen for.
    void add(const Item &song);
    void libraryChanged();
    void placeTransport();
    // A phone on its side has them over the picture of a page. As on a television, there are none in what a tab opens.
    void placeTabs(bool animated);
    // Whether it has what was found for some words.
    bool isFound() const {
        return address_.starts_with("search:") || address_.starts_with("find:");
    }
    void updateItems(bool animated = false);
    void setItems(std::vector<std::shared_ptr<morphglass::BarButtonItem>> items, bool animated = false);
    std::shared_ptr<morphglass::View> firstToFocus();
    void focusFirst();
    void makeVoice();
    // Of a search: goes on with what is written, or with these words.
    void submit();
    void submit(const std::string &words);
    // Goes from what is being written to what it finds, or back.
    void setSubmitted(bool submitted);
    // Says after the words where they are looked for, once they are not being written.
    void placeWhere();
    void placeKinds();
    // Goes back to what was being searched, once the page that it led to is closed.
    void resumeSearch();
    void moveUpcoming(morphglass::PanGestureRecognizer &gesture);
    // Whether it is about one thing that has a picture.
    bool hasPicture() const;
    bool isArtist() const {
        return address_.find(":artist:") != std::string::npos;
    }
    // Where the picture is: in the middle, from edge to edge, or in the header.
    struct Hero {
        double left = 0;
        double side = 0;
        double end = 0;
        // Where the words over it begin in the header, or less than 0 with all below it.
        double beside = -1;
        Artwork::Edge edge;
        // Of an artist where there is room: from side to side, with the name over it.
        bool whole = false;
        // Of anything else where there is room: the cover as it is, which goes with the list.
        bool framed = false;
    };
    Hero hero() const;
    // The header, wherever it is. Null while it is out of sight.
    std::shared_ptr<HeaderCell> header() const;
    void configureHeader(HeaderCell &cell);
    // On a television it stays at the left of the songs, below its picture, if there is something to say there.
    bool leads() const {
        return lead_ && !(page_.cover.empty() && page_.title.empty());
    }
    void placeLead();
    // On a television a page that says nothing of itself has its Play in the bar: a row of its own would touch the section's.
    bool playsFromBar() const;
    // Whether it can be kept in the library.
    bool canSave() const {
        return isCatalog(address_) && !isPassing(address_) && library_ && !own_;
    }
    // The search says where it looks.
    void updatePicture();
    // How far the content is from where it rests, with the field over it hidden.
    double scrolled() const;
    // The search among the songs of the page. A phone has its field over the content, as far as it is pulled down.
    void makeFinder();
    void showFinder();
    // Whether going back closes it, on a television.
    void holdBack(bool holds);
    void placeFinder();
    void hideFinder();
    // With the content, and larger while it is pulled down.
    void placeArtwork();
    // The video of a song of an artist goes over their picture, and plays while it is seen.
    void updateFilm();
    // An artist's picture becomes a circle and their name the title of the page, as they go up.
    void placePortrait();
    // What it is about.
    Item subject() const;
    std::function<void(const Item &)> opening();
    void stateChanged();
    bool isCompact() const;
    // A phone on its side or a television: it has room for the words only beside a picture, and for more than one shelf
    // only with smaller covers.
    bool isLow() const;
    std::shared_ptr<PageController> self();
    std::shared_ptr<morphglass::CollectionLayoutSection>
    layout(size_t index, const morphglass::CollectionLayoutEnvironment &environment) const;

    std::string address_;
    std::vector<Item> links_;
    // The page that was read, and what of it shows.
    Page page_;
    std::vector<Section> sections_;
    // The picture behind.
    std::shared_ptr<Artwork> artwork_;
    std::shared_ptr<CoverName> coverName_;
    // Of an album or a playlist on a television, which has them out of the list: the header, its picture, and the
    // colors of it behind all.
    std::shared_ptr<HeaderCell> lead_;
    std::shared_ptr<morphglass::AsyncImageView> cover_;
    std::shared_ptr<Backdrop> backdrop_;
    double beside_ = -1;
    bool appeared_ = false;
    // The video was asked for.
    bool filmed_ = false;
    bool filmUpright_ = false;
    std::shared_ptr<Portrait> portrait_;
    std::shared_ptr<morphglass::Label> name_;
    // Of the name, in the content of the page.
    lightmorph::Rect nameFrame_;
    // How far the page has gone up when the picture is a circle, and when it is gone.
    double rounds_ = 0;
    double sinks_ = 0;
    // Whether it goes into the camera as a drop.
    bool drops_ = false;
    std::optional<Shades> shades_;
    std::shared_ptr<morphglass::CollectionView> collection_;
    std::function<void(const Item &)> opener_;
    // What the card over the menu opens.
    Item previewed_;
    std::shared_ptr<PageController> results_;
    // What was being searched when another page was opened over it, which ends it: the words, where, and whether they
    // were asked for. The results stay as they were.
    struct Paused {
        std::string words;
        size_t scope = 0;
        bool submitted = false;
    };
    std::optional<Paused> paused_;
    // After the words in the field.
    std::shared_ptr<morphglass::Label> where_;
    // Of the results of a search: whether it was asked for, instead of being written yet, and the kinds of what it
    // found, over all of it.
    bool finds_ = false;
    bool submitted_ = false;
    std::shared_ptr<KindBar> kinds_;
    // Of a television: beside the field, what hears what to search.
    std::shared_ptr<morphglass::Control> voice_;
    bool focused_ = false;
    // And what plays, in the bar.
    std::shared_ptr<morphglass::BarButtonItem> playing_;
    // What was found before, as it shows over the categories where there is room.
    std::vector<Item> found_;
    // Of what the page is about.
    std::shared_ptr<morphglass::SearchController> finder_;
    std::shared_ptr<PageController> matches_;
    // What the field adds to the bar while it is there.
    double finderHeight_ = 0;
    // What the songs that are pressed play from, if it is not this page.
    std::string from_;
    Chosen chosen_;
    // Of a picker: what it has while nothing is searched, and the words that its playlists have.
    std::string base_;
    std::string filter_;
    // Of what was found, the only kind that shows, or nothing for all of it.
    std::string kind_;
    // The songs that were added here.
    std::set<std::string> added_;
    std::vector<Item> suggested_;
    std::shared_ptr<morphglass::Timer> typing_;
    // Tells an answer that came late from the one it waits for.
    unsigned request_ = 0;
    bool loaded_ = false;
    double messageTop_ = 0;
    bool library_ = false;
    bool canDownload_ = false;
    std::string service_;
    // The button that leads to a later version of the app is there.
    bool updates_ = false;
    // A playlist that can be changed.
    bool own_ = false;
    uint64_t queue_ = 0;
    unsigned change_ = 0;
};

// The navigation of a tab, which begins with the page.
std::shared_ptr<morphglass::ViewController> makeNavigation(const std::shared_ptr<morphglass::ViewController> &page);

// Whether the page is of one thing, with a picture and buttons that play it.
bool hasHeader(const std::string &address);

// In the bar of a television, in place of the tabs: where the app is, which opens the sidebar.
std::shared_ptr<morphglass::BarButtonItem> sidebarItem(const morphglass::Tab &tab);
// And in place of the small player: what plays, which opens the whole one.
std::shared_ptr<morphglass::BarButtonItem> playingItem();

} // namespace music
