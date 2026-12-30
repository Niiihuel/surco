#pragma once

#include "Engine.h"
#include "Morphglass/Views/View/View.h"

namespace music {

// The services to choose from, one beside the other, each with its mark or with the picture of who is in.
class ServiceTiles final : public morphglass::View {
    public:
    static std::shared_ptr<ServiceTiles> create(std::function<void(const std::string &service)> choose);

    // As the page "accounts" has them. Until then only their names show.
    void setAccounts(const std::vector<Item> &accounts);
    void setChosen(const std::string &service);
    // Where a remote begins.
    std::shared_ptr<morphglass::View> chosen() const;

    lightmorph::Size sizeThatFits(lightmorph::Size size) const override;

    protected:
    void layoutSubviews() override;

    private:
    class Tile;

    std::vector<std::shared_ptr<Tile>> tiles_;
    std::string chosen_;
};

// Asks who listens: whoever is in already goes on with their music, and any other service asks for its account first.
void showServices();

} // namespace music
