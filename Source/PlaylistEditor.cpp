#include "PlaylistEditor.h"
#include "Actions.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Controllers/AlertController/AlertController.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/Presentation/PopoverPresentationController.h"
#include "Words.h"

using namespace morphglass;

namespace music {
namespace {
constexpr double margin = 20;
constexpr double row = 48;
constexpr double buttonHeight = 36;
} // namespace

std::shared_ptr<PlaylistEditor> PlaylistEditor::create(Words words, const std::string &cover, Save save, std::string photoOf) {
    auto controller = std::make_shared<PlaylistEditor>();
    controller->words_ = std::move(words);
    controller->url_ = cover;
    controller->save_ = std::move(save);
    controller->photoOf_ = std::move(photoOf);
    return controller;
}

std::shared_ptr<PlaylistEditor> PlaylistEditor::self() {
    return std::static_pointer_cast<PlaylistEditor>(shared_from_this());
}

void PlaylistEditor::viewDidLoad() {
    ViewController::viewDidLoad();
    setTitle(isNew() ? tr("New Playlist") : tr("Edit Playlist"));
    const auto weak = std::weak_ptr(self());
    close_ = BarButtonItem::systemItem(BarButtonSystemItem::Close, [weak] {
        if (const auto controller = weak.lock()) {
            controller->close();
        }
    });
    navigationItem()->setLeftBarButtonItem(close_);
    done_ = std::make_shared<BarButtonItem>(isNew() ? tr("Create") : tr("Save"), [weak] {
        if (const auto controller = weak.lock()) {
            controller->save();
        }
    });
    done_->setImage(symbol("checkmark", 18, ImageSymbolWeight::Semibold));
    navigationItem()->setRightBarButtonItem(done_);

    heading_ = makeLabel(17, FontWeight::Semibold);
    heading_->setText(std::string(title()));
    heading_->setTextAlignment(TextAlignment::Center);
    cancelButton_ = std::make_shared<Button>();
    cancelButton_->setAction([weak](const std::shared_ptr<Control> &) {
        if (const auto controller = weak.lock()) {
            controller->close();
        }
    });
    doneButton_ = std::make_shared<Button>();
    doneButton_->setAction([weak](const std::shared_ptr<Control> &) {
        if (const auto controller = weak.lock()) {
            controller->save();
        }
    });
    for (const auto &button : {cancelButton_, doneButton_}) {
        auto configuration = ButtonConfiguration::glass(
            button == doneButton_ ? ButtonConfiguration::Style::ProminentGlass : ButtonConfiguration::Style::Glass
        );
        configuration.title = button == cancelButton_ ? tr("Cancel") : isNew() ? tr("Create") : tr("Save");
        configuration.titleFont = Font::systemFont(14, FontWeight::Medium);
        button->setConfiguration(configuration);
    }
    const std::vector<std::shared_ptr<View>> desktop{heading_, cancelButton_, doneButton_};
    for (const auto &item : desktop) {
        view()->addSubview(item);
    }

    cover_ = makeCover(10);
    cover_->setURL(url_);
    view()->addSubview(cover_);
    if (!photoOf_.empty()) {
        picture_ = std::make_shared<ImageView>();
        picture_->setClipsToBounds(true);
        picture_->layer()->setCornerRadius(10);
        view()->addSubview(picture_);
        photo_ = std::make_shared<Button>();
        auto configuration = ButtonConfiguration::glass(ButtonConfiguration::Style::Glass);
        configuration.title = tr("Change Photo…");
        configuration.titleFont = Font::systemFont(14, FontWeight::Medium);
        photo_->setConfiguration(configuration);
        photo_->setAction([weak](const std::shared_ptr<Control> &) {
            if (const auto controller = weak.lock()) {
                changePhoto(controller->photoOf_, [weak](const std::string &file) {
                    if (const auto editor = weak.lock()) {
                        editor->picture_->setImage(Image::fromFile(file));
                    }
                });
            }
        });
        view()->addSubview(photo_);
    }
    const auto field = [&](const char *placeholder, const std::string &text, double size, FontWeight weight) {
        auto made = std::make_shared<TextField>();
        made->setBorderStyle(TextFieldBorderStyle::None);
        made->setPlaceholder(placeholder);
        made->setFont(Font::systemFont(size, weight));
        made->setText(text);
        made->addAction(
            [weak](const std::shared_ptr<Control> &) {
                if (const auto controller = weak.lock()) {
                    controller->update();
                }
            },
            ControlEvent::EditingChanged
        );
        made->addAction(
            [weak](const std::shared_ptr<Control> &) {
                if (const auto controller = weak.lock()) {
                    controller->save();
                }
            },
            ControlEvent::PrimaryActionTriggered
        );
        view()->addSubview(made);
        return made;
    };
    name_ = field(tr("Playlist Title"), words_.name, 20, FontWeight::Semibold);
    name_->setTextAlignment(TextAlignment::Center);
    description_ = field(tr("Description"), words_.description, 16, FontWeight::Regular);
    label_ = makeLabel(16, FontWeight::Regular);
    label_->setText(tr("Show on My Profile and in Search"));
    label_->setNumberOfLines(2);
    label_->setHidden(!isNew());
    view()->addSubview(label_);
    shown_ = std::make_shared<Switch>();
    shown_->setOn(words_.shown);
    shown_->setHidden(!isNew());
    view()->addSubview(shown_);
    for (auto &line : lines_) {
        line = std::make_shared<View>();
        line->setBackgroundColor(Color::separator());
        view()->addSubview(line);
    }
    update();
}

void PlaylistEditor::viewWillAppear(bool animated) {
    ViewController::viewWillAppear(animated);
    const bool desktop = isOnDesktop();
    navigationController()->setNavigationBarHidden(desktop);
    const std::vector<std::shared_ptr<View>> views{heading_, cancelButton_, doneButton_};
    for (const auto &item : views) {
        item->setHidden(!desktop);
    }
}

void PlaylistEditor::viewDidAppear(bool animated) {
    ViewController::viewDidAppear(animated);
    if (isNew()) {
        name_->becomeFirstResponder();
    }
}

PlaylistEditor::Words PlaylistEditor::written() const {
    const auto trimmed = [](std::string text) {
        const auto end = text.find_last_not_of(' ');
        text.erase(end == std::string::npos ? 0 : end + 1);
        return text.erase(0, text.find_first_not_of(' '));
    };
    return {trimmed(name_->text()), trimmed(description_->text()), shown_->isOn()};
}

void PlaylistEditor::update() {
    const auto words = written();
    const bool changed = words.name != words_.name || words.description != words_.description;
    done_->setEnabled(!words.name.empty() && changed);
    done_->setProminent(done_->isEnabled());
    doneButton_->setEnabled(done_->isEnabled());
    // What was written is not lost by pressing around it.
    navigationController()->setModalInPresentation(changed);
}

void PlaylistEditor::save() {
    if (!done_->isEnabled()) {
        return;
    }
    done_->setEnabled(false);
    doneButton_->setEnabled(false);
    save_(written(), [weak = std::weak_ptr(self())](const std::string &error) {
        const auto controller = weak.lock();
        if (!controller) {
            return;
        }
        if (error.empty()) {
            controller->dismiss(true);
            return;
        }
        controller->update();
        showProblem(tr("Could Not Save the Playlist"), error);
    });
}

void PlaylistEditor::close() {
    if (!navigationController()->isModalInPresentation()) {
        dismiss(true);
        return;
    }
    const auto ask =
        AlertController::create(written().name, tr("Do you want to discard your changes?"), AlertController::Style::ActionSheet);
    ask->addAction(AlertAction::create(
        tr("Discard Changes"), AlertAction::Style::Destructive,
        [weak = std::weak_ptr(self())](AlertAction &) {
            if (const auto controller = weak.lock()) {
                controller->dismiss(true);
            }
        }
    ));
    ask->addAction(AlertAction::create(tr("Cancel"), AlertAction::Style::Cancel));
    if (const auto popover = ask->popoverPresentationController()) {
        if (isOnDesktop()) {
            popover->setSourceView(cancelButton_);
        } else {
            popover->setSourceItem(close_);
        }
    }
    present(ask);
}

void PlaylistEditor::viewDidLayoutSubviews() {
    ViewController::viewDidLayoutSubviews();
    const auto size = view()->bounds().size;
    const auto safe = view()->safeAreaInsets();
    const double width = size.width - 2 * margin;
    // The fields stay above the keyboard of a phone.
    const double side = std::min({size.width * 0.44, size.height * 0.28, 200.0});
    const bool desktop = !heading_->isHidden();
    double top = safe.top + (desktop ? 52 : 12);
    heading_->setFrame({margin, safe.top + 18, width, 22});
    constexpr double button = 92;
    const double bottom = size.height - margin - buttonHeight;
    doneButton_->setFrame({size.width - margin - button, bottom, button, buttonHeight});
    cancelButton_->setFrame({size.width - margin - 2 * button - 10, bottom, button, buttonHeight});
    cover_->setFrame({(size.width - side) / 2, top, side, side});
    if (photo_) {
        picture_->setFrame(cover_->frame());
        top += side + 8;
        photo_->setFrame({(size.width - 160) / 2, top, 160, buttonHeight});
        top += buttonHeight + 8;
    } else {
        top += side + 24;
    }
    name_->setFrame({margin, top, width, row});
    top += row;
    const double thin = 1 / std::max(1.0, traitCollection().displayScale);
    lines_[0]->setFrame({margin, top, width, thin});
    description_->setFrame({margin, top + 4, width, row});
    top += row + 8;
    lines_[1]->setFrame({margin, top, width, thin});
    const auto knob = shown_->sizeThatFits(size);
    label_->setFrame({margin, top + 4, width - knob.width - 12, row});
    shown_->setFrame({margin + width - knob.width, top + 4 + (row - knob.height) / 2, knob.width, knob.height});
}

} // namespace music
