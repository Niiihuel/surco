#pragma once

#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"
#include "Morphglass/Views/Button/Button.h"
#include "Morphglass/Views/ImageView/ImageView.h"
#include "Morphglass/Views/Label/Label.h"

namespace music {

// Says that somebody is signing in, and then who did or why nobody could.
class SignInController final : public morphglass::ViewController {
    public:
    // With the login of the service's page, or without it where that opens in a window of the browser.
    static std::shared_ptr<SignInController> create(std::string login);

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;
    void viewDidDisappear(bool animated) override;

    private:
    enum class Step { Waiting, Done, Failed };

    void start();
    void show(Step step, const std::string &title, const std::string &text);
    void close();
    std::shared_ptr<SignInController> self();

    std::string login_;
    Step step_ = Step::Waiting;
    // Tells an answer of the try before from that of this one.
    unsigned try_ = 0;
    std::shared_ptr<morphglass::View> tile_;
    std::shared_ptr<morphglass::ImageView> mark_;
    std::shared_ptr<morphglass::Label> title_;
    std::shared_ptr<morphglass::Label> text_;
    std::shared_ptr<morphglass::ActivityIndicatorView> wheel_;
    std::shared_ptr<morphglass::Button> first_;
    std::shared_ptr<morphglass::Button> second_;
};

} // namespace music
