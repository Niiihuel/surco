#pragma once

#include "Engine.h"
#include "Morphglass/Controllers/ViewController.h"
#include "Morphglass/Views/Slider/Slider.h"

namespace music {

// The volume and the devices to listen on, in a popover out of the AirPlay button. Computers have it in place of the
// kit's route picker, which covers the window.
class DevicesController final : public morphglass::ViewController {
    public:
    static std::shared_ptr<DevicesController>
    create(std::vector<Item> devices, const std::shared_ptr<morphglass::View> &source);

    protected:
    void viewDidLoad() override;
    void viewDidLayoutSubviews() override;

    private:
    class Row;

    void choose(size_t index);
    void stateChanged();

    std::vector<Item> devices_;
    std::shared_ptr<morphglass::Slider> volume_;
    std::shared_ptr<morphglass::View> line_;
    std::vector<std::shared_ptr<Row>> rows_;
};

} // namespace music
