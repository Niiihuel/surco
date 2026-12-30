#include "Cells.h"
#include "Morphglass/Views/ActivityIndicatorView/ActivityIndicatorView.h"
#include "Actions.h"
#include "App.h"
#include "Morphglass/Interactions/ToolTipInteraction/ToolTipInteraction.h"
#include "Morphglass/Interactions/ScrollEdgeElementContainerInteraction/ScrollEdgeElementContainerInteraction.h"
#include "Morphglass/Menus/Action/Action.h"
#include "Morphglass/Resources/ResourceBundle.h"
#include "Morphglass/Views/CollectionViewCompositionalLayout/CollectionViewCompositionalLayout.h"
#include "Morphglass/Views/VisualEffectView/VisualEffectView.h"
#include "Words.h"
#include <algorithm>
#include <array>
#include <cstdio>
#include <span>

namespace morphglass::detail {
std::span<const uint8_t> musicResourceArchive();
}

using namespace morphglass;

namespace music {
namespace {
// Over the picture of a pressed cell.
constexpr double pressedAlpha = 0.7;
// What the rows of a list keep from the sides of the page.
constexpr double margin = 20;

class Placeholder final : public View {
    public:
    void create() {
        setBackgroundColor(Color::secondarySystemFill());
        image_ = std::make_shared<ImageView>(symbol("music.note", 40));
        image_->setContentGravity(lightmorph::ContentGravity::ResizeAspect);
        image_->setTintColor(Color::tertiaryLabel());
        addSubview(image_);
    }

    protected:
    void layoutSubviews() override {
        const auto size = bounds().size;
        const double side = std::min(size.width, size.height) * 0.45;
        image_->setFrame({(size.width - side) / 2, (size.height - side) / 2, side, side});
    }

    private:
    std::shared_ptr<ImageView> image_;
};

std::shared_ptr<GradientView> makeShade() {
    auto shade = GradientView::create(Gradient::linear(
        Gradient::evenly({Color::black().withAlphaComponent(0), Color::black().withAlphaComponent(0.75f)})
    ));
    shade->setUserInteractionEnabled(false);
    return shade;
}
} // namespace

Color accentColor() {
    return Color::dynamic([](const TraitCollection &traits) {
        return traits.userInterfaceStyle == UserInterfaceStyle::Dark ? Color(1, 0.29f, 0.37f)
                                                                     : Color(0.98f, 0.14f, 0.23f);
    });
}

static const std::shared_ptr<const ResourceBundle> &ownResources() {
    static const auto bundle = [] {
        const auto data = morphglass::detail::musicResourceArchive();
        return ResourceBundle::fromData({data.begin(), data.end()});
    }();
    return bundle;
}

std::shared_ptr<const Image> picture(const std::string &name) {
    return ownResources() ? Image::named(name, *ownResources()) : nullptr;
}

std::shared_ptr<const Image> symbol(const std::string &name, double size, ImageSymbolWeight weight) {
    const auto configuration = ImageSymbolConfiguration::withPointSize(size, weight);
    const auto image = ownResources() ? Image::named(name, *ownResources(), configuration) : nullptr;
    return image ? image : Image::systemNamed(name, configuration);
}

std::shared_ptr<Label> makeLabel(double size, FontWeight weight, Color color) {
    auto label = std::make_shared<Label>();
    label->setFont(Font::systemFont(size, weight));
    label->setTextColor(std::move(color));
    return label;
}

std::shared_ptr<AsyncImageView> makeCover(double radius) {
    auto cover = AsyncImageView::create();
    auto placeholder = std::make_shared<Placeholder>();
    placeholder->create();
    cover->setPlaceholder(placeholder);
    cover->layer()->setCornerRadius(radius);
    cover->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
    cover->setUserInteractionEnabled(false);
    return cover;
}

CoverName::CoverName() : label_(makeLabel(17, FontWeight::Bold)) {
    setUserInteractionEnabled(false);
    // It is said by what the cover is of.
    setAccessibilityElementsHidden(true);
    label_->setNumberOfLines(2);
    label_->setAdjustsFontSizeToFitWidth(true);
    label_->setMinimumScaleFactor(0.6);
}

void CoverName::show(const Item &item, const std::function<void(double part)> &placed) {
    if (!label_->superview()) {
        addSubview(label_);
    }
    const auto place = [this, placed](double part) {
        part_ = part;
        setHidden(part == 0);
        if (placed) {
            placed(part);
        }
        setNeedsLayout();
    };
    label_->setText(item.name);
    const auto cover = item.address.starts_with("deezer:mix:") ? smallCover(item.cover) : "";
    if (cover == cover_ && !cover.empty()) {
        place(part_);
        return;
    }
    cover_ = cover;
    place(0);
    if (cover.empty()) {
        return;
    }
    Engine::shared().picture(
        cover,
        [weak = std::weak_ptr(std::static_pointer_cast<CoverName>(shared_from_this())), cover,
         place](const std::shared_ptr<const Image> &image) {
            const auto view = weak.lock();
            std::vector<uint8_t> pixels;
            const auto size = image ? image->pixelSize() : lightmorph::Size{};
            if (view && view->cover_ == cover && image &&
                image->source()->rasterize(size_t(size.width), size_t(size.height), size, pixels)) {
                const auto blank = blankOf(pixels, size_t(size.width));
                view->label_->setTextColor(blank.front);
                place(blank.part);
            }
        }
    );
}

void CoverName::layoutSubviews() {
    View::layoutSubviews();
    const auto size = bounds().size;
    // Of a page without a picture. A font cannot have no size.
    if (size.width <= 0) {
        return;
    }
    const double inset = size.width * 0.07;
    const double width = size.width - 2 * inset;
    label_->setFont(Font::systemFont(size.width * 0.115, FontWeight::Bold));
    // Right over what the cover shows.
    const double height = std::min(label_->sizeThatFits({width, 1000}).height, size.width * 0.3);
    label_->setFrame({inset, size.height * part_ - inset * 0.7 - height, width, height});
}

std::shared_ptr<Slider> makeTimeline() {
    auto slider = std::make_shared<Slider>();
    slider->setSliderStyle(SliderStyle::Thumbless);
    // The kit's slider says nothing when it is let go but this, which it then says only once.
    slider->setContinuous(false);
    slider->addAction(
        [](const std::shared_ptr<Control> &control) {
            const double part = std::static_pointer_cast<Slider>(control)->value();
            Engine::shared().perform(MusicActionSeek, part * double(Engine::shared().state().duration));
        },
        ControlEvent::ValueChanged
    );
    return slider;
}

std::string timeText(uint64_t milliseconds) {
    const auto seconds = milliseconds / 1000;
    char text[32];
    if (seconds >= 3600) {
        std::snprintf(
            text, sizeof text, "%d:%02d:%02d", int(seconds / 3600), int(seconds / 60 % 60), int(seconds % 60)
        );
    } else {
        std::snprintf(text, sizeof text, "%d:%02d", int(seconds / 60), int(seconds % 60));
    }
    return text;
}

namespace {
// Deezer says in the address of a cover how large it is. Any other address stays.
std::string sized(std::string url, std::string_view size) {
    constexpr std::string_view usual = "/500x500-";
    if (const auto at = url.find(usual); at != std::string::npos) {
        url.replace(at, usual.size(), size);
    }
    return url;
}

class RoundSource final : public lightmorph::ImageSource {
    public:
    explicit RoundSource(std::shared_ptr<const lightmorph::ImageSource> square) : square_(std::move(square)) {}

    lightmorph::Size pixelSize() const override {
        return square_->pixelSize();
    }

    bool rasterize(size_t width, size_t height, lightmorph::Size size, std::vector<uint8_t> &pixels) const override {
        if (!square_->rasterize(width, height, size, pixels)) {
            return false;
        }
        const double radius = std::min(size.width, size.height) / 2;
        for (size_t i = 0; i < width * height; ++i) {
            const double x = double(i % width) + 0.5 - size.width / 2;
            const double y = double(i / width) + 0.5 - size.height / 2;
            const double inside = std::clamp(radius + 0.5 - std::hypot(x, y), 0.0, 1.0);
            // The four, whose colors go multiplied.
            for (size_t part = i * 4; part < i * 4 + 4; ++part) {
                pixels[part] = uint8_t(std::lround(pixels[part] * inside));
            }
        }
        return true;
    }

