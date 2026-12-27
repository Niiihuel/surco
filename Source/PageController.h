#pragma once

#include "Cells.h"
#include "Morphglass/Controllers/SearchController/SearchController.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Events/Timer/Timer.h"
#include "Morphglass/Views/CollectionViewCompositionalLayout/CollectionViewCompositionalLayout.h"

namespace music {

// Any page of the engine: its sections, in a collection.
class PageController final : public morphglass::ViewController,
                             public morphglass::CollectionViewDataSource,
                             public morphglass::CollectionViewDelegate,
                             public morphglass::SearchControllerDelegate,
                             public morphglass::SearchResultsUpdating {
    public:
    // `links` go before the page, where the width is compact.
    static std::shared_ptr<PageController>
    create(std::string address, std::string title, std::vector<Item> links = {});
    // What is in the section, which was read already.
    static std::shared_ptr<PageController> create(Section section);
    // Finds what the field says over the categories.
    static std::shared_ptr<PageController> createSearch();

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
        placeArtwork();
    }

    // MARK: SearchControllerDelegate
    void willPresentSearchController(morphglass::SearchController &search) override;
    void willDismissSearchController(morphglass::SearchController &search) override;

    // MARK: SearchResultsUpdating
    void updateSearchResults(morphglass::SearchController &search) override;

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;
    void viewWillAppear(bool animated) override;
    void traitCollectionDidChange(const morphglass::TraitCollection &previous) override;

    private:
    void load();
    void show(Page page);
    void rebuild();
    void showFailure(const std::string &reason);
    void showSearches();
    void placeTransport();
    void updateItems();
    void moveUpcoming(morphglass::PanGestureRecognizer &gesture);
    // Whether it is about one thing that has a picture.
    bool hasPicture() const;
    // Where the picture is, from edge to edge or beside what the page is about where there is room for both.
    struct Hero {
        double left = 0;
        double side = 0;
        double end = 0;
        // Where what is beside it begins in the header, or 0.
        double beside = 0;
    };
    Hero hero() const;
    // Whether it can be kept in the library.
    bool canSave() const {
        return address_.starts_with("spotify:") && signedIn_;
    }
    void updatePicture();
    // With the content, and larger while it is pulled down.
    void placeArtwork();
    // What it is about.
    Item subject() const;
    std::function<void(const Item &)> opening();
    void stateChanged();
    bool isCompact() const;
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
    double beside_ = 0;
    std::optional<Shades> shades_;
    std::shared_ptr<morphglass::CollectionView> collection_;
    std::function<void(const Item &)> opener_;
    // What the card over the menu opens.
    Item previewed_;
    std::shared_ptr<PageController> results_;
    std::shared_ptr<morphglass::Timer> typing_;
    // Tells an answer that came late from the one it waits for.
    unsigned request_ = 0;
    bool loaded_ = false;
    bool signedIn_ = false;
    std::string playing_;
    uint64_t queue_ = 0;
};

// The navigation of a tab, which begins with the page.
std::shared_ptr<morphglass::ViewController> makeNavigation(const std::shared_ptr<PageController> &page);

} // namespace music
