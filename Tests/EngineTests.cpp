#include "Actions.h"
#include "Crop.h"
#include "Engine.h"
#include "News.h"
#include "Words.h"
#include <algorithm>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <utility>
#include <vector>

// With the demo's engine: what is done shows at once, and goes back if it was not done.
int testEngine() {
    std::vector<std::function<void()>> works;
    const auto finish = [&] {
        while (!works.empty()) {
            const auto now = std::exchange(works, {});
            std::ranges::for_each(now, [](const auto &work) { work(); });
        }
    };
    auto &engine = music::Engine::shared();
    music::Engine::Options options;
    options.dispatch = [&](std::function<void()> work) { works.push_back(std::move(work)); };
    const auto data = std::filesystem::temp_directory_path() / "surco-tests";
    std::filesystem::remove_all(data);
    options.dataDirectory = data.string();
    int failures = 0;
    const auto check = [&](bool right, const char *what) {
        if (!right) {
            std::puts(what);
            ++failures;
        }
    };
    music::Crop crop{3000, 1500};
    crop.moveTo(0, 0);
    check(crop.side() == 1500 && crop.x == 750 && crop.y == 750, "a crop leaves its picture");
    crop.zoomTo(100);
    crop.moveTo(9000, 9000);
    check(crop.side() == 300 && crop.x == 2850 && crop.y == 1350, "a closer crop leaves its picture");
    check(engine.start(options).empty(), "the engine does not start");
    finish();

    std::string failure;
    std::string made;
    const music::Engine::Done done = [&](const std::string &error, const std::string &answer) {
        failure = error;
        made = answer;
    };
    const auto song = [](const char *address) {
        music::Item item;
        item.address = address;
        item.kind = MusicKindTrack;
        return item;
    };
    engine.setFavorite(song("demo:track:1"), true, done);
    check(engine.isFavorite(song("demo:track:1")), "a favorite does not show at once");
    finish();
    check(failure.empty() && engine.isFavorite(song("demo:track:1")), "a favorite does not stay");
    engine.setFavorite(song("demo:track:10"), true, done);
    finish();
    check(!failure.empty() && !engine.isFavorite(song("demo:track:10")), "a favorite that failed stays");

    music::Page page;
    const auto read = [&](const std::string &address) {
        engine.page(address, [&](music::Page next) { page = std::move(next); });
        finish();
    };
    engine.perform(MusicActionCreatePlaylist, 1, "Road Trip\nFor the car", done);
    finish();
    const auto playlist = made;
    read("library:playlists");
    engine.setPlaylists(page.sections.at(0).items);
    check(!playlist.empty() && engine.isOwn(playlist), "a new playlist is not one's own");
    check(!engine.isOwn("deezer:playlist:2"), "the playlist of another is one's own");
    engine.perform(MusicActionAddToPlaylist, 0, playlist + "\ndemo:track:3", done);
    finish();
    read(playlist);
    check(
        made == "1" && page.description == "For the car" && page.sections.size() == 1 &&
            page.sections[0].items[0].address == "demo:track:3",
        "a song was not added to the playlist"
    );
    engine.perform(MusicActionDeletePlaylist, 0, playlist, done);
    engine.changed(playlist, true);
    finish();
    read("library:playlists");
    engine.setPlaylists(page.sections.at(0).items);
    check(engine.change().gone && !engine.isOwn(playlist), "a playlist that was deleted is still there");
    const auto links = [](const char *address, const char *link) { return music::linkOf(address) == link; };
    check(
        links("deezer:track:1", "https://www.deezer.com/track/1") && links("deezer:mix:daily-1", "") &&
            links("spotify:album:1", "https://open.spotify.com/album/1") &&
            links("radio:deezer:track:1", "") && links("liked", "") && links("local:track:abc", ""),
        "a link does not go where its address says"
    );
    check(music::isLocal("local:track:abc") && !music::isLocal("deezer:track:1"), "local address check failed");
    check(!music::canAddToPlaylist(song("local:track:abc")), "local song should not be addable to Deezer playlist");
    auto external = song("local:track:abc");
    external.externalFile = true;
    check(music::canSaveLocalMusic(external), "an external song cannot be copied to this device");
    external.externalFile = false;
    check(!music::canSaveLocalMusic(external), "a private copy is offered for copying again");
    music::Item collection;
    collection.kind = MusicKindPlaylist;
    collection.address = "spotify:playlist:b";
    check(!music::canSaveLocalMusic(collection), "an unmatched playlist can be saved as local music");
    collection.hasLocalSongs = true;
    for (const auto *address : {"spotify:playlist:b", "deezer:album:42", "liked"}) {
        collection.address = address;
        check(music::canSaveLocalMusic(collection), "a collection with matching files cannot be saved");
    }
    collection.address = "deezer:flow:daily";
    check(!music::canSaveLocalMusic(collection), "a radio was offered as a local playlist");
    for (const auto *address : {"local:playlist:abc", "local:album:abc"}) {
        collection.address = address;
        collection.externalFile = true;
        check(music::canSaveLocalMusic(collection), "a collection on an external drive cannot be copied");
        collection.externalFile = false;
        check(!music::canSaveLocalMusic(collection), "a private collection was offered for copying again");
    }
    engine.perform(MusicActionImportLocal, 0, "/music/a.flac\n/music/b.mp3", done);
    finish();
    check(failure.empty() && made == "2", "local import did not report count");
    engine.perform(MusicActionRescanLocal, 0, "", done);
    finish();
    check(failure.empty() && made == "4", "local rescan did not report count");
    engine.rememberSearch(song("deezer:track:1"));
    std::ofstream(data / "searches.txt", std::ios::app) << "0\tspotify:track:a\tA\n4\tdeezer:playlist:2\tB\n0\tother:track:a\tC\n0\tlocal:track:1\tD\n";
    auto settings = engine.settings();
    check(settings.autoplay && settings.checksForUpdates && settings.tellsAlbums && settings.showsVideos, "the settings do not begin on");
    check(!settings.welcomed, "the first screens do not show the first time");
    settings.appearance = morphglass::UserInterfaceStyle::Dark;
    settings.checksForUpdates = false;
    settings.tellsAlbums = false;
    settings.showsVideos = false;
    settings.translatesLyrics = true;
    settings.welcomed = true;
    engine.setSettings(settings);
    engine.perform(MusicActionAutoplay, 0);
    engine.stop();
    check(engine.start(options).empty(), "the engine does not start again");
    finish();
    check(
        engine.settings().appearance == morphglass::UserInterfaceStyle::Dark && !engine.settings().checksForUpdates && engine.settings().translatesLyrics &&
            engine.settings().welcomed && !engine.settings().tellsAlbums && !engine.settings().showsVideos &&
            !engine.settings().autoplay && !engine.state().autoplay,
        "the settings are not kept"
    );
    check(
        engine.searches().size() == 3 && engine.searches()[0].address == "deezer:track:1" &&
            engine.searches()[1].name == "B" && engine.searches()[2].address == "local:track:1",
        "the searches are not kept, or those of the other service show"
    );
    engine.setFavorite(song("demo:track:1"), true);
    finish();
    engine.perform(MusicActionSetService, 0, "Spotify");
    finish();
    check(
        engine.state().isSpotify() && !engine.isFavorite(song("demo:track:1")) && engine.searches().size() == 2 &&
            engine.searches()[0].address == "spotify:track:a" && music::isLocal(engine.searches()[1].address) && engine.named("Sign In to Deezer") == "Sign In to Spotify",
        "the other service is not there, or has something of the first"
    );
    check(
        music::canDownload(song("spotify:track:a")) && !music::canDownload(song("local:track:1")) && !music::canDownload(song("deezer:track:1")),
        "a song that cannot be downloaded is offered to, or one that can is not"
    );
    engine.perform(MusicActionSetService, 0, "Apple Music");
    finish();
    read("accounts");
    check(
        page.sections.at(0).items.size() == 5 && page.sections[0].items[0].enabled &&
            page.sections[0].items[0].subtitle == "Mira Vale" && !page.sections[0].items[2].enabled &&
            !engine.state().library,
        "the accounts are not those of each service"
    );
    check(
        engine.named("Your library, your playlists and full songs need a Deezer account.").find("an Apple Music") !=
                std::string::npos &&
            music::linkOf("apple-music:track:1") == "https://music.apple.com/song/1" &&
            music::linkOf("apple-music:playlist:p.abc").empty(),
        "Apple Music texts or links"
    );
    engine.forgetSearches();
    engine.perform(MusicActionSetService, 0, "Deezer");
    finish();
    check(
        music::canDownload(song("deezer:track:1")) && !music::canDownload(song("spotify:track:1")) &&
            !music::canDownload(song("local:track:1")) && !music::canDownload(song("deezer:track:-1")),
        "only a song of the selected service should be downloadable"
    );
    auto list = song("deezer:playlist:1");
    list.kind = MusicKindPlaylist;
    check(music::canDownload(list), "a Deezer playlist cannot be downloaded");
    list.address = "deezer:playlist:";
    check(!music::canDownload(list), "a playlist without an id is offered for download");
    auto unavailable = song("deezer:track:1");
    unavailable.enabled = false;
    check(!music::canDownload(unavailable), "an unavailable song is offered for download");
    list.address = "liked";
    check(music::canDownload(list), "the liked songs cannot be downloaded");
    list.address = "deezer:flow:default";
    check(!music::canDownload(list), "a changing radio was offered for download");
    list.address = "deezer:album:1";
    list.kind = MusicKindAlbum;
    check(music::canDownload(list), "a Deezer album cannot be downloaded");
    check(engine.searches().size() == 2, "the searches of one service go with those of the other");
    engine.perform(MusicActionSignOut);
    finish();
    check(!music::canDownload(list) && !music::canDownload(song("deezer:track:1")), "a signed out user can download songs");
    auto matched = song("deezer:track:1");
    matched.offline = true;
    check(!music::canDownload(matched), "a local match bypassed sign-in or was offered as an offline download");
    music::State playing;
    playing.address = "local:track:abc";
    playing.artist = "Mira";
    playing.format = "Local File";
    check(playing.song().offline && playing.byline() == "Mira · Local File", "a local library file is not marked local");
    check(playing.streamFormat().empty(), "a file of the user has the quality of a service");
    playing.address = "deezer:track:1";
    playing.format = "";
    check(!playing.song().offline && playing.byline() == "Mira" && playing.streamFormat().empty(), "a catalog song played locally was labeled as an imported file");
    playing.format = "FLAC";
    check(!playing.song().offline && playing.byline() == "Mira" && playing.streamFormat() == "FLAC", "the quality that came does not show apart");
    engine.perform(MusicActionSetQuality, MusicQualityLossless);
    finish();
    const bool kept = engine.state().quality == MusicQualityLossless;
    engine.perform(MusicActionSetService, 0, "Spotify");
    finish();
    check(kept && engine.state().quality == MusicQualityHigh, "the services do not have a quality each");
    engine.perform(MusicActionSetService, 0, "Deezer");
    finish();
    check(
        music::tellsVersion("0.0.2") && !music::tellsVersion("0.0.2") && music::tellsVersion("0.0.3"),
        "a version is told again, or the next one is not"
    );
    engine.stop();
    std::filesystem::remove_all(data);
    // The words of the app, and those of the engine that count something.
    music::setLanguage("es-AR");
    check(std::string(music::tr("Save Local Playlist")) == "Guardar playlist local" &&
              std::string(music::tr("Copy to This Device")) == "Copiar en este dispositivo",
          "the offline actions are not in Spanish");
    check(music::tr(std::string("Home")) == "Inicio" && music::tr(std::string("1,234 songs")) == "1.234 canciones" &&
              music::tr(std::string("12 Monkeys")) == "12 Monkeys" &&
              music::tr(std::string("Spotify did not play it")) == "Spotify no la reprodujo" &&
              music::tr(std::string("Spotify, live")) == "Spotify, live" && music::radioOf("Ana") == "Radio de Ana",
          "the words are not in Spanish");
    music::setLanguage("en-US");
    check(music::tr(std::string("1,234 songs")) == "1,234 songs" && std::string(music::catalogLanguage()) == "en",
          "the words are not in English");
    return failures;
}
