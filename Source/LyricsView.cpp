#include "LyricsView.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Text/StringLayout/StringLayout.h"
#include "Scene/BlurFilter.h"
#include "Typeset/TextLayout.h"
#include "Words.h"
#include <algorithm>
#include <cmath>
#include <sstream>

using namespace morphglass;

namespace music {
namespace {
// Measured on a recording of an iPhone.
constexpr double lineSize = 34;
constexpr double lineSpacing = 23;
// Measured on a picture of tvOS 27, for lines that are read from far away.
constexpr double televisionSpacing = 45;
constexpr double unsung = 0.38;
constexpr double dim = 0.24;
// The translation, below its line, and how much of it shows while the line is sung.
constexpr double translationSize = 19;
constexpr double translationSpacing = 8;
constexpr double translationAlpha = 0.55;
// How long the light takes to fade ahead of the voice, in points.
constexpr double edge = 25;
// How much a word rises while it is sung.
constexpr double rise = 2;
// A word that is held rises letter by letter as the light gets to each, and shines, until a bit after it ends. Measured
// on a video of Chroma: from one second on, unless it has many letters for that time.
constexpr uint64_t heldTime = 1000;
constexpr uint64_t heldLetterTime = 150;
constexpr double heldRise = 2;
constexpr uint64_t heldRelease = 500;
constexpr double glowBlur = 5;
constexpr double glowAlpha = 0.75;
constexpr uint64_t lead = 250;
// How long the lines wait where a finger left them.
constexpr double patience = 3;
constexpr double restHeight = 30;
constexpr double dot = 11;

double spacing() {
    return isOnTelevision() ? televisionSpacing : lineSpacing;
}

size_t utf16Length(std::string_view text) {
    size_t length = 0;
    for (const char byte : text) {
        const auto value = static_cast<unsigned char>(byte);
        length += (value & 0xc0) != 0x80;
        length += value >= 0xf0;
    }
    return length;
}

double part(uint64_t position, uint64_t from, uint64_t to) {
    return position >= to ? 1.0 : position <= from ? 0.0 : double(position - from) / double(to - from);
}
} // namespace

std::vector<std::string> lettersOf(std::string_view text) {
    constexpr std::pair<uint32_t, uint32_t> apart[] = {
        {0x20, 0x2ff}, {0x370, 0x58f}, {0x1e00, 0x1fff}, {0x2010, 0x2027}, {0x3001, 0x3098}, {0x309b, 0x9fff}, {0xac00, 0xd7a3}
    };
    std::vector<std::string> letters;
    while (!text.empty()) {
        const auto first = static_cast<unsigned char>(text.front());
        const size_t bytes = first < 0x80 ? 1 : first < 0xe0 ? 2 : first < 0xf0 ? 3 : 4;
        if (bytes > text.size()) {
            return {};
        }
        uint32_t code = bytes == 1 ? first : first & (0x7f >> bytes);
        for (size_t i = 1; i < bytes; ++i) {
            code = code << 6 | (static_cast<unsigned char>(text[i]) & 0x3f);
        }
        if (std::ranges::none_of(apart, [code](const auto &range) { return code >= range.first && code <= range.second; })) {
            return {};
        }
        letters.emplace_back(text.substr(0, bytes));
        text.remove_prefix(bytes);
    }
    return letters;
}

double SungWord::sung(uint64_t position) const {
    double sung = 0;
    for (const auto &syllable : syllables) {
        sung += (syllable.reach - sung) * part(position, syllable.start, syllable.end);
    }
    return sung;
}

std::vector<SungWord> wordsOf(const std::string &text, const std::string &times) {
    std::vector<SungWord> words;
    std::istringstream stream(times);
    for (size_t at = 0; stream >> std::ws;) {
        // One with a plus goes on with the word before it.
        const bool goesOn = stream.peek() == '+' && !words.empty();
        at += goesOn || words.empty() ? 0 : 1;
        Syllable syllable;
        size_t bytes = 0;
        if (!(stream >> syllable.start >> syllable.end >> bytes) || at + bytes > text.size()) {
            break;
        }
        syllable.text = text.substr(at, bytes);
        if (!goesOn) {
            words.push_back({.start = syllable.start, .offset = utf16Length(std::string_view(text).substr(0, at))});
        }
        auto &word = words.back();
        word.text += syllable.text;
        word.end = std::max(word.end, syllable.end);
        word.syllables.push_back(std::move(syllable));
        at += bytes;
    }
    return words;
}

class LyricLine final : public View {
    public:
    // `times` is what the engine says of its words.
    static std::shared_ptr<LyricLine>
    create(
        std::string text, uint64_t start, const std::string &times, double size, double alpha,
        const std::string &translation = {}
    ) {
        auto line = std::make_shared<LyricLine>();
        line->start = start;
        line->text_ = std::move(text);
        line->alpha_ = alpha;
        line->size_ = size;
        line->font_ = Font::systemFont(size, FontWeight::Bold);
        line->install(times);
        line->setTranslation(translation);
        return line;
    }

