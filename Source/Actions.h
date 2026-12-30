#pragma once

#include "Engine.h"
#include "Morphglass/Views/BarButtonItem/BarButtonItem.h"
#include "Morphglass/Views/View/View.h"

namespace music {

// What is done with songs and playlists, which each says once it is done, or why it was not.

void setFavorite(const Item &song, bool favorite);
// Puts the picture of a file in the account.
// Lets the user choose a picture for a playlist, or without one for the account, and the square of it that is used.
// `changed` gets the file of what was uploaded.
void changePhoto(const std::string &playlist = {}, std::function<void(const std::string &file)> changed = {});
// The file that was chosen, which each system's picker gives.
void pickedPicture(const std::string &file);
void playNext(const Item &song);
void enqueue(const Item &song);
// Puts an album, a playlist or an artist in the library, or takes it out.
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
// Its address in the site of its service, or nothing where it has none.
std::string linkOf(const std::string &address);
// Offers the link of the item.
void share(const Item &item, std::weak_ptr<morphglass::View> source);

// Whether it can be kept on the disk: a song of Spotify, or something with many.
bool canDownload(const Item &item);
void download(const Item &item);
// Of a song, or of all of them with the address downloads. What is on its way stops.
void removeDownload(const Item &item);

// Keeps only the songs that have an imported source, without querying the service.
bool canSaveLocalMusic(const Item &item);
void saveLocalMusic(const Item &item);
// Imports audio files, local playlists or folders into the offline music library.
void importLocal(const std::vector<std::string> &paths);
// Removes a local track, album, artist or playlist from the offline local library.
void removeLocal(const Item &item);
// Re-scans all imported local folders.
void rescanLocal();
// Lets the user pick a Widevine device (.wvd); `then` says whether one was imported and saved.
void importWidevineDevice(std::function<void(bool)> then = {});
// Called by the system's picker with the file it chose, or an empty string when cancelled.
void pickedWidevine(const std::string &file);

// Says why something was not done, with a way to sign in where that is what it takes.
void showProblem(const std::string &title, const std::string &reason);

} // namespace music
