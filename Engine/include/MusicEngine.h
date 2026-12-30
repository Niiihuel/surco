// The engine for the interface, written in Rust (Engine/src). What a callback gets lives until it returns.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct Music Music;

// The file of the searches has these numbers.
typedef enum {
    MusicKindTrack = 0,
    MusicKindAlbum = 2,
    MusicKindArtist = 3,
    MusicKindPlaylist = 4,
    MusicKindOther = 6,
    MusicKindCategory = 7,
    MusicKindLine = 9
} MusicKind;

typedef enum {
    MusicLookShelf,
    MusicLookSongs,
    MusicLookGrid,
    MusicLookCategories,
    // Things of any kind, one in each row.
    MusicLookMixed,
    // Other searches: the name of each is its words.
    MusicLookQueries
} MusicLook;

typedef struct {
    // What opens or plays it.
    const char *address;
    const char *name;
    // Of a line of the lyrics, its translation, where there is one.
    const char *subtitle;
    const char *cover;
    // Of a song, the name of its album, and the addresses of its album and its artist. Of a line of the lyrics,
    // when each of its words is sung, if it is known: its start and its end, and its bytes, "100 350 5 350 …". The
    // syllables that go on with a word have a plus before them. A line without a name is a rest.
    const char *detail;
    const char *albumAddress;
    const char *artistAddress;
    uint32_t kind;
    // 0xRRGGBB, of a category.
    uint32_t color;
    // Of a line of the lyrics, when it begins.
    uint64_t milliseconds;
    // Of a song, whether it can play. Of a playlist, whether songs can be added to it.
    bool enabled;
    bool favorite;
    // Of a song or an album, whether it says what not everybody wants to hear.
    bool isExplicit;
    // A personal file can play this catalog song without a network.
    bool offline;
    // This song has an imported file outside the app's storage.
    bool externalFile;
} MusicItem;

typedef struct {
    const char *title;
    uint32_t look;
    const MusicItem *items;
    size_t count;
} MusicSection;

typedef struct {
    // Empty unless it failed.
    const char *error;
    const char *title;
    const char *subtitle;
    const char *detail;
    // What the owner of a playlist says of it. Of lyrics, "translatable" if they are in another language than one's own
    // and came without a translation.
    const char *description;
    const char *cover;
    const MusicSection *sections;
    size_t count;
    // Whether what it is about is in the library.
    bool saved;
} MusicPage;

typedef struct {
    // Empty while nothing plays.
    const char *address;
    const char *title;
    const char *artist;
    const char *cover;
    const char *error;
    uint64_t position;
    uint64_t duration;
    // Changes with what follows.
    uint64_t queue;
    // Of its album and its artist, where they are known.
    const char *album;
    const char *albumAddress;
    const char *artistAddress;
    float volume;
    bool playing;
    bool buffering;
    bool shuffle;
    bool repeat;
    // Whether similar songs follow the last one.
    bool autoplay;
    bool favorite;
    // Whether there is a library: somebody signed in.
    bool library;
    // How much of the update that is downloading is here, from 0 to 1.
    float update;
    // The picture of whoever signed in. Empty without one.
    const char *avatar;
    // Where the music comes from: "Deezer" or "Spotify".
    const char *service;
    // Changes with what the page downloads has.
    uint64_t downloads;
    // The current service and account allow new downloads on this device.
    bool canDownload;
    // The reported stream format or "Local File". Empty until known.
    const char *format;
    // What was chosen for this service, a MusicQuality.
    uint32_t quality;
} MusicState;

// The most to ask for. What the account or the song does not have goes down to the next one.
typedef enum {
    // 128 kbit/s.
    MusicQualityStandard,
    // 320 kbit/s with Deezer, 256 with Spotify.
    MusicQualityHigh,
    // FLAC, only with Deezer.
    MusicQualityLossless
} MusicQuality;

// A page for the web view of a phone, that nobody sees and where the songs play: as a computer gets it, with nothing that
// an old one left, and with this script in it before its own code.
typedef struct {
    int64_t page;
    const char *address;
    // It says how it goes to a function of the page, `surcoTell`, in one text, which goes to `musicSaid`.
    const char *script;
    // For the cookie `arl` of .deezer.com. Empty when nobody signed in, and for the page of Spotify.
    const char *login;
} MusicSite;

typedef struct {
    const char *dataDirectory;
    const char *language;
    // The language to translate lyrics to, such as "es".
    const char *translation;
    // Goes with every callback. They come from any thread.
    void *context;
    void (*page)(void *context, uint64_t request, const MusicPage *page);
    // Without bytes when it failed.
    void (*picture)(void *context, uint64_t request, const uint8_t *bytes, size_t length);
    // An action with a request ended. The error is empty unless it failed, and the answer is what it made.
    void (*done)(void *context, uint64_t request, const char *error, const char *answer);
    void (*state)(void *context, const MusicState *state);
    // Null both where the engine plays by itself, in Chromium. Without a site it closes the one that is open and
    // empties what it kept.
    void (*open)(void *context, const MusicSite *site);
    // Runs some code in the page.
    void (*run)(void *context, const char *code);
} MusicConfiguration;

