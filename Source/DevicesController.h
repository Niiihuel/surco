#pragma once

#include "Engine.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Views/Slider/Slider.h"

namespace music {

// The volume and where it sounds, in a popover out of the AirPlay button. Computers have it in place of the
// kit's route picker, which covers the window.
class DevicesController final : public morphglass::ViewController {
    public:
    static std::shared_ptr<DevicesController> create(const std::shared_ptr<morphglass::View> &source);

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;

    private:
    class Row;

    void stateChanged();

    std::shared_ptr<morphglass::Slider> volume_;
    std::shared_ptr<morphglass::View> line_;
    std::shared_ptr<Row> row_;
};

} // namespace music