    void setTranslation(const std::string &translation) {
        if (translation.empty()) {
            return;
        }
        if (!translation_) {
            translation_ = makeLabel();
            translation_->setNumberOfLines(0);
            translation_->setAlpha(0);
            addSubview(translation_);
        }
        translation_->setText(translation);
    }

    uint64_t start = 0;
    // Of the last word, or zero if it is not known. Of a rest, that of the line that follows.
    uint64_t end = 0;

    bool isRest() const {
        return text_.empty();
    }

    // Takes the width, and says how tall it is.
    double fit(double width, double scale) {
        if (isRest()) {
            for (size_t i = 0; i < dots_.size(); ++i) {
                dots_[i]->setFrame({double(i) * (dot + 9), (restHeight - dot) / 2, dot, dot});
            }
            group_->setBounds({0, 0, 3 * dot + 18, restHeight});
            group_->setCenter({(3 * dot + 18) / 2, restHeight / 2});
            return height_ = restHeight;
        }
        font_ = Font::systemFont(size_ * scale, FontWeight::Bold);
        whole_->setFont(font_);
        // As the label breaks it.
        ParagraphStyle paragraph;
        paragraph.lineBreakMode = whole_->lineBreakMode();
        paragraph.lineBreakStrategy = whole_->lineBreakStrategy();
        layout_ = StringLayout::create(
            AttributedString(text_, TextAttributes{.font = font_, .paragraphStyle = paragraph}), traitCollection(),
            {{width, 1e6}, 0}
        );
        height_ = std::ceil(layout_->size().height);
        whole_->setFrame({0, 0, width, height_});
        group_->setFrame({0, 0, width, height_});
        if (translation_) {
            translation_->setFont(Font::systemFont(translationSize * scale, FontWeight::Semibold));
            const double height = std::ceil(translation_->sizeThatFits({width, 1e6}).height);
            translation_->setFrame({0, height_ + translationSpacing, width, height});
            translationHeight_ = translationSpacing + height;
        }
        dropWords();
        if (current_) {
            makeWords();
        }
        return height_;
    }

    // None while a rest is not now.
    double height() const {
        return isRest() && !current_ ? 0 : height_ + (translates_ ? translationHeight_ : 0);
    }

    bool isTranslated() const {
        return translation_ != nullptr;
    }

    void setTranslates(bool translates) {
        translates_ = translates;
        if (translation_) {
            View::animate(0.35, [&] { updateTranslation(); });
        }
    }

    void setCurrent(bool current) {
        current_ = current;
        const bool parts = isRest() || !words_.empty();
        if (current && !isRest()) {
            makeWords();
        }
        const auto weak = std::weak_ptr(std::static_pointer_cast<LyricLine>(shared_from_this()));
        View::animate(
            0.35,
            [&] {
                group_->setAlpha(current && parts ? 1 : 0);
                if (whole_) {
                    whole_->setAlpha(!current ? alpha_ : parts ? 0 : 1);
                }
                updateTranslation();
            },
            [weak](bool) {
                // Every layer of the window is gone through in each frame, also those that nobody sees.
                if (const auto line = weak.lock(); line && !line->current_) {
                    line->dropWords();
                }
            }
        );
    }

