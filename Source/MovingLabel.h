#pragma once

#include "App.h"
#include "Morphglass/Views/Label/Label.h"
#include "Scene/GradientLayer.h"
#include <array>
#include <cmath>
#include <memory>
#include <optional>
#include <string>

namespace music {

// A line that, on a television, goes by between two soft edges while it does not fit. Elsewhere it is a label.
class MovingLabel final : public morphglass::View {
    public:
    static std::shared_ptr<MovingLabel> create(const morphglass::Font &font) {
        auto view = std::make_shared<MovingLabel>();
        view->setUserInteractionEnabled(false);
        view->fade_->setStartPoint({0, 0.5});
        view->fade_->setEndPoint({1, 0.5});
        for (auto &label : view->labels_) {
            label = std::make_shared<morphglass::Label>();
            label->setFont(font);
            view->addSubview(label);
        }
        view->labels_[1]->setAccessibilityElementsHidden(true);
        return view;
    }

    void setText(const std::string &text) {
        if (labels_[0]->text() == text) {
            return;
        }
        for (const auto &label : labels_) {
            label->setText(text);
        }
        start_.reset();
        setNeedsLayout();
    }

    void setTextColor(const morphglass::Color &color) {
        for (const auto &label : labels_) {
            label->setTextColor(color);
        }
    }

    // Of its letters, whatever is behind them.
    void setShadowOpacity(float opacity) {
        for (const auto &label : labels_) {
            label->layer()->setShadowColor(lightmorph::Color{0, 0, 0, 1});
            label->layer()->setShadowRadius(6);
            label->layer()->setShadowOpacity(opacity);
        }
    }

    void setTextAlignment(morphglass::TextAlignment alignment) {
        labels_[0]->setTextAlignment(alignment);
    }

    protected:
    void didMoveToWindow() override {
        View::didMoveToWindow();
        start_.reset();
        setNeedsAnimationUpdate();
    }

    void layoutSubviews() override {
        View::layoutSubviews();
        const auto size = bounds().size;
        width_ = std::ceil(labels_[0]->intrinsicContentSize().width);
        moves_ = isOnTelevision() && size.width > 2 * soft && width_ > size.width;
        labels_[1]->setHidden(!moves_);
        setClipsToBounds(moves_);
        layer()->setMask(moves_ ? fade_ : nullptr);
        if (moves_) {
            fade_->setFrame({0, 0, size.width, size.height});
            const double share = soft / size.width;
            fade_->setLocations(std::vector<double>{0, share, 1 - share, 1});
        }
        place(0);
        setNeedsAnimationUpdate();
    }

    bool advanceAnimations(double timestamp) override {
        const bool pending = View::advanceAnimations(timestamp);
        if (!window() || !moves_) {
            return pending;
        }
        const double elapsed = timestamp - start_.value_or(timestamp);
        start_ = timestamp - elapsed;
        place(std::max(0.0, std::fmod(elapsed, rest + (width_ + gap) / speed) - rest) * speed);
        return true;
    }

    private:
    // It rests, and then goes until its copy is where it was. In seconds, and in points.
    static constexpr double rest = 3;
    static constexpr double speed = 40;
    static constexpr double gap = 48;
    static constexpr double soft = 22;

    void place(double offset) {
        const auto size = bounds().size;
        // At rest nothing is before it: its first letter is whole.
        const float first = moves_ && offset <= 0 ? 1 : 0;
        morphglass::View::performWithoutAnimation([&] {
            if (moves_ && first_ != first) {
                first_ = first;
                fade_->setColors({{0, 0, 0, first}, {0, 0, 0, 1}, {0, 0, 0, 1}, {0, 0, 0, 0}});
            }
            labels_[0]->setFrame({-offset, 0, moves_ ? width_ : size.width, size.height});
            labels_[1]->setFrame({width_ + gap - offset, 0, width_, size.height});
        });
    }

    std::array<std::shared_ptr<morphglass::Label>, 2> labels_;
    std::shared_ptr<lightmorph::GradientLayer> fade_ = std::make_shared<lightmorph::GradientLayer>();
    std::optional<double> start_;
    double width_ = 0;
    float first_ = -1;
    bool moves_ = false;
};

} // namespace music
