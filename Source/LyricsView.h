#pragma once

#include "Engine.h"
#include "Morphglass/Gestures/TapGestureRecognizer/TapGestureRecognizer.h"
#include "Morphglass/Views/ScrollView/ScrollView.h"
#include <optional>

namespace music {

class LyricLine;

// The words of a song, which fill with color as they are sung. The other lines are dim, and more blurred the farther
// they are. A tap on a line goes to it.
class LyricsView final : public morphglass::ScrollView {
    public:
    // At both sides of the lines, for their blur.
    static constexpr double margin = 16;

    LyricsView();
    ~LyricsView() override;
    void show(const Page &page);
    // Why there are none.
    void showMessage(const std::string &message);
    // Where the line that is sung goes, as a part of the height. It takes effect with the width.
    void setAnchor(double part) {
        part_ = part;
    }
    // Whether it goes with the song, frame by frame.
    void setActive(bool active);

    protected:
    void layoutSubviews() override;
    bool advanceAnimations(double timestamp) override;

    private:
    void clear();
    void add(std::shared_ptr<LyricLine> line);
    // Where every line goes, and how far the content is, for the line that is sung.
    double place();
    double anchor() const;
    void follow(size_t line);
    void tapped(morphglass::TapGestureRecognizer &gesture);

    std::vector<std::shared_ptr<LyricLine>> lines_;
    // When each line takes its place, which is a bit before it is sung.
    std::vector<uint64_t> times_;
    std::shared_ptr<morphglass::TapGestureRecognizer> tap_;
    bool active_ = false;
    bool synced_ = false;
    size_t current_ = SIZE_MAX;
    double width_ = 0;
    double part_ = 0.17;
    // Of the lines, which are larger in a wide window.
    double scale_ = 1;
    std::optional<double> timestamp_;
    // Since a finger looked for a line.
    double untouched_ = 1e9;
};

} // namespace music
