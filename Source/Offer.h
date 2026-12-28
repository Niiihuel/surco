#pragma once

#include "Artwork.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Record.h"
#include <array>
#include <functional>
#include <memory>
#include <string>

namespace morphglass {
class Button;
class Label;
class VisualEffectView;
} // namespace morphglass

namespace music {

// Something new, and what to do about it.
struct Offer {
    // From side to side at the top, and its colors in all of it. Without it there is a record with the bars of the app.
    std::string cover;
    std::string title;
    std::string text;
    // Between the text and the buttons, as tall as it says that it fits. It can be null.
    std::shared_ptr<morphglass::View> more;
    // The button that does it and the one that leaves, which do not show if they say nothing.
    std::string go;
    std::string leave;
    // Without it the first one leaves too.
    std::function<void()> act;
    // Something is being done, so the record plays.
    bool busy = false;
};

// Shows one as Apple does: a sheet from the bottom of a phone, with its buttons one over the other, and a card in the
// window of a computer or a tablet, with them side by side.
class OfferController final : public morphglass::ViewController {
    public:
    static std::shared_ptr<OfferController> create(Offer offer);
    // In place of the one before.
    void show(Offer offer);

    protected:
    void viewDidLoad() override;
    void viewWillAppear(bool animated) override;
    void viewWillDisappear(bool animated) override;
    void viewDidLayoutSubviews() override;
    void traitCollectionDidChange(const morphglass::TraitCollection &previous) override;

    private:
    struct Measures;
    std::shared_ptr<OfferController> self();
    Measures measures();
    // Takes the look of where it shows, and as much of it as what it says needs.
    void fit();
    // Its colors, its fonts and what its buttons say.
    void dress();
    // Places everything in a sheet of that size, and gives how tall one of that width is with all of it.
    double place(lightmorph::Size size, bool measuring);

    Offer offer_;
    // Over the window that is behind, on a computer.
    std::shared_ptr<morphglass::VisualEffectView> behind_;
    std::shared_ptr<RecordView> record_;
    std::shared_ptr<Artwork> cover_;
    Shades shades_{morphglass::Color(0.11f, 0.11f, 0.12f), morphglass::Color::white()};
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> text_;
    std::array<std::shared_ptr<morphglass::Button>, 2> buttons_;
    // How tall the sheet can be, once it was asked.
    double most_ = 640;
};

} // namespace music