typedef enum {
    MusicActionToggle,
    MusicActionNext,
    MusicActionPrevious,
    // To a millisecond.
    MusicActionSeek,
    // From 0 to 1.
    MusicActionVolume,
    MusicActionShuffle,
    MusicActionRepeat,
    // The number is whether it is one.
    MusicActionFavorite,
    // To a place of what follows.
    MusicActionSkipTo,
    MusicActionPlayNext,
    MusicActionEnqueue,
    // With the cookies of the service, as `name=value; name=value`, of which Deezer's is `arl` and Spotify's are `sp_dc`,
    // `sp_key` and `sp_t`, or without a text in a window of the browser. Answers with who signed in.
    MusicActionSignIn,
    MusicActionSignOut,
    // Puts an album, a playlist or an artist in the library, or with 0 takes it out.
    MusicActionSave,
    // The text is the playlist and the song, or something with songs, each in a line. Answers with how many.
    MusicActionAddToPlaylist,
    // From the place that the number says to the one that the text does.
    MusicActionMoveUpcoming,
    MusicActionRemoveUpcoming,
    MusicActionClearUpcoming,
    MusicActionAutoplay,
    // Closes the window of the browser.
    MusicActionCancelSignIn,
    // The number is whether anybody can find it, and the text its name and its description, each in a line. Answers
    // with its address.
    MusicActionCreatePlaylist,
    // The text is its address, its name and its description, each in a line.
    MusicActionEditPlaylist,
    MusicActionDeletePlaylist,
    // The text is the playlist and the song, each in a line.
    MusicActionRemoveFromPlaylist,
    // The text is the version of this app. Answers with the later one, the address of its page and what it brings, the
    // first two in a line each, or with nothing when there is none. Not on an iPhone, whose store does it.
    MusicActionFindUpdate,
    // Puts the one that was found in the place of this app. Answers with what to open once this one closes, which on
    // Android is what the system installs.
    MusicActionUpdate,
    // Only with Deezer: puts artists in the library, and has what it recommends begin with them. The text has the address
    // of each in a line.
    MusicActionChooseArtists,
    // Only with Deezer: the text is the file of the picture, a JPEG or a PNG, which it keeps as the one of the account.
    MusicActionSetAvatar,
    // Opens what plays before there is a song. It takes a television longer than a song, and stays in its
    // memory from then on.
    MusicActionPrepare,
    // Has the music come from the service with the name of the text. What plays stops, and each one keeps its account.
    MusicActionSetService,
    // The text has audio files, M3U/M3U8 playlists or folders, one path per line. Answers with the new song count.
    MusicActionImportLocal,
    // The text is a local track, album, artist or playlist. Removing a playlist leaves its audio files in place.
    MusicActionRemoveLocal,
    // Re-scans all imported local folders and answers with how many local songs are indexed.
    MusicActionRescanLocal,
    // With 1 keeps a song, album, playlist or the liked songs and returns the count.
    // With 2 only keeps links to matching imported files, without using the network. With 0 removes or
    // cancels one track URI. Only "downloads" removes all for the active service. What lands on the
    // disk is the audio as the service itself keeps it, opened while it arrives, with its tags written
    // in. It plays without the service, without an account and without a network.
    MusicActionDownload,
    // The number is a MusicQuality, for the service that is chosen. It counts from the next song and the next download.
    MusicActionSetQuality,
    // The text is the address and title of an open page or song, separated by a newline.
    // Uses imported files only. Replies with local address, saved count and total, one per line.
    MusicActionSaveLocalMusic,
    // The text is a file of a picture, which it gives back upright as a JPEG of its own, or that and the x, y and side
    // of a square of it in pixels, each in a line, which it gives back 1000 wide. Answers with the file it wrote.
    MusicActionPreparePicture,
    // Only with Deezer: the text is the address of a playlist and the file of its picture, each in a line.
    MusicActionSetPlaylistPicture,
    // The text is a Widevine device (.wvd) file. Keeps a validated copy in the app's data for downloads.
    MusicActionSetWidevineDevice
} MusicAction;

#ifdef __ANDROID__
// Must be called once before `musicOpen` so offline local audio can access Android's AAudio service.
void musicAndroidContext(void *vm, void *context);
#endif

// Null when it cannot start, for the reason that `failed` gets.
Music *musicOpen(const MusicConfiguration *configuration, void (*failed)(void *context, const char *reason));
void musicClose(Music *music);
// The page at an address: home, new, browse, radio, library, library:albums, liked, recent, queue, account,
// accounts, which has every service, enabled where somebody is in, with their name and their picture,
// local, local:playlists, local:playlist:id, downloads, whose songs that are here play on their own,
// search:words, which begins with what else those could be and with the best of what they find, find:words in the library, lyrics:song, translated:song with what its lyrics mean, suggested:playlist, or
// one that an item has. Only with Deezer, for whoever signed in to choose from: artists, with their genres last, artists:genre, and
// similar:artist,artist… with those like the first one but the others, by the numbers of their addresses. Of
// canvas:song the detail is the file of the video that goes behind it, or nothing, and of canvas:artist that of one of
// their songs.
void musicPage(Music *music, uint64_t request, const char *address);
void musicPicture(Music *music, uint64_t request, const char *url);
// Plays a page that was read or not, from one of its songs, from the first one or in any order.
void musicPlay(Music *music, const char *address, const char *song, bool shuffled);
// With a request `done` tells how it went, and without one, 0, the state has the error.
void musicPerform(Music *music, uint64_t request, uint32_t action, double number, const char *text);
// What the script says in the page with this number, or null when that is gone.
void musicSaid(Music *music, int64_t page, const char *text);
// How far a song on its way is, from 0 to 1. Negative when it is not downloading.
float musicDownloadProgress(Music *music, const char *uri);
// Writes the service's interactive web login URL (with PKCE for Tidal) into `url` if `url_size` > 0.
void musicLoginUrl(Music *music, char *url, size_t url_size);

#ifdef __cplusplus
}
#endif
