// The engine for the interface, written in Rust (Engine/src). What a callback gets lives until it returns.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct Music Music;

typedef enum {
    MusicKindTrack,
    MusicKindEpisode,
    MusicKindAlbum,
    MusicKindArtist,
    MusicKindPlaylist,
    MusicKindShow,
    MusicKindOther,
    MusicKindCategory,
    MusicKindDevice,
    MusicKindLine
} MusicKind;

typedef enum {
    MusicLookShelf,
    MusicLookTiles,
    MusicLookFeature,
    MusicLookSongs,
    MusicLookGrid,
    MusicLookCategories
} MusicLook;

typedef struct {
    // What opens or plays it.
    const char *address;
    const char *name;
    // Of a line of the lyrics, its translation, where there is one.
    const char *subtitle;
    const char *cover;
    // Of a song, the name of its album, and the addresses of its album and its artist. Of a line of the lyrics,
    // when each of its words is sung, if it is known: its start and its end, and its bytes, "100 350 5 350 …". A
    // line without a name is a rest.
    const char *detail;
    const char *albumAddress;
    const char *artistAddress;
    uint32_t kind;
    // 0xRRGGBB, of a category.
    uint32_t color;
    // Of a line of the lyrics, when it begins.
    uint64_t milliseconds;
    // Of a song, whether it can play. Of a device, whether it is the one that sounds. Of a playlist, whether
    // songs can be added to it.
    bool enabled;
    bool favorite;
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
    // The other device that sounds, if one does.
    const char *device;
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
    // Whether there is a library: somebody signed in to Spotify, or YouTube, whose library is only on this device.
    bool library;
    // Whether music comes from YouTube, without an account, and not from Spotify.
    bool youtube;
    // Whether this device can sound.
    bool plays;
    // How much of the update that is downloading is here, from 0 to 1.
    float update;
} MusicState;

// A song for the player of a phone. Without it the engine plays through Chromium.
typedef struct {
    int64_t song;
    // To follow the one that plays, and not now.
    bool next;
    bool play;
    uint64_t position;
    const char *url;
    const char *licenseUrl;
    // Names and values, one in each line.
    const char *licenseHeaders;
    // The HLS list that Apple's player opens.
    const char *playlist;
    const char *title;
    const char *artist;
    const char *album;
    const char *cover;
} MusicSong;

typedef struct {
    const char *dataDirectory;
    const char *deviceName;
    const char *language;
    const char *timeZone;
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
    // Null both where the engine plays by itself.
    void (*load)(void *context, const MusicSong *song);
    // 0 lets go of the song that follows, 1 plays, 2 pauses, 3 goes to a millisecond and 4 sets the volume,
    // in thousandths.
    void (*order)(void *context, int32_t what, int64_t number);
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
    MusicActionDevice,
    // With the cookies of Spotify's page, or without them in a window of the browser. Answers with who signed in.
    MusicActionSignIn,
    MusicActionSignOut,
    // Puts an album, a playlist, an artist or a podcast in the library, or with 0 takes it out.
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
    // Answers with a link for others to add songs to a playlist.
    MusicActionInvite,
    // The text is the version of this app. Answers with the later one, the address of its page and what it brings, the
    // first two in a line each, or with nothing when there is none. Not on a phone, whose store does it.
    MusicActionFindUpdate,
    // Puts the one that was found in the place of this app. Answers with what to open once this one closes.
    MusicActionUpdate,
    // The number is whether music comes from YouTube, and not from Spotify. What plays goes on.
    MusicActionYouTube
} MusicAction;

// Null when it cannot start, for the reason that `failed` gets.
Music *musicOpen(const MusicConfiguration *configuration, void (*failed)(void *context, const char *reason));
void musicClose(Music *music);
// The page at an address: home, new, browse, radio, library, library:albums, liked, recent, queue, devices, account,
// search:words, find:words in the library, lyrics:song, translated:song with what its lyrics mean, suggested:playlist, or one that an item has. Of canvas:song the
// detail is the file of the video that goes behind it, or nothing.
void musicPage(Music *music, uint64_t request, const char *address);
void musicPicture(Music *music, uint64_t request, const char *url);
// Plays a page that was read or not, from one of its songs, from the first one or in any order.
void musicPlay(Music *music, const char *address, const char *song, bool shuffled);
// With a request `done` tells how it went, and without one, 0, the state has the error.
void musicPerform(Music *music, uint64_t request, uint32_t action, double number, const char *text);
// What the player of a phone says of a song: 0 it waits, 1 it is ready and lasts `number`, 2 plays, 3 paused,
// 4 is at `number`, 5 followed the one before, 6 ended, 7 failed, 8 next and 9 previous were pressed.
void musicHeard(Music *music, int64_t song, int32_t what, int64_t number, const char *text);

#ifdef __cplusplus
}
#endif