    private:
    std::shared_ptr<const lightmorph::ImageSource> square_;
};
} // namespace

std::shared_ptr<const Image> round(const Image &picture, double side) {
    return Image::fromSource(std::make_shared<RoundSource>(picture.source()), picture.pixelSize().width / side);
}

// The kit smooths the edges of every symbol, as if it were turned. With one of those inside, seen or not, what is enlarged
// is drawn apart and stretched: slower, and not as sharp.
static void drawInPlace(lightmorph::Layer &layer) {
    layer.setAllowsEdgeAntialiasing(false);
    for (const auto &sublayer : layer.sublayers()) {
        drawInPlace(*sublayer);
    }
}

void enlarge(View &view, lightmorph::Size size) {
    const double scale = pageScale();
    TraitCollection traits;
    if (const auto parent = view.superview()) {
        traits.displayScale = parent->traitCollection().displayScale * scale;
    }
    view.setTraitOverrides(traits);
    view.setBounds({0, 0, size.width / scale, size.height / scale});
    view.setCenter({size.width / 2, size.height / 2});
    view.setTransform(lightmorph::Transform3D::scale(scale, scale));
    drawInPlace(*view.layer());
}

std::string smallCover(std::string url) {
    // Spotify has a number for each kind and size: these are of an album and of an artist.
    for (const auto &[large, small] : {std::pair{"ab67616d0000b273", "ab67616d00001e02"}, {"ab6761610000e5eb", "ab67616100005174"}}) {
        if (const auto at = url.find(large); at != std::string::npos) {
            return url.replace(at, std::string_view(large).size(), small);
        }
    }
    return sized(std::move(url), "/250x250-");
}

std::string largeCover(std::string url) {
    return sized(std::move(url), "/1000x1000-");
}

// As many pixels as a television shows of them in 4K. Half of those is what one in Full HD does, and the kit then draws
// them from a picture of half the size.
std::string televisionCover(std::string url) {
    return sized(std::move(url), "/512x512-");
}

std::string largeTelevisionCover(std::string url) {
    return sized(std::move(url), "/1100x1100-");
}

std::string largestCover(std::string url) {
    return sized(std::move(url), "/1900x1900-");
}

std::string sentence(std::string reason) {
    if (!reason.empty()) {
        reason[0] = char(std::toupper(static_cast<unsigned char>(reason[0])));
        reason += reason.back() == '.' ? "" : ".";
    }
    return reason;
}

void LeadRow::create(std::shared_ptr<View> picture, std::shared_ptr<View> accessory) {
    picture_ = std::move(picture);
    accessory_ = std::move(accessory);
    const double scale = pageScale();
    title_ = makeLabel(17 * scale, FontWeight::Semibold);
    detail_ = makeLabel(13 * scale, FontWeight::Regular, Color::secondaryLabel());
    detail_->setNumberOfLines(0);
    addSubview(picture_);
    addSubview(title_);
    addSubview(detail_);
    if (accessory_) {
        addSubview(accessory_);
    }
}

void LeadRow::configure(const std::string &title, const std::string &detail) {
    title_->setText(title);
    detail_->setText(detail);
    setNeedsLayout();
}

lightmorph::Size LeadRow::sizeThatFits(lightmorph::Size size) const {
    const double scale = pageScale();
    const double detail = detail_->sizeThatFits({size.width - (side + 12) * scale, 0}).height;
    return {size.width, std::max(side * scale, 24 * scale + detail) + 4};
}

void LeadRow::layoutSubviews() {
    const auto size = bounds().size;
    const double scale = pageScale();
    const double picture = side * scale;
    const double line = 24 * scale;
    const double left = picture + 12 * scale;
    const double detail = detail_->sizeThatFits({size.width - left, 0}).height;
    const double top = std::max(0.0, (size.height - line - detail) / 2);
    picture_->setFrame({0, (size.height - picture) / 2, picture, picture});
    title_->setFrame({left, top, size.width - left, line - 2});
    detail_->setFrame({left, top + line, size.width - left, detail});
    if (accessory_) {
        const auto fitting = accessory_->sizeThatFits(size);
        accessory_->setFrame(
            {size.width - fitting.width, (size.height - fitting.height) / 2, fitting.width, fitting.height}
        );
    }
}

std::shared_ptr<View> makeAppBars(double side) {
    const auto bars = std::make_shared<View>();
    bars->setUserInteractionEnabled(false);
    // As in Resources/icon.png, which is 512 wide: the middle of each bar, its width and its height.
    for (const auto [middle, width, height] :
         {std::array{75., 38., 80.}, {129., 45., 150.}, {190., 50., 224.}, {255., 54., 332.}, {321., 50., 224.},
          {382., 45., 150.}, {436., 38., 80.}}) {
        const auto bar = GradientView::create(Gradient::linear(Gradient::evenly({Color(0.98f, 0.98f, 0.98f), Color(0.62f, 0.63f, 0.65f)})));
        const double part = side / 512;
        bar->setFrame({(middle - width / 2) * part, (256 - height / 2) * part, width * part, height * part});
        bar->layer()->setCornerRadius(width * part / 2);
        bar->setClipsToBounds(true);
        bars->addSubview(bar);
    }
    return bars;
}

std::shared_ptr<View> makeAppIcon(double side) {
    const auto icon = makeAppBars(side);
    icon->setBackgroundColor(Color(0.07f, 0.07f, 0.07f));
    icon->layer()->setCornerRadius(side * 0.225);
    icon->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
    return icon;
}

void closeWithEscape(ViewController &controller) {
    KeyCommand close;
    close.key = Key::Escape;
    close.modifiers = 0;
    close.title = tr("Close");
    close.handler = [&controller] { controller.dismiss(true); };
    controller.addKeyCommand(close);
}

void setToolTip(const std::shared_ptr<Button> &button, const std::string &label) {
    for (const auto &interaction : button->interactions()) {
        if (const auto tip = std::dynamic_pointer_cast<ToolTipInteraction>(interaction)) {
            tip->setToolTip(label);
        }
    }
}

namespace {
class SymbolButton final : public Button {
    public:
    using Button::Button;