    void sing(uint64_t position) {
        if (isRest()) {
            const double all = part(position, start, end);
            for (size_t i = 0; i < dots_.size(); ++i) {
                dots_[i]->setAlpha(0.25 + 0.75 * std::clamp(all * 3 - double(i), 0.0, 1.0));
            }
            // They breathe, and leave with the voice.
            const double left = end > position ? double(end - position) / 1000 : 0;
            const double breath = 1 + 0.08 * std::sin(double(position - std::min(position, start)) / 1000 * 2.2);
            const double scale = breath * std::clamp(left / 0.35, 0.01, 1.0);
            group_->setTransform(lightmorph::Transform3D::scale(scale, scale));
            return;
        }
        for (auto &word : words_) {
            const double sung = word.sung(position);
            const double left = 1 - part(position, word.end, word.end + heldRelease);
            const double held = word.glow ? left * left * (3 - 2 * left) : 0;
            if (word.parts.empty() || (sung == word.shown && held == word.held)) {
                continue;
            }
            word.shown = sung;
            word.held = held;
            const double reached = sung * (word.width + edge);
            for (const auto &part : word.parts) {
                const auto size = part.view->bounds().size;
                const double risen = std::clamp((reached - part.left) / (size.width + edge), 0.0, 1.0);
                const auto moved =
                    lightmorph::Transform3D::translation(0, -(rise + heldRise * held) * risen * (2 - risen), 0);
                const lightmorph::Point center{reached - (word.width + edge) / 2 - part.left, size.height / 2};
                part.view->setTransform(moved);
                part.lit.reach(risen, center);
                if (part.shine) {
                    part.shine->setTransform(moved);
                    part.shineLit.reach(risen, center);
                }
            }
            if (word.glow) {
                word.glow->setAlpha(glowAlpha * held);
            }
        }
    }

    // Comes closer to that blur. Whether it is still on its way.
    bool blur(double radius, double elapsed) {
        const double now = blur_->radius();
        if (now == radius) {
            return false;
        }
        const double next = radius + (now - radius) * std::exp(-9 * elapsed);
        blur_->setRadius(std::abs(next - radius) < 0.02 ? radius : next);
        return true;
    }

    private:
    // The bright copy of a text, which shows as far as its light.
    struct Lit {
        std::shared_ptr<View> bright = nullptr;
        std::shared_ptr<View> light = nullptr;

        // A mask takes passes of its own, so it has one only while the light goes through it.
        void reach(double part, lightmorph::Point center) const {
            const bool passes = part > 0 && part < 1;
            bright->setHidden(part <= 0);
            if (passes) {
                light->setCenter(center);
            }
            if (passes != (bright->mask() != nullptr)) {
                bright->setMask(passes ? light : nullptr);
            }
        }
    };

    // A word, or a letter of one that is held.
    struct Part {
        std::shared_ptr<View> view;
        Lit lit;
        // From the left of the word.
        double left = 0;
        // Its copy in the glow, if the word has one.
        std::shared_ptr<View> shine = nullptr;
        Lit shineLit = {};
    };

    struct Word : SungWord {
        // How much of it shows as sung.
        double shown = -1;
        double held = 0;
        double width = 0;
        std::vector<Part> parts;
        // Of one that is held.
        std::shared_ptr<View> glow = nullptr;

        bool isHeld(size_t letters) const {
            const uint64_t time = end > start ? end - start : 0;
            return letters > 0 && time >= heldTime && time >= heldLetterTime * letters;
        }
    };

    void install(const std::string &times) {
        setUserInteractionEnabled(false);
        blur_->setRadius(0);
        layer()->setFilters({blur_});
        group_ = std::make_shared<View>();
        group_->setAlpha(0);
        addSubview(group_);
        if (isRest()) {
            for (auto &view : dots_) {
                view = std::make_shared<View>();
                view->setBackgroundColor(Color::white());
                view->layer()->setCornerRadius(dot / 2);
                group_->addSubview(view);
            }
            return;
        }
        whole_ = makeLabel();
        whole_->setNumberOfLines(0);
        whole_->setText(text_);
        whole_->setAlpha(alpha_);
        addSubview(whole_);
        for (auto &word : wordsOf(text_, times)) {
            end = std::max(end, word.end);
            words_.push_back({std::move(word)});
        }
    }

    void updateTranslation() {
        if (translation_) {
            // The words of a song without times are whole, and so is what they mean.
            translation_->setAlpha(!translates_ ? 0 : current_ || alpha_ == 1 ? translationAlpha : alpha_);
        }
    }

