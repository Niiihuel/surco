#pragma once

#include "Engine.h"
#include "Morphglass/Gestures/TapGestureRecognizer/TapGestureRecognizer.h"
#include "Morphglass/Views/ScrollView/ScrollView.h"
#include <algorithm>
#include <optional>

namespace music {

class LyricLine;

struct Syllable {
    uint64_t start = 0;
    uint64_t end = 0;
    std::string text;
    // How much of the width of its word is before its end.
    double reach = 1;
};

struct SungWord {
    uint64_t start = 0;
    uint64_t end = 0;
    std::string text;
    // Where it begins in the line, in UTF-16.
    size_t offset = 0;
    std::vector<Syllable> syllables;

    // How much of its width was sung. Each syllable takes its own time to go through what it has of it.
    double sung(uint64_t position) const;
};

// Those of a line, by what the engine says of when they are sung.
std::vector<SungWord> wordsOf(const std::string &text, const std::string &times);

// Each of its letters, or none where they change with those beside them or go over another one: only of the writings
// that are known not to.
std::vector<std::string> lettersOf(std::string_view text);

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
    // Where the line that is sung goes, from the top. It takes effect with the next line.
    void setAnchor(double anchor) {
        anchor_ = std::max(76.0, anchor);
    }
    // Takes what each line means from the page of the same lyrics.
    void translate(const Page &page);
    // Whether any of the lines has a translation, and whether they show, each under its line.
    bool isTranslated() const;
    void setTranslates(bool translates);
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
    double anchor_ = 76;
    bool translates_ = false;
    // Of the lines, which are larger in a wide window.
    double scale_ = 1;
    std::optional<double> timestamp_;
    // Since a finger looked for a line.
    double untouched_ = 1e9;
};

} // namespace music