    // The plate that a remote puts behind it is a circle.
    std::optional<FocusEffect> focusEffect() const override {
        if (!isOnTelevision() || configuration()) {
            return Button::focusEffect();
        }
        const auto size = bounds().size;
        return FocusEffect{{0, 0, size.width, size.height}, std::min(size.width, size.height) / 2};
    }
};
} // namespace

std::shared_ptr<Button> makeSymbolButton(
    const std::string &name, double size, const std::string &label, std::function<void()> action
) {
    auto button = std::make_shared<SymbolButton>(ButtonType::System);
    button->setImage(symbol(name, size));
    button->setTintColor(Color::label());
    button->addInteraction(std::make_shared<ToolTipInteraction>(label));
    if (action) {
        button->addAction(
            [action = std::move(action)](const std::shared_ptr<Control> &) { action(); },
            ControlEvent::PrimaryActionTriggered
        );
    }
    return button;
}

namespace {
// Three side by side at the top, as phones have them, or rows apart from the others.
std::shared_ptr<Menu> group(std::vector<std::shared_ptr<MenuElement>> elements, bool sideBySide = false) {
    auto menu = Menu::create({}, nullptr, {}, MenuOptions::DisplayInline, std::move(elements));
    if (sideBySide) {
        menu->setPreferredElementSize(MenuElementSize::Medium);
    }
    return menu;
}

std::shared_ptr<Action> shareAction(const Item &item, std::weak_ptr<View> source) {
    return Action::create(tr("Share"), symbol("square.and.arrow.up"), {}, [item, source](Action &) {
        share(item, source);
    });
}

// A computer has the playlists in the menu, and the others in a sheet.
std::shared_ptr<MenuElement> downloadAction(const Item &item) {
    const auto now = Engine::shared().downloadOf(item.address);
    if (now == Engine::Download::None) {
        return Action::create(tr("Download"), symbol("arrow.down.circle"), {}, [item](Action &) { download(item); });
    }
    const auto name = now == Engine::Download::Coming ? tr("Cancel Download") : tr("Remove Download");
    auto remove = Action::create(name, symbol("trash"), {}, [item](Action &) { removeDownload(item); });
    remove->setAttributes(MenuElementAttributes::Destructive);
    return remove;
}

std::shared_ptr<MenuElement> addToPlaylistElement(const Item &item) {
    const auto image = symbol("text.badge.plus");
    if (!isOnDesktop()) {
        return Action::create(tr("Add to Playlist…"), image, {}, [item](Action &) { choosePlaylist(item); });
    }
    std::vector<std::shared_ptr<MenuElement>> lists;
    for (const auto &playlist : Engine::shared().playlists()) {
        if (playlist.enabled && playlist.address != item.address) {
            lists.push_back(Action::create(playlist.name, symbol("music.note.list"), {}, [item, playlist](Action &) {
                addToPlaylist(item, playlist);
            }));
        }
    }
    std::vector<std::shared_ptr<MenuElement>> groups{
        group({Action::create(tr("New Playlist…"), symbol("plus"), {}, [item](Action &) { makePlaylist(item); })})
    };
    if (!lists.empty()) {
        groups.push_back(group(std::move(lists)));
    }
    return Menu::create(tr("Add to Playlist"), image, "add-to-playlist", MenuOptions::None, std::move(groups));
}

} // namespace

const char *kindName(MusicKind kind) {
    switch (kind) {
        case MusicKindTrack:
            return tr("Song");
        case MusicKindAlbum:
            return tr("Album");
        case MusicKindArtist:
            return tr("Artist");
        case MusicKindPlaylist:
            return "Playlist";
        default:
            return "";
    }
}

std::shared_ptr<Menu> songMenu(
    const Item &item,
    std::weak_ptr<View> source,
    std::function<void(const Item &)> open,
    std::optional<size_t> upcoming,
    const std::string &playlist
) {
    const bool song = item.kind == MusicKindTrack;
    std::vector<std::shared_ptr<MenuElement>> first;
    if (item.address != Engine::shared().state().address) {
        first.push_back(Action::create(tr("Play"), symbol("play.fill"), {}, [item, upcoming](Action &) {
            upcoming ? Engine::shared().perform(MusicActionSkipTo, double(*upcoming))
                     : Engine::shared().play(item.address);
        }));
    }
    if (song) {
        const bool favorite = Engine::shared().isFavorite(item);
        first.push_back(Action::create(
            favorite ? tr("Undo Favorite") : tr("Favorite"), symbol(favorite ? "star.fill" : "star"), {},
            [item, favorite](Action &) { setFavorite(item, !favorite); }
        ));
    }
    // There is nobody to send it to from a television.
    if (!linkOf(item.address).empty() && !isOnTelevision()) {
        first.push_back(shareAction(item, source));
    }
    std::vector<std::shared_ptr<MenuElement>> groups{group(std::move(first), true)};

    if (canAddToPlaylist(item)) {
        groups.push_back(group({addToPlaylistElement(item)}));
    }
    if (!upcoming && canSaveLocalMusic(item)) {
        groups.push_back(group({Action::create(tr("Copy to This Device"), symbol("folder"), {}, [item](Action &) {
            saveLocalMusic(item);
        })}));
    }

    // What is here can be removed also without an account.
    if (!upcoming && (canDownload(item) || Engine::shared().downloadOf(item.address) != Engine::Download::None)) {
        groups.push_back(group({downloadAction(item)}));
    }

    std::vector<std::shared_ptr<MenuElement>> later;
    if (upcoming) {
        auto remove = Action::create(tr("Remove from Queue"), symbol("trash"), {}, [upcoming](Action &) {
            Engine::shared().perform(MusicActionRemoveUpcoming, double(*upcoming));
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        later.push_back(std::move(remove));
    } else if (item.address != Engine::shared().state().address) {
        later.push_back(Action::create(
            tr("Play Next"), symbol("text.line.first.and.arrowtriangle.forward"), {}, [item](Action &) { playNext(item); }
        ));
        later.push_back(Action::create(
            tr("Add to Queue"), symbol("text.line.last.and.arrowtriangle.forward"), {}, [item](Action &) { enqueue(item); }
        ));
    }
    const auto go = [&](const char *title, const char *image, const std::string &address, const std::string &name) {
        auto action = Action::create(title, symbol(image), {}, [open, address, name](Action &) {
            Item page;
            page.address = address;
            page.name = name;
            page.kind = MusicKindAlbum;
            open(page);
        });
        action->setSubtitle(name);
        return action;
    };
    if (song && open && !isLocal(item.address)) {
        auto station = go(tr("Create Station"), "dot.radiowaves.left.and.right", "radio:" + item.address, radioOf(item.name));
        station->setSubtitle({});
        later.push_back(std::move(station));
    }
    if (!later.empty()) {
        groups.push_back(group(std::move(later)));
    }

    std::vector<std::shared_ptr<MenuElement>> places;
    if (open && !item.albumAddress.empty()) {
        places.push_back(go(tr("Go to Album"), "rectangle.stack", item.albumAddress, item.detail));
    }
    if (open && !item.artistAddress.empty()) {
        // The address is of the first one.
        places.push_back(
            go(tr("Go to Artist"), "music.mic", item.artistAddress, item.subtitle.substr(0, item.subtitle.find(',')))
        );
    }
    if (!places.empty()) {
        groups.push_back(group(std::move(places)));
    }
    if (!playlist.empty()) {
        auto remove = Action::create(tr("Remove from Playlist"), symbol("trash"), {}, [item, playlist](Action &) {
            removeFromPlaylist(item, playlist);
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        groups.push_back(group({std::move(remove)}));
    }
    if (isLocal(item.address) && !upcoming) {
        auto remove = Action::create(tr("Remove from Local Library"), symbol("trash"), {}, [item](Action &) {
            removeLocal(item);
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        groups.push_back(group({std::move(remove)}));
    }
    return Menu::create(std::move(groups));
}

void PlayingMenu::update(const std::shared_ptr<Button> &button, const std::function<void(const Item &)> &open) {
    const auto song = Engine::shared().state().song();
    std::string said;
    for (const auto *part : {&song.address, &song.name, &song.subtitle, &song.detail, &song.albumAddress, &song.artistAddress}) {
        said += *part + '\n';
    }
    said += Engine::shared().isFavorite(song) ? '1' : '0';
    said += char('0' + int(Engine::shared().downloadOf(song.address)));
    said += canDownload(song) ? '1' : '0';
    for (const auto &playlist : Engine::shared().playlists()) {
        said += playlist.enabled ? playlist.address + '\n' + playlist.name + '\n' : "";
    }
    if (std::exchange(said_, said) != said) {
        button->setMenu(song.address.empty() ? nullptr : songMenu(song, button, open));
    }
}

std::shared_ptr<Menu>
pageMenu(const Item &item, std::weak_ptr<View> source, std::weak_ptr<BarButtonItem> button) {
    const auto play = [&](const char *title, const char *image, bool shuffled) {
        return Action::create(title, symbol(image), {}, [address = item.address, shuffled](Action &) {
            Engine::shared().play(address, {}, shuffled);
        });
    };
    std::vector<std::shared_ptr<MenuElement>> first{play(tr("Play"), "play.fill", false), play(tr("Shuffle"), "shuffle", true)};
    // There is nobody to send it to from a television.
    if (!linkOf(item.address).empty() && !isOnTelevision()) {
        first.push_back(shareAction(item, source));
    }
    std::vector<std::shared_ptr<MenuElement>> groups{group(std::move(first), true)};
    if (canSaveLocalMusic(item)) {
        const bool copy = isLocal(item.address);
        auto save = Action::create(tr(copy ? "Copy to This Device" : "Save Local Playlist"),
                                  symbol(copy ? "folder" : "music.note.list"), {}, [item](Action &) {
            saveLocalMusic(item);
        });
        if (!copy) {
            save->setSubtitle(tr("Only songs from your imported files"));
        }
        groups.push_back(group({std::move(save)}));
    }
    if (isLocal(item.address)) {
        auto remove = Action::create(tr("Remove from Local Library"), symbol("trash"), {}, [item](Action &) {
            removeLocal(item);
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        groups.push_back(group({std::move(remove)}));
        return Menu::create(std::move(groups));
    }
    if (!isCatalog(item.address) || !Engine::shared().state().library) {
        return Menu::create(std::move(groups));
    }
    const bool own = Engine::shared().isOwn(item.address);
    std::vector<std::shared_ptr<MenuElement>> library;
    if (!own && !isPassing(item.address)) {
        library.push_back(Action::create(tr("Add to Library"), symbol("plus.circle"), {}, [item](Action &) {
            setSaved(item, true);
        }));
    }
    if (canAddToPlaylist(item)) {
        library.push_back(addToPlaylistElement(item));
    }
    if (canDownload(item)) {
        library.push_back(downloadAction(item));
    }
    if (!library.empty()) {
        groups.push_back(group(std::move(library)));
    }
    if (own) {
        groups.push_back(group({Action::create(tr("Edit"), symbol("pencil"), {}, [item](Action &) { editPlaylist(item); })}));
        auto remove = Action::create(tr("Delete from Library"), symbol("trash"), {}, [item, source, button](Action &) {
            deletePlaylist(item, source, button);
        });
        remove->setAttributes(MenuElementAttributes::Destructive);
        groups.push_back(group({std::move(remove)}));
    }
    return Menu::create(std::move(groups));
}

// MARK: SongPreview

namespace {
class SongPreview final : public View {
    public:
    void configure(const Item &item) {
        setBackgroundColor(Color::secondarySystemBackground());
        layer()->setCornerRadius(30);
        layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        cover_ = makeCover(10);
        cover_->setURL(smallCover(item.cover));
        title_ = makeLabel(17, FontWeight::Semibold);
        title_->setNumberOfLines(2);
        title_->setText(item.name);
        artist_ = makeLabel(16, FontWeight::Regular, Color::secondaryLabel());
        artist_->setText(item.subtitle);
        album_ = makeLabel(13, FontWeight::Regular, Color::secondaryLabel());
        album_->setText(item.detail);
        arrow_ = std::make_shared<ImageView>(symbol("chevron.forward", 17));
        arrow_->setTintColor(Color::tertiaryLabel());
        arrow_->setContentGravity(lightmorph::ContentGravity::Center);
        arrow_->setHidden(item.albumAddress.empty());
        const std::vector<std::shared_ptr<View>> views{cover_, title_, artist_, album_, arrow_};
        for (const auto &view : views) {
            addSubview(view);
        }
        setBounds({0, 0, 320, 115});
    }

    protected:
    void layoutSubviews() override {
        constexpr double inset = 14.5;
        const auto size = bounds().size;
        const double side = size.height - 2 * inset;
        cover_->setFrame({inset, inset, side, side});
        const double left = side + 2 * inset;
        const double width = size.width - left - 40;
        const double title = std::min(44.0, title_->sizeThatFits({width, 100}).height);
        const double album = album_->text().empty() ? 0 : 18;
        double top = (size.height - title - 21 - album) / 2;
        title_->setFrame({left, top, width, title});
        artist_->setFrame({left, top += title, width, 21});
        album_->setFrame({left, top + 21, width, album});
        arrow_->setFrame({size.width - 34, 0, 20, size.height});
    }

    private:
    std::shared_ptr<AsyncImageView> cover_;
    std::shared_ptr<Label> title_;
    std::shared_ptr<Label> artist_;
    std::shared_ptr<Label> album_;
    std::shared_ptr<ImageView> arrow_;
};
} // namespace

std::shared_ptr<View> makeSongPreview(const Item &item) {
    auto view = std::make_shared<SongPreview>();
    view->configure(item);
    return view;
}

// MARK: PageCell

std::shared_ptr<View> PageCell::contentView() {
    if (!isOnTelevision()) {
        return CollectionViewCell::contentView();
    }
    if (!scaled_) {
        scaled_ = std::make_shared<View>();
        CollectionViewCell::contentView()->addSubview(scaled_);
    }
    return scaled_;
}

// shortcut: the kit leaves out the cells of a shelf that scrolls sideways, which are not right in the list; remove this
// when a remote gets to them without it.
bool PageCell::canBecomeFocused() const {
    return scaled_ || CollectionViewCell::canBecomeFocused();
}

void PageCell::layoutSubviews() {
    CollectionViewCell::layoutSubviews();
    if (scaled_) {
        enlarge(*scaled_, bounds().size);
    }
}

std::optional<FocusEffect> PageCell::focusEffect(const View &shown, FocusStyle style, double beyond) const {
    if (!scaled_) {
        return CollectionViewCell::focusEffect();
    }
    const double scale = pageScale();
    const auto size = shown.bounds().size;
    return FocusEffect{
        {-beyond, 0, size.width * scale + 2 * beyond, size.height * scale}, shown.layer()->cornerRadius() * scale, nullptr, style
    };
}

// MARK: CoverCell

void CoverCell::configure(const Item &item) {
    if (!cover_) {
        cover_ = makeCover(10);
        title_ = makeLabel(15, FontWeight::Regular);
        subtitle_ = makeLabel(14, FontWeight::Regular, Color::secondaryLabel());
        const std::vector<std::shared_ptr<View>> views{cover_, title_, subtitle_};
        for (const auto &view : views) {
            contentView()->addSubview(view);
        }
        name_ = std::make_shared<CoverName>();
        contentView()->addSubview(name_);
    }
    name_->show(item);
    round_ = item.kind == MusicKindArtist;
    cover_->setURL(isOnTelevision() ? televisionCover(item.cover) : smallCover(item.cover));
    title_->setText(item.name);
    subtitle_->setText(item.subtitle);
    const auto alignment = round_ ? TextAlignment::Center : TextAlignment::Natural;
    title_->setTextAlignment(alignment);
    subtitle_->setTextAlignment(alignment);
    setNeedsLayout();
}

void CoverCell::setHighlighted(bool highlighted) {
    CollectionViewCell::setHighlighted(highlighted);
    if (cover_) {
        cover_->setAlpha(highlighted ? pressedAlpha : 1);
        name_->setAlpha(cover_->alpha());
    }
}

void CoverCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!cover_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    cover_->setFrame({0, 0, size.width, size.width});
    name_->setFrame(cover_->frame());
    cover_->layer()->setCornerRadius(round_ ? size.width / 2 : 10);
    title_->setFrame({0, size.width + 6, size.width, 20});
    subtitle_->setFrame({0, size.width + 26, size.width, 18});
}

// The words under the picture have no shadow.
std::optional<FocusEffect> CoverCell::focusEffect() const {
    return cover_ ? PageCell::focusEffect(*cover_, FocusStyle::Picture) : std::nullopt;
}

// MARK: FeatureCell

void FeatureCell::configure(const Item &item) {
    if (!cover_) {
        cover_ = makeCover(12);
        contentView()->addSubview(cover_);
        // Over the picture with corners of its own: two in one round box would be drawn apart.
        shade_ = makeShade();
        shade_->setClipsToBounds(true);
        shade_->layer()->setCornerRadius(12);
        shade_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        contentView()->addSubview(shade_);
        subtitle_ = makeLabel(13, FontWeight::Regular, Color::white().withAlphaComponent(0.8f));
        subtitle_->setNumberOfLines(3);
        contentView()->addSubview(subtitle_);
        title_ = makeLabel(16, FontWeight::Semibold, Color::white());
        contentView()->addSubview(title_);
        name_ = std::make_shared<CoverName>();
        contentView()->addSubview(name_);
    }
    name_->show(item, [this](double part) {
        title_->setHidden(part > 0);
        named_ = part;
        setNeedsLayout();
    });
    cover_->setURL(isOnTelevision() ? largeTelevisionCover(item.cover) : item.cover);
    title_->setText(item.name);
    subtitle_->setText(item.subtitle);
    setNeedsLayout();
}

void FeatureCell::setHighlighted(bool highlighted) {
    CollectionViewCell::setHighlighted(highlighted);
    if (cover_) {
        cover_->setAlpha(highlighted ? pressedAlpha : 1);
        shade_->setAlpha(cover_->alpha());
        name_->setAlpha(cover_->alpha());
    }
}

void FeatureCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!cover_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    cover_->setFrame({0, 0, size.width, size.height});
    // Only over what it darkens: a clear part costs as much to draw.
    const double top = std::round(size.height * std::max(0.4, named_));
    shade_->setFrame({0, top, size.width, size.height - top});
    name_->setFrame(cover_->frame());
    const double width = size.width - 32;
    const double words = subtitle_->text().empty() ? 0 : std::min(54.0, subtitle_->sizeThatFits({width, 100}).height);
    subtitle_->setFrame({16, size.height - 16 - words, width, words});
    title_->setFrame({16, size.height - 16 - words - 23, width, 22});
}

std::optional<FocusEffect> FeatureCell::focusEffect() const {
    return cover_ ? PageCell::focusEffect(*cover_, FocusStyle::Picture) : std::nullopt;
}

// MARK: CategoryCell

void CategoryCell::configure(const Item &item) {
    if (!tile_) {
        tile_ = std::make_shared<View>();
        tile_->setClipsToBounds(true);
        tile_->layer()->setCornerRadius(12);
        tile_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        contentView()->addSubview(tile_);
        cover_ = AsyncImageView::create();
        cover_->setPlaceholder(nullptr);
        cover_->setUserInteractionEnabled(false);
        tile_->addSubview(cover_);
        shade_ = makeShade();
        tile_->addSubview(shade_);
        title_ = makeLabel(15, FontWeight::Semibold, Color::white());
        contentView()->addSubview(title_);
    }
    const auto part = [&](int shift) { return float((item.color >> shift) & 0xff) / 255; };
    tile_->setBackgroundColor(Color(part(16), part(8), part(0)));
    cover_->setURL(item.cover);
    title_->setText(item.name);
}

void CategoryCell::setHighlighted(bool highlighted) {
    CollectionViewCell::setHighlighted(highlighted);
    if (tile_) {
        tile_->setAlpha(highlighted ? pressedAlpha : 1);
    }
}

void CategoryCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!tile_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    tile_->setFrame({0, 0, size.width, size.height});
    cover_->setFrame({0, 0, size.width, size.height});
    shade_->setFrame({0, size.height / 2, size.width, size.height / 2});
    title_->setFrame({12, size.height - 32, size.width - 24, 22});
}

std::optional<FocusEffect> CategoryCell::focusEffect() const {
    return tile_ ? PageCell::focusEffect(*tile_, FocusStyle::Picture) : std::nullopt;
}

// MARK: KindCell

size_t writtenOf(const std::string &query, const std::string &words) {
    size_t same = 0;
    while (same < std::min(query.size(), words.size()) &&
           std::tolower(static_cast<unsigned char>(words[same])) == static_cast<unsigned char>(query[same])) {
        ++same;
    }
    // Not into the middle of a letter.
    while (same > 0 && same < query.size() && (static_cast<unsigned char>(query[same]) & 0xC0) == 0x80) {
        --same;
    }
    return same;
}

void QueryCell::configure(const std::string &query, const std::string &words) {
    if (!query_) {
        mark_ = std::make_shared<ImageView>(symbol("magnifyingglass", 17));
        mark_->setTintColor(Color::label());
        mark_->setContentGravity(lightmorph::ContentGravity::Center);
        query_ = makeLabel(17, FontWeight::Regular, Color::secondaryLabel());
        separator_ = std::make_shared<View>();
        separator_->setBackgroundColor(Color::separator());
        for (const auto &view : std::vector<std::shared_ptr<View>>{mark_, query_, separator_}) {
            contentView()->addSubview(view);
        }
        auto selected = std::make_shared<View>();
        selected->setBackgroundColor(Color::quaternarySystemFill());
        selected->layer()->setCornerRadius(10);
        setSelectedBackgroundView(selected);
    }
    const size_t written = writtenOf(query, words);
    AttributedString text(query.substr(0, written), {.foregroundColor = Color::label()});
    text.append(query.substr(written));
    query_->setAttributedText(std::move(text));
    setAccessibilityLabel(query);
    setAccessibilityTraits(AccessibilityTraits::Button);
}

std::optional<FocusEffect> QueryCell::focusEffect() const {
    return query_ ? PageCell::focusEffect(*query_->superview(), FocusStyle::Row, 20) : std::nullopt;
}

void QueryCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!query_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    selectedBackgroundView()->setFrame({-8, 0, bounds().size.width + 16, bounds().size.height});
    mark_->setFrame({-1, 0, 20, size.height});
    query_->setFrame({25, 0, std::max(0.0, size.width - 25), size.height});
    const double line = 1 / std::max(1.0, traitCollection().displayScale);
    separator_->setFrame({25, size.height - line, size.width - 25 + margin, line});
}

void KindCell::configure(const Item &item) {
    if (!title_) {
        title_ = makeLabel(15, FontWeight::Semibold);
        title_->setTextAlignment(TextAlignment::Center);
        contentView()->layer()->setCornerRadius(height / 2);
        contentView()->addSubview(title_);
    }
    title_->setText(item.name);
    chosen_ = item.enabled;
    updateColors();
    setAccessibilityLabel(item.name);
    setAccessibilityTraits(
        item.enabled ? AccessibilityTraits::Button | AccessibilityTraits::Selected : AccessibilityTraits::Button
    );
}

void KindCell::setHighlighted(bool highlighted) {
    CollectionViewCell::setHighlighted(highlighted);
    contentView()->setAlpha(highlighted ? pressedAlpha : 1);
}

void KindCell::focusDidChange(bool focused) {
    PageCell::focusDidChange(focused);
    updateColors();
}

void KindCell::updateColors() {
    if (!title_) {
        return;
    }
    // The plate of a remote's focus is behind it.
    const bool plate = isFocused() && isOnTelevision();
    title_->setTextColor(chosen_ && !plate ? Color::white() : Color::label());
    contentView()->setBackgroundColor(plate ? Color::clear() : chosen_ ? accentColor() : Color::clear());
}

double KindCell::widthFor(const std::string &name) {
    static const auto label = makeLabel(15, FontWeight::Semibold);
    label->setText(name);
    return std::ceil(label->sizeThatFits({1000, height}).width) + 24;
}

void KindCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (title_) {
        title_->setFrame(contentView()->bounds());
    }
}

std::optional<FocusEffect> KindCell::focusEffect() const {
    return title_ ? PageCell::focusEffect(*title_->superview(), FocusStyle::Control) : std::nullopt;
}

// MARK: SongCell

// A mouse drags it too: its wheel only goes up and down.
class KindList final : public CollectionView {
    public:
    explicit KindList(std::shared_ptr<CollectionViewLayout> layout) : CollectionView(std::move(layout)) {
        setSupportsPointerDragScrolling(true);
    }
};

std::shared_ptr<KindBar>
KindBar::create(const std::shared_ptr<ScrollView> &over, std::function<void(size_t)> choose) {
    const auto bar = std::make_shared<KindBar>();
    bar->choose_ = std::move(choose);
    CollectionViewCompositionalLayoutConfiguration configuration;
    configuration.scrollDirection = CollectionViewScrollDirection::Horizontal;
    const auto layout = std::make_shared<CollectionViewCompositionalLayout>(
        [weak = std::weak_ptr(bar)](size_t, const CollectionLayoutEnvironment &) {
            using Dimension = CollectionLayoutDimension;
            const double scale = pageScale();
            std::vector<std::shared_ptr<CollectionLayoutItem>> items;
            double whole = 0;
            const auto bar = weak.lock();
            for (const auto &kind : bar->kinds_) {
                const double wide = KindCell::widthFor(kind.name) * scale;
                items.push_back(CollectionLayoutItem::make({Dimension::absolute(wide), Dimension::fractionalHeight(1)}));
                whole += wide;
            }
            auto section = CollectionLayoutSection::make(CollectionLayoutGroup::horizontal(
                {Dimension::absolute(std::max(1.0, whole)), Dimension::absolute(KindCell::height * scale)}, std::move(items)
            ));
            // The edge that a television does not show for sure is already one.
            const double side = isOnTelevision() && bar->list_->safeAreaInsets().left > 0 ? 0 : margin * scale;
            section->setContentInsets({0, side, 0, side});
            return section;
        },
        configuration
    );
    bar->list_ = std::make_shared<KindList>(layout);
    bar->list_->setBackgroundColor(Color::clear());
    bar->list_->setShowsHorizontalScrollIndicator(false);
    bar->list_->setAlwaysBounceHorizontal(true);
    bar->list_->registerCellClass<KindCell>("kind");
    bar->list_->setDataSource(bar);
    bar->list_->setDelegate(bar);
    bar->addSubview(bar->list_);
    // What goes under it fades, as under the field.
    bar->addInteraction(std::make_shared<ScrollEdgeElementContainerInteraction>(over, ScreenEdge::Top));
    return bar;
}

void KindBar::show(const std::vector<std::string> &names, size_t chosen) {
    const bool same = std::ranges::equal(names, kinds_, {}, {}, &Item::name);
    if (same && (kinds_.empty() || kinds_[chosen].enabled)) {
        return;
    }
    kinds_.clear();
    for (const auto &name : names) {
        kinds_.push_back({.name = name, .enabled = kinds_.size() == chosen});
    }
    list_->reloadData();
    if (!same) {
        list_->setContentOffset({}, false);
    } else {
        list_->scrollToItemAtIndexPath({0, chosen}, CollectionViewScrollPosition::CenteredHorizontally, true);
    }
}

std::shared_ptr<CollectionViewCell>
KindBar::cellForItemAtIndexPath(CollectionView &view, const IndexPath &path) {
    auto cell = view.dequeueReusableCell<KindCell>("kind", path);
    cell->configure(kinds_[path.item]);
    return cell;
}

void KindBar::didSelectItemAtIndexPath(CollectionView &view, const IndexPath &path) {
    view.deselectItemAtIndexPath(path, false);
    choose_(path.item);
}

void KindBar::layoutSubviews() {
    View::layoutSubviews();
    const auto size = bounds().size;
    const double scale = pageScale();
    list_->setFrame({0, (height - 11 - KindCell::height) * scale, size.width, KindCell::height * scale});
}

void SongCell::configure(const Item &item, size_t number, std::shared_ptr<Menu> menu) {
    if (!cover_) {
        cover_ = makeCover(6);
        shade_ = std::make_shared<View>();
        shade_->setBackgroundColor(Color::black().withAlphaComponent(0.45f));
        shade_->setUserInteractionEnabled(false);
        percent_ = makeLabel(11, FontWeight::Semibold, Color::white());
        percent_->setTextAlignment(TextAlignment::Center);
        percent_->setUserInteractionEnabled(false);
        downloadSpinner_ = std::make_shared<ActivityIndicatorView>(ActivityIndicatorViewStyle::Medium);
        downloadSpinner_->setUserInteractionEnabled(false);
        downloadSpinner_->setHidden(true);
        number_ = makeLabel(16, FontWeight::Regular, Color::secondaryLabel());
        number_->setTextAlignment(TextAlignment::Center);
        title_ = makeLabel(16, FontWeight::Regular);
        explicit_ = makeLabel(9, FontWeight::Bold, Color::systemBackground());
        explicit_->setText("E");
        explicit_->setTextAlignment(TextAlignment::Center);
        explicit_->setBackgroundColor(Color::secondaryLabel());
        explicit_->layer()->setCornerRadius(3);
        subtitle_ = makeLabel(13, FontWeight::Regular, Color::secondaryLabel());
        playing_ = std::make_shared<ImageView>(symbol("speaker.wave.3.fill", 15));
        playing_->setTintColor(accentColor());
        playing_->setContentGravity(lightmorph::ContentGravity::Center);
        more_ = makeSymbolButton("ellipsis", 17, tr("More"), {});
        more_->setShowsMenuAsPrimaryAction(true);
        more_->addAction(
            [this](const std::shared_ptr<Control> &) {
                if (add_) {
                    // It may be shown again meanwhile.
                    const auto add = add_;
                    add();
                }
            },
            ControlEvent::PrimaryActionTriggered
        );
        star_ = std::make_shared<ImageView>(symbol("star.fill", 9));
        star_->setTintColor(Color::secondaryLabel());
        star_->setContentGravity(lightmorph::ContentGravity::Center);
        const auto mark = [](const char *name) {
            auto view = std::make_shared<ImageView>(symbol(name, 15));
            view->setTintColor(Color::tertiaryLabel());
            view->setContentGravity(lightmorph::ContentGravity::Center);
            return view;
        };
        arrow_ = mark("chevron.forward");
        handle_ = mark("line.3.horizontal");
        handle_->setUserInteractionEnabled(true);
        drag_ = std::make_shared<PanGestureRecognizer>();
        // Before the list scrolls.
        drag_->setHysteresis(0);
        drag_->addTarget(std::static_pointer_cast<SongCell>(shared_from_this()), &SongCell::handleDrag);
        handle_->addGestureRecognizer(drag_);
        separator_ = std::make_shared<View>();
        separator_->setBackgroundColor(Color::separator());
        const std::vector<std::shared_ptr<View>> views{
            cover_, shade_, percent_, downloadSpinner_, number_, title_, explicit_, subtitle_, playing_, more_, arrow_, handle_, separator_, star_
        };
        for (const auto &view : views) {
            contentView()->addSubview(view);
        }
        auto selected = std::make_shared<View>();
        selected->setBackgroundColor(Color::quaternarySystemFill());
        selected->layer()->setCornerRadius(10);
        setSelectedBackgroundView(selected);
    }
    item_ = item;
    numbered_ = number > 0;
    cover_->setHidden(numbered_);
    if (numbered_) {
        number_->setText(std::to_string(number));
    } else {
        cover_->setURL(smallCover(item.cover));
    }
    round_ = item.kind == MusicKindArtist;
    title_->setText(item.name);
    explicit_->setHidden(!item.isExplicit);
    explicit_->setAccessibilityLabel(tr("Explicit"));
    subtitle_->setText(item.offline ? item.subtitle + " · " + tr("Local File") : item.subtitle);
    more_->setHidden(!menu);
    arrow_->setHidden(item.isSong());
    more_->setImage(symbol("ellipsis", 17));
    more_->setMenu(std::move(menu));
    setToolTip(more_, tr("More"));
    add_ = {};
    setDragHandler({});
    contentView()->setAlpha(item.enabled || !item.isSong() ? 1 : 0.4);
    updateState();
    setNeedsLayout();
}

bool SongCell::showMenu() {
    return more_ && more_->menu() && !more_->isHidden() && more_->showMenu();
}

void SongCell::setAdder(std::function<void()> add, bool added) {
    more_->setMenu(nullptr);
    more_->setHidden(!add);
    more_->setImage(symbol(added ? "checkmark" : "plus.circle", added ? 17 : 20));
    more_->setUserInteractionEnabled(!added);
    setToolTip(more_, added ? tr("Added") : tr("Add"));
    arrow_->setHidden(true);
    add_ = std::move(add);
}

void SongCell::setDragHandler(std::function<void(PanGestureRecognizer &)> handler) {
    dragged_ = std::move(handler);
    handle_->setHidden(!dragged_);
    if (dragged_) {
        more_->setHidden(true);
    }
}

void SongCell::handleDrag(PanGestureRecognizer &gesture) {
    if (dragged_) {
        dragged_(gesture);
    }
}

void SongCell::updateState() {
    if (!title_) {
        return;
    }
    star_->setHidden(!item_.isSong() || !Engine::shared().isFavorite(item_));
    const bool playing = !item_.address.empty() && Engine::shared().state().address == item_.address;
    title_->setTextColor(playing ? accentColor() : Color::label());
    playing_->setHidden(!playing || !numbered_);
    number_->setHidden(playing || !numbered_);
    const float progress = Engine::shared().downloadProgress(item_.address);
    const bool coming = progress >= 0;
    shade_->setHidden(!coming || numbered_);
    downloadSpinner_->setHidden(!coming);
    downloadSpinner_->setColor(numbered_ ? std::optional<Color>{} : std::optional<Color>{Color::white()});
    if (coming) {
        if (!downloadSpinner_->isAnimating()) {
            downloadSpinner_->startAnimating();
        }
    } else if (downloadSpinner_->isAnimating()) {
        downloadSpinner_->stopAnimating();
    }
    percent_->setHidden(!coming || numbered_);
    if (coming) {
        percent_->setText(std::to_string(int(progress * 100 + 0.5f)) + "%");
        if (numbered_) {
            number_->setHidden(true);
            playing_->setHidden(true);
        }
    }
}

void SongCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!cover_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    // It reaches into the margins, so neither the cover nor the dots touch its edge.
    selectedBackgroundView()->setFrame({-8, 0, bounds().size.width + 16, bounds().size.height});
    const bool mixed = size.height >= mixedHeight;
    // Those of a search go on to the side of the page, where nothing is beside them.
    const bool on = mixed && traitCollection().horizontalSizeClass == UserInterfaceSizeClass::Compact;
    title_->setFont(Font::systemFont(mixed ? 15 : 16));
    const double picture = mixed ? 58 : 46;
    const double text = numbered_ ? 30 : picture + 12;
    const double middle = (size.height - picture) / 2;
    cover_->setFrame({0, middle, picture, picture});
    cover_->layer()->setCornerRadius(round_ ? picture / 2 : 6);
    shade_->setFrame(cover_->frame());
    shade_->layer()->setCornerRadius(cover_->layer()->cornerRadius());
    percent_->setFrame(numbered_ ? lightmorph::Rect{-4, middle, 30, picture} : lightmorph::Rect{0, middle + picture - 20, picture, 18});
    downloadSpinner_->setFrame(numbered_ ? lightmorph::Rect{0, middle + (picture - 20) / 2, 20, 20}
                                        : lightmorph::Rect{(picture - 22) / 2, middle + (picture - 22) / 2 - 8, 22, 22});
    number_->setFrame({-4, middle, 30, picture});
    playing_->setFrame({-4, middle, 30, picture});
    const double width = std::max(0.0, size.width - text - 40);
    const bool one = subtitle_->text().empty();
    const lightmorph::Rect name{text, one ? middle : size.height / 2 - 20, width, one ? picture : 21};
    const double badge = item_.isExplicit ? 13 : 0;
    title_->setFrame({name.origin.x, name.origin.y, width - (badge > 0 ? badge + 5 : 0), name.size.height});
    if (badge > 0) {
        const double end = std::min(title_->bounds().size.width, title_->sizeThatFits({1e4, name.size.height}).width);
        explicit_->setFrame({text + end + 5, name.origin.y + (name.size.height - badge) / 2, badge, badge});
    }
    subtitle_->setFrame({text, size.height / 2 + 2, width, 17});
    // Its dots end where the line below does.
    more_->setFrame({size.width - (on ? 34 : 31), middle, 44, picture});
    arrow_->setFrame({size.width - (on ? 12 : 20), middle, 20, picture});
    handle_->setFrame({size.width - 31, middle, 44, picture});
    // In the margin, as the rows of the others begin at the same place.
    star_->setFrame({-15, middle, 12, picture});
    const double line = 1 / std::max(1.0, traitCollection().displayScale);
    separator_->setFrame({text, size.height - line, size.width - text + (on ? margin : 0), line});
}

// A held button of the remote opens the menu of its dots.
std::optional<FocusEffect> SongCell::focusEffect() const {
    auto effect = cover_ ? PageCell::focusEffect(*cover_->superview(), FocusStyle::Row, 20) : std::nullopt;
    if (effect) {
        effect->cornerRadius = 16;
    }
    return effect;
}

// MARK: HeaderCell

namespace {
constexpr double headerButton = 46;
constexpr double headerPlay = 150;
constexpr double headerSpacing = 14;
constexpr double headerBelow = 8;
constexpr double headerAbove = 8;
// Under a cover, where the songs begin.
constexpr double coverBelow = 20;

std::shared_ptr<Label> makeHeaderTitle() {
    auto title = makeLabel(22, FontWeight::Bold);
    title->setNumberOfLines(2);
    return title;
}

double titleHeight(const Label &title, double width) {
    return std::min(84.0, title.sizeThatFits({width, 200}).height);
}

std::shared_ptr<Button> makeHeaderButton(const std::string &label) {
    auto button = std::make_shared<Button>();
    button->addInteraction(std::make_shared<ToolTipInteraction>(label));
    return button;
}
} // namespace

void HeaderCell::configure(
    const Page &page, const std::string &address, double beside, std::function<void(bool)> save
) {
    if (!title_) {
        title_ = makeHeaderTitle();
        subtitle_ = makeLabel(20, FontWeight::Regular);
        detail_ = makeLabel(13, FontWeight::Medium);
        play_ = makeHeaderButton(tr("Play"));
        shuffle_ = makeHeaderButton(tr("Shuffle"));
        saveButton_ = makeHeaderButton(tr("Add to Library"));
        const std::vector<std::shared_ptr<View>> views{title_, subtitle_, detail_, play_, shuffle_, saveButton_};
        for (const auto &view : views) {
            contentView()->addSubview(view);
        }
        // The buttons go with the cell.
        for (const bool shuffled : {false, true}) {
            (shuffled ? shuffle_ : play_)
                ->addAction(
                    [this, shuffled](const std::shared_ptr<Control> &) {
                        Engine::shared().play(address_, {}, shuffled);
                        if (isOnTelevision()) {
                            shell().player();
                        }
                    },
                    ControlEvent::PrimaryActionTriggered
                );
        }
        saveButton_->addAction(
            [this](const std::shared_ptr<Control> &) {
                saved_ = !saved_;
                updateButtons();
                save_(saved_);
            },
            ControlEvent::PrimaryActionTriggered
        );
    }
    if (!tile_) {
        tile_ = std::make_shared<View>();
        tile_->setBackgroundColor(Color::secondarySystemFill());
        tile_->layer()->setCornerRadius(10);
        tile_->layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
        mark_ = std::make_shared<ImageView>(symbol("music.note.list", 92));
        mark_->setTintColor(Color::tertiaryLabel());
        mark_->setContentGravity(lightmorph::ContentGravity::Center);
        tile_->addSubview(mark_);
        contentView()->addSubview(tile_);
        cover_ = makeCover(10);
        name_ = std::make_shared<CoverName>();
        cover_->addSubview(name_);
        contentView()->addSubview(cover_);
    }
    address_ = address;
    save_ = std::move(save);
    saved_ = page.saved;
    hasCover_ = !page.cover.empty();
    coverURL_ = largeCover(page.cover);
    name_->show({.address = address, .name = page.title, .cover = page.cover});
    plays_ = !page.sections.empty();
    tile_->setHidden(hasCover_ || page.title.empty());
    title_->setText(page.title);
    subtitle_->setText(page.subtitle);
    // How many songs there are is below them too.
    detail_->setText(page.description.empty() ? page.detail : page.description);
    for (const auto &label : {title_, subtitle_, detail_}) {
        label->setHidden(!hasCover_ && tile_->isHidden());
    }
    updateButtons();
    setBeside(beside);
}

void HeaderCell::setBeside(double beside) {
    beside_ = beside;
    const bool framed = hasCover_ && coverSide() > 0;
    cover_->setHidden(!framed);
    if (framed) {
        cover_->setURL(coverURL_);
    }
    title_->setFont(Font::systemFont(beside >= 0 ? 34 : 22, FontWeight::Bold));
    for (const auto &label : {title_, subtitle_, detail_}) {
        label->setTextAlignment(beside >= 0 ? TextAlignment::Natural : TextAlignment::Center);
    }
    setNeedsLayout();
}

void HeaderCell::setShades(const Shades &shades) {
    shades_ = shades;
    // A picture that was already here says them before there are buttons, which get them then.
    if (title_) {
        updateButtons();
    }
}

void HeaderCell::updateButtons() {
    const Color front = shades_ ? shades_->front : Color::label();
    title_->setTextColor(front);
    subtitle_->setTextColor(front.withAlphaComponent(0.9f));
    detail_->setTextColor(front.withAlphaComponent(0.65f));
    const auto circle = [&](const std::shared_ptr<Button> &button, const char *image) {
        auto configuration = ButtonConfiguration::glass();
        configuration.image = symbol(image, 18);
        configuration.foregroundColor = front;
        configuration.contentInsets = {};
        button->setConfiguration(configuration);
    };
    circle(shuffle_, "shuffle");
    circle(saveButton_, saved_ ? "checkmark" : "plus");
    saveButton_->setHidden(!save_);
    play_->setHidden(!plays_);
    shuffle_->setHidden(!plays_);
    ButtonConfiguration configuration;
    configuration.style = ButtonConfiguration::Style::Filled;
    configuration.cornerRadius = ButtonConfiguration::capsule;
    configuration.image = symbol("play.fill", 16);
    configuration.imagePadding = 6;
    configuration.title = tr("Play");
    configuration.titleFont = Font::systemFont(17, FontWeight::Semibold);
    configuration.contentInsets = {};
    configuration.foregroundColor = shades_ ? shades_->back : Color::systemBackground();
    configuration.backgroundColor = front;
    play_->setConfiguration(configuration);
}

double HeaderCell::heightFor(const Page &page, double width, double beside, double room) {
    if (page.cover.empty() && page.title.empty()) {
        return headerButton + 20;
    }
    if (beside > coverSpacing) {
        return headerAbove + beside - coverSpacing + coverBelow;
    }
    if (page.cover.empty()) {
        room = tileSide + (beside >= 0 ? 20 : 28);
    }
    if (beside >= 0) {
        return room;
    }
    const auto title = makeHeaderTitle();
    title->setText(page.title);
    return room + titleHeight(*title, width) + (page.subtitle.empty() ? 0 : 27) + (page.detail.empty() ? 0 : 22) +
           (page.sections.empty() ? 0 : headerSpacing + headerButton) + headerBelow;
}

void HeaderCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (!title_) {
        return;
    }
    const auto size = contentView()->bounds().size;
    const bool words = !title_->isHidden();
    const bool middle = words && beside_ < 0;
    const double left = words ? std::max(0.0, beside_) : 0;
    const double side = coverSide() > 0 ? coverSide() : tileSide;
    tile_->setFrame({middle ? (size.width - side) / 2 : 0, headerAbove, side, side});
    mark_->setFrame({0, 0, side, side});
    cover_->setFrame(tile_->frame());
    name_->setFrame({0, 0, side, side});
    const double width = std::max(0.0, size.width - left);
    const double subtitle = subtitle_->text().empty() ? 0 : 27;
    const double detail = detail_->text().empty() ? 0 : 22;
    // Up from the buttons: the picture takes what is left.
    const double below = coverSide() > 0 ? coverBelow : headerBelow;
    const double buttons = words ? size.height - below - headerButton : 0;
    const double bottom = plays_ ? buttons - (middle ? headerSpacing : 20) : size.height - below;
    if (words) {
        const double title = titleHeight(*title_, width);
        detail_->setFrame({left, bottom - 18, width, 18});
        subtitle_->setFrame({left, bottom - detail - 26, width, 25});
        title_->setFrame({left, bottom - detail - subtitle - title, width, title});
    }
    // The play is in the middle, with a save or without it.
    double x = middle ? (size.width - headerPlay) / 2 - headerSpacing - headerButton : left;
    shuffle_->setFrame({x, buttons, headerButton, headerButton});
    x += headerButton + headerSpacing;
    play_->setFrame({x, buttons, headerPlay, headerButton});
    saveButton_->setFrame({x + headerPlay + headerSpacing, buttons, headerButton, headerButton});
}

// MARK: AddCell

void AddCell::configure(const Item &item) {
    if (!tile_) {
        tile_ = std::make_shared<View>();
        tile_->setBackgroundColor(Color::secondarySystemFill());
        tile_->layer()->setCornerRadius(6);
        mark_ = std::make_shared<ImageView>(symbol("plus", 18));
        mark_->setTintColor(accentColor());
        mark_->setContentGravity(lightmorph::ContentGravity::Center);
        title_ = makeLabel(17, FontWeight::Regular);
        const std::vector<std::shared_ptr<View>> views{tile_, mark_, title_};
        for (const auto &view : views) {
            contentView()->addSubview(view);
        }
    }
    title_->setText(item.name);
}

void AddCell::setHighlighted(bool highlighted) {
    CollectionViewCell::setHighlighted(highlighted);
    contentView()->setAlpha(highlighted ? pressedAlpha : 1);
}

void AddCell::layoutSubviews() {
    PageCell::layoutSubviews();
    if (tile_) {
        const auto size = contentView()->bounds().size;
        for (const auto &view : std::vector<std::shared_ptr<View>>{tile_, mark_}) {
            view->setFrame({0, (size.height - 46) / 2, 46, 46});
        }
        title_->setFrame({58, 0, size.width - 58, size.height});
    }
}

std::optional<FocusEffect> AddCell::focusEffect() const {
    return tile_ ? PageCell::focusEffect(*tile_->superview(), FocusStyle::Row, 20) : std::nullopt;
}

// MARK: Card

void Card::layoutSubviews() {
    CollectionReusableView::layoutSubviews();
    setBackgroundColor(Color::secondarySystemFill().withAlphaComponent(0.1f));
    layer()->setCornerRadius(16);
    layer()->setCornerCurve(lightmorph::CornerCurve::Continuous);
}

// MARK: SectionHeader

void SectionHeader::configure(
    const std::string &title,
    std::function<void()> open,
    const std::string &actionTitle,
    std::function<void()> action,
    HeaderStyle style
) {
    const bool isTitle = style == HeaderStyle::Title;
    if (!button_) {
        button_ = std::make_shared<Button>();
        button_->setContentHorizontalAlignment(ButtonHorizontalAlignment::Leading);
        button_->addAction(
            [this](const std::shared_ptr<Control> &) { open_(); }, ControlEvent::PrimaryActionTriggered
        );
        addSubview(button_);
        actionButton_ = std::make_shared<Button>(ButtonType::System);
        actionButton_->addAction(
            [this](const std::shared_ptr<Control> &) { action_(); }, ControlEvent::PrimaryActionTriggered
        );
        addSubview(actionButton_);
        line_ = std::make_shared<View>();
        line_->setBackgroundColor(Color::separator());
        addSubview(line_);
    }
    line_->setHidden(style != HeaderStyle::List || isOnTelevision());
    action_ = std::move(action);
    actionButton_->setTitle(actionTitle);
    actionButton_->setTintColor(style == HeaderStyle::Quiet ? Color::secondaryLabel() : accentColor());
    if (isOnTelevision()) {
        ButtonConfiguration configuration;
        configuration.title = actionTitle;
        configuration.titleFont = Font::systemFont(27, FontWeight::Regular);
        configuration.foregroundColor = Color::label();
        configuration.contentInsets = {0, inset(), 0, inset()};
        actionButton_->setConfiguration(configuration);
    }
    actionButton_->setHidden(!action_);
    open_ = std::move(open);
    ButtonConfiguration configuration;
    configuration.title = title;
    const double scale = pageScale();
    configuration.titleFont =
        Font::systemFont((isTitle ? 22 : 17) * scale, isTitle ? FontWeight::Bold : FontWeight::Semibold);
    // On a television the covers say more, and are what a remote goes to.
    configuration.foregroundColor = isOnTelevision() ? Color::secondaryLabel() : Color::label();
    configuration.contentInsets = {0, inset(), 0, inset()};
    configuration.imagePlacement = ButtonImagePlacement::Trailing;
    configuration.imagePadding = 6;
    if (open_) {
        configuration.image = symbol("chevron.forward", 15 * scale, ImageSymbolWeight::Bold)
                                  ->withTintColor(Color::secondaryLabel());
    }
    button_->setConfiguration(configuration);
    button_->setUserInteractionEnabled(bool(open_));
    setNeedsLayout();
}

// The plate of a remote's focus goes as far beyond the words.
double SectionHeader::inset() {
    return isOnTelevision() ? 24 : 0;
}

void SectionHeader::layoutSubviews() {
    CollectionReusableView::layoutSubviews();
    if (button_) {
        const auto size = bounds().size;
        const double width = std::min(size.width, button_->sizeThatFits(size).width);
        const double above = isOnTelevision() ? 7 : 4;
        const double tall = line_->isHidden() ? height * pageScale() : size.height;
        button_->setFrame({-inset(), above, width, tall - 2 * above});
        const double action = actionButton_->sizeThatFits(size).width;
        actionButton_->setFrame({size.width - action, 4, action, size.height - 8});
        const double line = 1 / std::max(1.0, traitCollection().displayScale);
        line_->setFrame({0, size.height - line, size.width + margin, line});
    }
}

// MARK: SectionFooter

void SectionFooter::configure(const Section &section) {
    if (!label_) {
        label_ = makeLabel(15 * pageScale(), FontWeight::Regular, Color::secondaryLabel());
        addSubview(label_);
    }
    uint64_t milliseconds = 0;
    for (const auto &item : section.items) {
        milliseconds += item.milliseconds;
    }
    const auto counted = [](uint64_t count, const std::string &one) {
        return tr(std::to_string(count) + " " + one + (count == 1 ? "" : "s"));
    };
    const auto minutes = std::max<uint64_t>(1, milliseconds / 60'000);
    label_->setText(
        counted(section.items.size(), "song") + ", " +
        (minutes >= 60 ? counted(minutes / 60, "hour") + (minutes % 60 ? " " + counted(minutes % 60, "minute") : "")
                       : counted(minutes, "minute"))
    );
}

void SectionFooter::layoutSubviews() {
    CollectionReusableView::layoutSubviews();
    if (label_) {
        label_->setFrame({0, 12 * pageScale(), bounds().size.width, 20 * pageScale()});
    }
}

} // namespace music