    std::shared_ptr<Label> makeLabel() const {
        auto label = std::make_shared<Label>();
        label->setFont(font_);
        label->setTextColor(Color::white());
        return label;
    }

    // A text whose bright copy shows as far as its light, which goes through a word of that width.
    std::pair<std::shared_ptr<View>, Lit>
    makeLit(const std::string &text, lightmorph::Point origin, double wordWidth, bool dark) const {
        const auto bright = makeLabel();
        bright->setText(text);
        const auto size = bright->sizeThatFits({1e6, 1e6});
        const lightmorph::Rect whole{0, 0, size.width, size.height};
        const auto view = std::make_shared<View>();
        view->setFrame({origin.x, origin.y, size.width, size.height});
        if (dark) {
            const auto unlit = makeLabel();
            unlit->setText(text);
            unlit->setAlpha(unsung);
            unlit->setFrame(whole);
            view->addSubview(unlit);
        }
        const double width = wordWidth + edge;
        const auto light = GradientView::create(Gradient::linear(
            {{Color::black(), 0}, {Color::black(), wordWidth / width}, {Color::clear(), 1}}, {0, 0.5}, {1, 0.5}
        ));
        light->setFrame({-width, -4, width, size.height + 8});
        bright->setFrame(whole);
        bright->setHidden(true);
        view->addSubview(bright);
        return {view, {bright, light}};
    }

    void dropWords() {
        for (auto &word : words_) {
            for (const auto &part : word.parts) {
                part.view->removeFromSuperview();
            }
            if (word.glow) {
                word.glow->removeFromSuperview();
            }
            word.parts.clear();
            word.glow = nullptr;
            word.shown = -1;
        }
    }

    // Only of the line that is sung: the others are whole.
    void makeWords() {
        if (!layout_ || words_.empty() || !words_[0].parts.empty()) {
            return;
        }
        const auto &lines = layout_->lines();
        for (auto &word : words_) {
            const auto line = std::ranges::find_if(lines, [&](const auto &metrics) {
                return word.offset < metrics.location + metrics.length;
            });
            if (line == lines.end()) {
                break;
            }
            const auto caret = [&, index = size_t(line - lines.begin())](size_t offset, double otherwise) {
                const auto place = layout_->typesetLayout().caretOffsets(index, word.offset + offset);
                return place ? place->primary : otherwise;
            };
            const double left = std::min<double>(caret(0, 0), caret(utf16Length(word.text), 1e6));
            const auto whole = makeLabel();
            whole->setText(word.text);
            const auto size = whole->sizeThatFits({1e6, 1e6});
            const double top = line->baseline.y - whole->firstBaselineOffsetFromTop();
            word.width = size.width;
            size_t offset = 0;
            for (auto &syllable : word.syllables) {
                offset += utf16Length(syllable.text);
                const bool last = &syllable == &word.syllables.back();
                syllable.reach =
                    last ? 1 : std::clamp(std::abs(caret(offset, left) - left) / std::max(1.0, word.width), 0.0, 1.0);
            }
            const auto letters = lettersOf(word.text);
            if (!word.isHeld(letters.size())) {
                const auto [view, lit] = makeLit(word.text, {left, top}, word.width, true);
                word.parts.push_back({view, lit});
                group_->addSubview(view);
                continue;
            }
            word.glow = std::make_shared<View>();
            word.glow->setFrame({left, top, size.width, size.height});
            word.glow->setAlpha(0);
            const auto blur = std::make_shared<lightmorph::BlurFilter>();
            blur->setRadius(glowBlur);
            word.glow->layer()->setFilters({blur});
            group_->addSubview(word.glow);
            offset = 0;
            for (const auto &letter : letters) {
                const double from = caret(offset, left) - left;
                const auto [view, lit] = makeLit(letter, {left + from, top}, word.width, true);
                const auto [shine, shineLit] = makeLit(letter, {from, 0}, word.width, false);
                word.parts.push_back({view, lit, from, shine, shineLit});
                group_->addSubview(view);
                word.glow->addSubview(shine);
                offset += utf16Length(letter);
            }
        }
    }

