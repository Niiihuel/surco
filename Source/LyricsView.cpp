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
} // namespace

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
        for (auto &word : words_) {
            if (word.view) {
                word.view->removeFromSuperview();
                word = {word.start, word.end, word.text, word.offset};
            }
        }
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
        View::animate(0.35, [&] {
            group_->setAlpha(current && parts ? 1 : 0);
            if (whole_) {
                whole_->setAlpha(!current ? alpha_ : parts ? 0 : 1);
            }
            updateTranslation();
        });
    }

    void sing(uint64_t position) {
        const auto part = [position](uint64_t from, uint64_t to) {
            return position >= to ? 1.0 : position <= from ? 0.0 : double(position - from) / double(to - from);
        };
        if (isRest()) {
            const double all = part(start, end);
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
            const double sung = part(word.start, word.end);
            if (!word.view || sung == word.sung) {
                continue;
            }
            word.sung = sung;
            const double width = word.view->bounds().size.width + edge;
            word.light->setCenter({(sung - 0.5) * width, word.view->bounds().size.height / 2});
            word.view->setTransform(
                lightmorph::Transform3D::translation(0, -rise * sung * (2 - sung), 0)
            );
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
    struct Word {
        uint64_t start = 0;
        uint64_t end = 0;
        std::string text;
        // Where it begins in the line, as the layout counts.
        size_t offset = 0;
        double sung = -1;
        std::shared_ptr<View> view = nullptr;
        // What shows of the bright copy.
        std::shared_ptr<View> light = nullptr;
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
        std::istringstream stream(times);
        Word word;
        size_t bytes = 0;
        for (size_t at = 0; stream >> word.start >> word.end >> bytes && at + bytes <= text_.size(); at += bytes + 1) {
            word.text = text_.substr(at, bytes);
            word.offset = utf16Length(std::string_view(text_).substr(0, at));
            words_.push_back(word);
            end = std::max(end, word.end);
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

    // Only of the line that is sung: the others are whole.
    void makeWords() {
        if (!layout_ || words_.empty() || words_[0].view) {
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
            const auto index = size_t(line - lines.begin());
            const auto from = layout_->typesetLayout().caretOffsets(index, word.offset);
            const auto to =
                layout_->typesetLayout().caretOffsets(index, word.offset + utf16Length(word.text));
            const double left = std::min(from ? from->primary : 0, to ? to->primary : 1e6);
            const auto dark = makeLabel();
            const auto bright = makeLabel();
            dark->setText(word.text);
            bright->setText(word.text);
            dark->setAlpha(unsung);
            const auto size = dark->sizeThatFits({1e6, 1e6});
            word.view = std::make_shared<View>();
            word.view->setFrame(
                {left, line->baseline.y - dark->firstBaselineOffsetFromTop(), size.width, size.height}
            );
            const double width = size.width + edge;
            const auto light = GradientView::create(Gradient::linear(
                {{Color::black(), 0}, {Color::black(), size.width / width}, {Color::clear(), 1}}, {0, 0.5}, {1, 0.5}
            ));
            light->setFrame({-width, -4, width, size.height + 8});
            for (const auto &label : {dark, bright}) {
                label->setFrame({0, 0, size.width, size.height});
                word.view->addSubview(label);
            }
            bright->setMask(light);
            word.light = light;
            group_->addSubview(word.view);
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
