#pragma once

#include "Engine.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/View/View.h"

namespace music {

// What is done with songs and playlists, which each says once it is done, or why it was not.

void setFavorite(const Item &song, bool favorite);
void playNext(const Item &song);
void enqueue(const Item &song);
// Puts an album, a playlist, an artist or a podcast in the library, or takes it out.
void setSaved(const Item &item, bool saved);

// Songs, and what has them.
bool canAddToPlaylist(const Item &item);
// A song, or all that something has. Who asks may say that it was done instead.
void addToPlaylist(const Item &item, const Item &playlist, std::function<void(bool done)> answer = {});
void removeFromPlaylist(const Item &song, const std::string &playlist);
// Asks for the playlist first.
void choosePlaylist(const Item &item);
// Asks for its name, and puts something in it if there is something.
void makePlaylist(const Item &first = {});
void editPlaylist(const Item &playlist);
// Shows songs to choose from.
void chooseSongs(const Item &playlist);
// Asks whether to, out of the button or the view that it was asked with.
void deletePlaylist(
    const Item &playlist, std::weak_ptr<morphglass::View> source, std::weak_ptr<morphglass::BarButtonItem> button = {}
);
// Offers a link with which others can add songs.
void invite(const Item &playlist, std::weak_ptr<morphglass::View> source);

// Its address in the site of Spotify or of YouTube, or nothing where it has none.
std::string linkOf(const std::string &address);
// Offers the link of the item.
void share(const Item &item, std::weak_ptr<morphglass::View> source);

// Says why something was not done, with a way to sign in where that is what it takes.
void showProblem(const std::string &title, const std::string &reason);

} // namespace music