    std::string text_;
    double size_ = lineSize;
    Font font_ = Font::systemFont(lineSize);
    double alpha_ = 1;
    // Of the line alone.
    double height_ = 0;
    double translationHeight_ = 0;
    bool current_ = false;
    bool translates_ = false;
    std::vector<Word> words_;
    std::shared_ptr<const StringLayout> layout_;
    std::shared_ptr<Label> whole_;
    std::shared_ptr<Label> translation_;
    // The words, or the dots of a rest.
    std::shared_ptr<View> group_;
    std::array<std::shared_ptr<View>, 3> dots_;
    std::shared_ptr<lightmorph::BlurFilter> blur_ = std::make_shared<lightmorph::BlurFilter>();
};

LyricsView::LyricsView() = default;
LyricsView::~LyricsView() = default;

void LyricsView::clear() {
    for (const auto &line : lines_) {
        line->removeFromSuperview();
    }
    lines_.clear();
    times_.clear();
    current_ = SIZE_MAX;
    width_ = 0;
    untouched_ = 1e9;
}

void LyricsView::add(std::shared_ptr<LyricLine> line) {
    addSubview(line);
    lines_.push_back(std::move(line));
}

void LyricsView::show(const Page &page) {
    clear();
    synced_ = page.detail == "synced";
    for (const auto &section : page.sections) {
        for (const auto &item : section.items) {
            auto line = LyricLine::create(
                item.name, item.milliseconds, item.detail, synced_ ? lineSize : 24, synced_ ? dim : 1, item.subtitle
            );
            line->setTranslates(translates_);
            if (!lines_.empty() && lines_.back()->isRest()) {
                lines_.back()->end = line->start;
            }
            // Not over the end of the last one.
            const uint64_t early = line->start > lead ? line->start - lead : 0;
            times_.push_back(lines_.empty() ? early : std::clamp(lines_.back()->end, early, line->start));
            add(std::move(line));
        }
    }
    if (!page.subtitle.empty()) {
        add(LyricLine::create(tr("Written by: ") + page.subtitle, UINT64_MAX, {}, 17, synced_ ? dim : 0.6));
    }
    if (!tap_) {
        tap_ = std::make_shared<TapGestureRecognizer>();
        tap_->addTarget(std::static_pointer_cast<LyricsView>(shared_from_this()), &LyricsView::tapped);
        addGestureRecognizer(tap_);
    }
    tap_->setEnabled(synced_);
    setContentOffset({0, 0});
    setNeedsLayout();
    setActive(active_);
}

void LyricsView::showMessage(const std::string &message) {
    clear();
    synced_ = false;
    add(LyricLine::create(message, 0, {}, 24, 0.6));
    setContentOffset({0, 0});
    setNeedsLayout();
}

void LyricsView::translate(const Page &page) {
    size_t i = 0;
    for (const auto &section : page.sections) {
        for (const auto &item : section.items) {
            if (i < lines_.size()) {
                lines_[i]->setTranslation(item.subtitle);
                lines_[i++]->setTranslates(translates_);
            }
        }
    }
    // Every line again makes room for its own.
    width_ = 0;
    setNeedsLayout();
}

bool LyricsView::isTranslated() const {
    return std::ranges::any_of(lines_, &LyricLine::isTranslated);
}

void LyricsView::setTranslates(bool translates) {
    if (translates_ == translates) {
        return;
    }
    translates_ = translates;
    for (const auto &line : lines_) {
        line->setTranslates(translates);
    }
    if (width_ > 0) {
        // Those that move make room for them, or close it.
        follow(current_);
    }
}

void LyricsView::setActive(bool active) {
    active_ = active;
    timestamp_.reset();
    if (active) {
        setNeedsAnimationUpdate();
    }
}

void LyricsView::layoutSubviews() {
    ScrollView::layoutSubviews();
    const double width = bounds().size.width;
    if (width != width_ && width > 2 * margin) {
        width_ = width;
        scale_ = isOnTelevision() ? 1.4 : std::clamp((width - 2 * margin) / 480, 1.0, 1.4);
        for (const auto &line : lines_) {
            line->fit(width - 2 * margin, scale_);
        }
        View::performWithoutAnimation([&] { setContentOffset({0, place()}); });
    }
    if (active_ && isDragging()) {
        setNeedsAnimationUpdate();
    }
}

double LyricsView::place() {
    const double anchor = anchor_;
    // Those that do not move begin where the edge ends its fade.
    double top = synced_ ? anchor : std::max(12.0, bounds().size.height * 0.12);
    double offset = 0;
    for (size_t i = 0; i < lines_.size(); ++i) {
        const double height = lines_[i]->height();
        if (i == current_) {
            offset = top - anchor;
        }
        // Not its frame, which its transform is part of.
        lines_[i]->setBounds({0, 0, width_ - 2 * margin, height});
        lines_[i]->setCenter({width_ / 2, top + height / 2});
        top += height > 0 ? height + spacing() * scale_ : 0;
    }
    // The last line can reach its place.
    setContentSize({width_, top + (synced_ ? std::max(0.0, bounds().size.height - anchor - 60) : 20)});
    return offset;
}

void LyricsView::follow(size_t line) {
    const auto shown = [this](size_t i) { return lines_[i]->center().y - contentOffset().y; };
    std::vector<double> before(lines_.size());
    for (size_t i = 0; i < lines_.size(); ++i) {
        before[i] = shown(i);
    }
    if (line != current_) {
        if (current_ < lines_.size()) {
            lines_[current_]->setCurrent(false);
        }
        current_ = line;
        if (line < lines_.size()) {
            lines_[line]->setCurrent(true);
        }
    }
    const double kept = contentOffset().y;
    const double offset = place();
    const bool looks = untouched_ < patience;
    setContentOffset({0, looks ? kept : offset});
    const double height = bounds().size.height;
    for (size_t i = 0; i < lines_.size(); ++i) {
        const double moved = before[i] - shown(i);
        const bool visible = std::min(before[i], shown(i)) < height + 100 && std::max(before[i], shown(i)) > -100;
        if (std::abs(moved) < 0.5 || !visible) {
            continue;
        }
        View::performWithoutAnimation([&] {
            lines_[i]->setTransform(lightmorph::Transform3D::translation(0, moved, 0));
        });
        // Those below come after, one behind the other.
        const double delay = i > line && line < lines_.size() ? std::min(0.04 * double(i - line), 0.24) : 0;
        View::animateSpring(0.6, 0, 0, delay, {}, [&] { lines_[i]->setTransform({}); });
    }
}

bool LyricsView::advanceAnimations(double timestamp) {
    const bool pending = ScrollView::advanceAnimations(timestamp);
    if (!active_ || !synced_ || times_.empty() || width_ <= 0 || !std::isfinite(timestamp)) {
        return pending;
    }
    // More often, the light of a word looks the same and costs twice. The lines that move do it on their own.
    if (timestamp_ && timestamp > *timestamp_ && timestamp - *timestamp_ < 1.0 / 75) {
        return true;
    }
    const double elapsed = timestamp_ ? std::clamp(timestamp - *timestamp_, 0.0, 0.1) : 0;
    timestamp_ = timestamp;
    const bool looked = untouched_ < patience;
    untouched_ = isDragging() || isDecelerating() ? 0 : untouched_ + elapsed;
    const bool looks = untouched_ < patience;

    const auto position = Engine::shared().position();
    const auto next = std::ranges::upper_bound(times_, position);
    const size_t line = next == times_.begin() ? SIZE_MAX : size_t(next - times_.begin()) - 1;
    if (line != current_ || (looked && !looks)) {
        follow(line);
    }
    if (current_ < lines_.size()) {
        lines_[current_]->sing(position);
    }
    bool moving = looks;
    const size_t center = current_ < lines_.size() ? current_ : 0;
    for (size_t i = 0; i < lines_.size(); ++i) {
        const double distance = i > center ? double(i - center) : double(center - i) * 1.5;
        // Those of a television are all sharp.
        const double radius = looks || i == current_ || isOnTelevision() ? 0 : std::min(0.9 + distance * 0.55, 4.0);
        moving = lines_[i]->blur(radius, elapsed) || moving;
    }
    return pending || moving || Engine::shared().state().playing;
}

void LyricsView::tapped(TapGestureRecognizer &gesture) {
    const auto point = gesture.locationInView(shared_from_this());
    for (size_t i = 0; point && i < times_.size(); ++i) {
        const double half = (lines_[i]->height() + spacing() * scale_) / 2;
        if (lines_[i]->height() > 0 && std::abs(point->y - lines_[i]->center().y) <= half) {
            untouched_ = 1e9;
            Engine::shared().perform(MusicActionSeek, double(lines_[i]->start));
            return;
        }
    }
}

} // namespace music
