#include "Actions.h"
#include "App.h"
#include "Cells.h"
#include "Morphglass/Application/Application.h"
#include "Morphglass/Application/Pasteboard.h"
#include "Morphglass/Controllers/ActivityViewController/ActivityViewController.h"
#include "Morphglass/Controllers/AlertController/AlertController.h"
#include "Morphglass/Controllers/NavigationController/NavigationController.h"
#include "Morphglass/Controllers/Presentation/PopoverPresentationController.h"
#include "Notice.h"
#include "PageController.h"
#include "PlaylistEditor.h"
#include "Words.h"
#include <algorithm>

using namespace morphglass;

namespace music {
namespace {
// Does something, and then what follows if it was done.
void perform(
    MusicAction action,
    double number,
    const std::string &text,
    const char *problem,
    std::function<void(const std::string &answer)> then
) {
    Engine::shared().perform(
        action, number, text, [problem, then = std::move(then)](const std::string &error, const std::string &answer) {
            error.empty() ? then(answer) : showProblem(problem, error);
        }
    );
}

Item favorites() {
    Item item;
    item.address = "liked";
    item.name = tr("Favorite Songs");
    item.kind = MusicKindPlaylist;
    return item;
}

std::function<void()> opening(const Item &item) {
    return [item] { shell().open(item); };
}

std::shared_ptr<NavigationController> makeSheet(const std::shared_ptr<ViewController> &root, double height = 600) {
    auto navigation = std::make_shared<NavigationController>();
    navigation->pushViewController(root, false);
    navigation->setModalPresentationStyle(PresentationStyle::FormSheet);
    navigation->setPreferredContentSize({460, height});
    closeWithEscape(*navigation);
    return navigation;
}

std::shared_ptr<BarButtonItem> closeItem(const std::shared_ptr<ViewController> &controller) {
    return BarButtonItem::systemItem(BarButtonSystemItem::Close, [weak = std::weak_ptr(controller)] {
        if (const auto shown = weak.lock()) {
            shown->dismiss(true);
        }
    });
}

std::string encoded(std::string_view text) {
    constexpr char digits[] = "0123456789ABCDEF";
    std::string result;
    for (const char letter : text) {
        const auto byte = static_cast<unsigned char>(letter);
        if (std::isalnum(byte) || std::string_view("-._~").find(letter) != std::string_view::npos) {
            result += letter;
        } else {
            result += {'%', digits[byte >> 4], digits[byte & 15]};
        }
    }
    return result;
}

// Offers a link: where most people send one, copying it and, on a phone, all that its system has.
void offer(
    const std::string &title, const std::string &url, std::shared_ptr<const Image> image, const std::weak_ptr<View> &source
) {
    // It may have left with the menu.
    auto view = source.lock();
    if (!view || !view->window()) {
        view = shell().front()->view();
    }
    const auto place = [](const char *name, const char *mark, Color color, std::string address) {
        Activity activity;
        activity.identifier = std::string("music.share.") + mark;
        activity.title = name;
        activity.image = symbol(mark, 28);
        activity.category = Activity::Category::Share;
        activity.color = color;
        activity.perform = [address = std::move(address)](const auto &) { Application::openURL(address); };
        return activity;
    };
    const auto link = encoded(url);
    const auto words = encoded(title);
    std::vector<Activity> activities{
        place("WhatsApp", "whatsapp", Color(0.15f, 0.83f, 0.4f), "https://wa.me/?text=" + words + "%0A" + link),
        place("Telegram", "telegram", Color(0.16f, 0.64f, 0.93f), "https://t.me/share/url?url=" + link + "&text=" + words),
        place("X", "x.logo", Color(0.06f, 0.06f, 0.07f), "https://x.com/intent/post?text=" + words + "&url=" + link),
        place("Facebook", "facebook", Color(0.03f, 0.4f, 1), "https://www.facebook.com/sharer/sharer.php?u=" + link),
    };
    Activity copy;
    copy.identifier = "music.share.copy";
    copy.title = tr("Copy Link");
    copy.image = symbol("link", 28);
    copy.perform = [url, title](const auto &) {
        Pasteboard::general().setString(url);
        showNotice({tr("Link Copied"), title, {}, "link", nullptr});
    };
    activities.push_back(std::move(copy));
    if (const auto &system = Engine::shared().systemShare()) {
        Activity more;
        more.identifier = "music.share.more";
        more.title = tr("More");
        more.image = symbol("ellipsis", 28);
        more.perform = [system, text = title + "\n" + url](const auto &) { system(text); };
        activities.push_back(std::move(more));
    }
    const auto sheet = std::make_shared<ActivityViewController>(
        std::vector{SharedItem{title, url, std::move(image)}}, std::move(activities)
    );
    sheet->setExcludedActivities({Activity::copyIdentifier});
    closeWithEscape(*sheet);
    ActivityViewController::presentFromView(sheet, *view);
}
} // namespace

void showProblem(const std::string &title, const std::string &reason) {
    const bool library = Engine::shared().state().library;
    const auto alert = AlertController::create(library ? title : tr("Your Account"), reason);
    if (library) {
        alert->addAction(AlertAction::create("OK", AlertAction::Style::Default));
    } else {
        const auto signIn = AlertAction::create(tr("Sign In"), AlertAction::Style::Default, [](AlertAction &) {
            Engine::shared().signIn();
        });
        alert->addAction(AlertAction::create(tr("Not Now"), AlertAction::Style::Cancel));
        alert->addAction(signIn);
        alert->setPreferredAction(signIn);
    }
    shell().front()->present(alert);
}

void setFavorite(const Item &song, bool favorite) {
    Engine::shared().setFavorite(song, favorite, [song, favorite](const std::string &error, const std::string &) {
        if (!error.empty()) {
            showProblem(favorite ? tr("Could Not Add to Favorites") : tr("Could Not Remove from Favorites"), error);
            return;
        }
        Engine::shared().changed("liked");
        if (favorite) {
            showNotice({tr("Added to"), tr("Favorite Songs"), {}, "star.fill", opening(favorites())});
        } else {
            showNotice({tr("Removed from Favorites"), song.name, {}, "star", nullptr});
        }
    });
}

void playNext(const Item &song) {
    perform(MusicActionPlayNext, 0, song.address, tr("Could Not Add the Song"), [song](const auto &) {
        showNotice({tr("Playing Next"), song.name, song.cover, {}, nullptr});
    });
}

void enqueue(const Item &song) {
    perform(MusicActionEnqueue, 0, song.address, tr("Could Not Add the Song"), [song](const auto &) {
        showNotice({tr("Added to Queue"), song.name, song.cover, {}, nullptr});
    });
}

void setSaved(const Item &item, bool saved) {
    Engine::shared().perform(
        MusicActionSave, saved, item.address, [item, saved](const std::string &error, const std::string &) {
            // Its page says again how it is, also if nothing was done.
            Engine::shared().changed(item.address);
            if (!error.empty()) {
                showProblem(saved ? tr("Could Not Add to Library") : tr("Could Not Remove from Library"), error);
                return;
            }
            showNotice({saved ? tr("Added to Library") : tr("Removed from Library"), item.name, item.cover, {}, nullptr});
        }
    );
}

bool canAddToPlaylist(const Item &item) {
    const bool has = item.kind == MusicKindAlbum || item.kind == MusicKindPlaylist;
    return Engine::shared().state().library && (item.isSong() || (has && isCatalog(item.address)));
}

void addToPlaylist(const Item &item, const Item &playlist, std::function<void(bool done)> answer) {
    Engine::shared().perform(
        MusicActionAddToPlaylist, 0, playlist.address + "\n" + item.address,
        [item, playlist, answer = std::move(answer)](const std::string &error, const std::string &count) {
            if (answer) {
                answer(error.empty());
            }
            if (!error.empty()) {
                showProblem(tr("Could Not Add to the Playlist"), error);
                return;
            }
            Engine::shared().changed(playlist.address);
            if (!answer) {
                const auto &cover = playlist.cover.empty() ? item.cover : playlist.cover;
                const auto text = tr(count + (count == "1" ? " Song Added" : " Songs Added"));
                showNotice({text, playlist.name, cover, {}, opening(playlist)});
            }
        }
    );
}

void removeFromPlaylist(const Item &song, const std::string &playlist) {
    const auto text = playlist + "\n" + song.address;
    perform(MusicActionRemoveFromPlaylist, 0, text, tr("Could Not Remove the Song"), [song, playlist](const auto &) {
        Engine::shared().changed(playlist);
        showNotice({tr("Removed from Playlist"), song.name, song.cover, {}, nullptr});
    });
}

void choosePlaylist(const Item &item) {
    const auto page = PageController::createPicker("library:playlists", tr("Add to Playlist"), [item](const Item &playlist, const auto &) {
        shell().front()->dismiss(true);
        addToPlaylist(item, playlist);
    });
    page->navigationItem()->setLeftBarButtonItem(closeItem(page));
    auto fresh = std::make_shared<BarButtonItem>(tr("New Playlist"), [item, weak = std::weak_ptr(page)] {
        if (const auto shown = weak.lock()) {
            shown->dismiss(true, [item](bool) { makePlaylist(item); });
        }
    });
    fresh->setImage(symbol("plus", 18));
    page->navigationItem()->setRightBarButtonItem(fresh);
    shell().front()->present(makeSheet(page));
}

void chooseSongs(const Item &playlist) {
    const auto page = PageController::createPicker("recent", tr("Add Music"), [playlist](const Item &song, const auto &answer) {
        addToPlaylist(song, playlist, answer);
    });
    page->navigationItem()->setRightBarButtonItem(
        BarButtonItem::systemItem(BarButtonSystemItem::Done, [weak = std::weak_ptr(page)] {
            if (const auto shown = weak.lock()) {
                shown->dismiss(true);
            }
        })
    );
    shell().front()->present(makeSheet(page));
}

void makePlaylist(const Item &first) {
    const auto save = [first](const PlaylistEditor::Words &words, const PlaylistEditor::Answer &answer) {
        Engine::shared().perform(
            MusicActionCreatePlaylist, words.shown, words.name + "\n" + words.description,
            [first, name = words.name, answer](const std::string &error, const std::string &address) {
                answer(error);
                if (!error.empty()) {
                    return;
                }
                Item playlist;
                playlist.address = address;
                playlist.name = name;
                playlist.kind = MusicKindPlaylist;
                // Known at once, so that its page can be changed.
                auto playlists = Engine::shared().playlists();
                playlists.insert(playlists.begin(), playlist);
                Engine::shared().setPlaylists(std::move(playlists));
                Engine::shared().changed(address);
                first.address.empty() ? shell().open(playlist) : addToPlaylist(first, playlist);
            }
        );
    };
    // Without the question of who can see it.
    const double height = Engine::shared().state().youtube ? 376 : 430;
    shell().front()->present(makeSheet(PlaylistEditor::create({}, {}, save), height));
}

void editPlaylist(const Item &playlist) {
    // Not everything that has a menu knows its description.
    Engine::shared().page(playlist.address, [playlist](const Page &page) {
        if (!page.error.empty()) {
            showProblem(tr("Could Not Open the Playlist"), page.error);
            return;
        }
        const auto save = [address = playlist.address](const auto &words, const PlaylistEditor::Answer &answer) {
            Engine::shared().perform(
                MusicActionEditPlaylist, 0, address + "\n" + words.name + "\n" + words.description,
                [address, answer](const std::string &error, const auto &) {
                    answer(error);
                    if (error.empty()) {
                        Engine::shared().changed(address);
                    }
                }
            );
        };
        const PlaylistEditor::Words words{page.title, page.description, true};
        shell().front()->present(makeSheet(PlaylistEditor::create(words, page.cover, save), 376));
    });
}

void deletePlaylist(const Item &playlist, std::weak_ptr<View> source, std::weak_ptr<BarButtonItem> button) {
    const auto ask = AlertController::create(
        playlist.name, tr("Do you want to delete this playlist from your library?"), AlertController::Style::ActionSheet
    );
    ask->addAction(AlertAction::create(tr("Delete from Library"), AlertAction::Style::Destructive, [playlist](AlertAction &) {
        perform(MusicActionDeletePlaylist, 0, playlist.address, tr("Could Not Delete the Playlist"), [playlist](const auto &) {
            auto playlists = Engine::shared().playlists();
            std::erase_if(playlists, [&](const Item &item) { return item.address == playlist.address; });
            Engine::shared().setPlaylists(std::move(playlists));
            Engine::shared().changed(playlist.address, true);
            showNotice({tr("Deleted from Library"), playlist.name, playlist.cover, {}, nullptr});
        });
    }));
    ask->addAction(AlertAction::create(tr("Cancel"), AlertAction::Style::Cancel));
    const auto front = shell().front();
    if (const auto popover = ask->popoverPresentationController()) {
        const auto item = button.lock();
        const auto view = source.lock();
        if (item && item->view()) {
            popover->setSourceItem(item);
        } else if (view && view->window()) {
            popover->setSourceView(view);
        }
    }
    front->present(ask);
}

void invite(const Item &playlist, std::weak_ptr<View> source) {
    perform(MusicActionInvite, 0, playlist.address, tr("Could Not Make the Invitation"), [playlist, source](const auto &link) {
        offer(tr("Add songs to ") + playlist.name, link, nullptr, source);
    });
}

std::string linkOf(const std::string &address) {
    // Each has what it is and its name: spotify:track:id.
    const auto kind = address.find(':') + 1;
    const auto name = address.find(':', kind) + 1;
    if (!isCatalog(address) || !name) {
        return {};
    }
    const auto what = address.substr(kind, name - kind - 1);
    const auto id = address.substr(name);
    if (address.starts_with("spotify:")) {
        return "https://open.spotify.com/" + what + "/" + id;
    }
    // One made here is only here.
    if (what == "playlist" && !id.starts_with("own-")) {
        return "https://music.youtube.com/playlist?list=" + id;
    }
    return what == "track"    ? "https://music.youtube.com/watch?v=" + id
           : what == "album"  ? "https://music.youtube.com/browse/" + id
           : what == "artist" ? "https://music.youtube.com/channel/" + id
                              : "";
}

void share(const Item &item, std::weak_ptr<View> source) {
    const auto url = linkOf(item.address);
    if (url.empty()) {
        return;
    }
    const auto show = [url, source,
                       title = item.subtitle.empty() ? item.name : item.name + " — " + item.subtitle](
                          std::shared_ptr<const Image> image
                      ) { offer(title, url, std::move(image), source); };
    item.cover.empty() ? show(nullptr) : Engine::shared().picture(smallCover(item.cover), show);
}

} // namespace music
