#import <AVFoundation/AVFoundation.h>
#import <MediaPlayer/MediaPlayer.h>

#import "Phone.h"
#include "Engine.h"

// What it says of a song. The numbers are those of musicHeard.
enum { BUFFERING, READY, PLAYING, PAUSED, POSITION, ADVANCED, ENDED, FAILED, NEXT, PREVIOUS };

/// The certificate songs are asked with, which Spotify gives to anyone.
static NSString *const CERTIFICATE = @"https://spclient.wg.spotify.com/fairplay-license/v1/application-certificate";
/// The address of a song's list, which only this file can open.
static NSString *const SCHEME = @"music-song";

@interface Song : NSObject
@property(nonatomic) int64_t number;
@property(nonatomic) int64_t position;
/// Only the engine that makes everything up gives one, in place of a list.
@property(nonatomic) NSURL *file;
@property(nonatomic) NSData *playlist;
@property(nonatomic) NSURL *license;
@property(nonatomic) NSDictionary<NSString *, NSString *> *headers;
@property(nonatomic) NSString *name, *artist, *album;
@property(nonatomic) NSURL *cover;
@property(nonatomic) UIImage *picture;
@property(nonatomic) MPMediaItemArtwork *artwork;
/// What moves on the lock screen, from iOS 26, and the file it is in.
@property(nonatomic) id animated;
@property(nonatomic) NSURL *film;
@property(nonatomic) AVPlayerItem *item;
/// It was told that it can play.
@property(nonatomic) BOOL ready;
@property(nonatomic) BOOL over;
@end

@implementation Song

- (void)dealloc {
    if (_film) [NSFileManager.defaultManager removeItemAtURL:_film error:nil];
}

@end

/// The player: Apple's, with FairPlay, and what the lock screen and the Dynamic Island read. It plays one
/// song and has at most the next one ready. All of it is for the main thread.
@interface Sound : NSObject <AVContentKeySessionDelegate, AVAssetResourceLoaderDelegate>
@end

@implementation Sound {
    AVQueuePlayer *_player;
    AVContentKeySession *_keys;
    NSData *_certificate;
    Song *_song, *_next;
    float _volume;
    /// The listener wants it to sound, whatever the system does to it meanwhile.
    BOOL _wanted;
    /// Something else took the sound while it did.
    BOOL _interrupted;
    id _clock;
    /// The sound of the phone is turned on here, which can take a while.
    dispatch_queue_t _session;
    UIBackgroundTaskIdentifier _hold;
}

+ (Sound *)only {
    static Sound *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [Sound new]; });
    return only;
}

- (instancetype)init {
    self = [super init];
    _volume = 1;
    _session = dispatch_queue_create("io.github.niiihuel.music.session", DISPATCH_QUEUE_SERIAL);
    _hold = UIBackgroundTaskInvalid;
    [self open];
    [self buttons];
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    AVAudioSession *session = AVAudioSession.sharedInstance;
    [center addObserver:self selector:@selector(ended:) name:AVPlayerItemDidPlayToEndTimeNotification object:nil];
    [center addObserver:self selector:@selector(broken:) name:AVPlayerItemFailedToPlayToEndTimeNotification object:nil];
    [center addObserver:self selector:@selector(interrupted:) name:AVAudioSessionInterruptionNotification object:session];
    [center addObserver:self selector:@selector(route:) name:AVAudioSessionRouteChangeNotification object:session];
    [center addObserver:self selector:@selector(reset) name:AVAudioSessionMediaServicesWereResetNotification object:session];
    return self;
}

- (void)open {
    NSError *error = nil;
    if (![AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback mode:AVAudioSessionModeDefault routeSharingPolicy:AVAudioSessionRouteSharingPolicyLongFormAudio options:0 error:&error]) {
        NSLog(@"sound: %@", error);
    }
#if !TARGET_OS_SIMULATOR
    // The simulator has no FairPlay, and ends the app that asks for it.
    _keys = [AVContentKeySession contentKeySessionWithKeySystem:AVContentKeySystemFairPlayStreaming];
#endif
    [_keys setDelegate:self queue:dispatch_get_main_queue()];
    _player = [AVQueuePlayer new];
    _player.volume = _volume;
    [_player addObserver:self forKeyPath:@"timeControlStatus" options:0 context:NULL];
    __weak Sound *me = self;
    _clock = [_player addPeriodicTimeObserverForInterval:CMTimeMake(1, 2) queue:dispatch_get_main_queue() usingBlock:^(CMTime time) { [me tick]; }];
}

// The song after this one has to come with the screen off, when nothing sounds and iOS would stop the app.

- (void)hold {
    if (_hold != UIBackgroundTaskInvalid) return;
    __weak Sound *me = self;
    _hold = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"next song" expirationHandler:^{ [me letGo]; }];
}

- (void)letGo {
    if (_hold == UIBackgroundTaskInvalid) return;
    [UIApplication.sharedApplication endBackgroundTask:_hold];
    _hold = UIBackgroundTaskInvalid;
}

// What the app asks.

- (void)load:(Song *)song next:(BOOL)next play:(BOOL)play {
    // Without a song there is nothing to follow.
    if (next && (!_song.item || _song.over)) return;
    NSURL *address = [NSURL URLWithString:[NSString stringWithFormat:@"%@://%lld/song.m3u8", SCHEME, song.number]];
    AVURLAsset *asset = [AVURLAsset URLAssetWithURL:song.playlist.length > 0 ? address : song.file options:nil];
    song.item = [AVPlayerItem playerItemWithAsset:asset];
    if (next) {
        [self dropNext];
        _next = song;
    } else {
        [self dropNext];
        [self unwatch:_song];
        _song = song;
        [_player pause];
        [_player removeAllItems];
    }
    [asset.resourceLoader setDelegate:self queue:dispatch_get_main_queue()];
    [_keys addContentKeyRecipient:asset];
    [song.item addObserver:self forKeyPath:@"status" options:0 context:NULL];
    [self picture:song];
    if (next) {
        [_player insertItem:song.item afterItem:nil];
        return;
    }
    [self hold];
    [_player insertItem:song.item afterItem:nil];
    _wanted = NO;
    if (play) [self play];
    [self show];
}

- (void)unwatch:(Song *)song {
    if (!song.item) return;
    [song.item removeObserver:self forKeyPath:@"status"];
    [_keys removeContentKeyRecipient:(AVURLAsset *)song.item.asset];
    song.item = nil;
}

- (void)dropNext {
    if (!_next) return;
    [_player removeItem:_next.item];
    [self unwatch:_next];
    _next = nil;
}

- (void)play {
    _interrupted = NO;
    _wanted = YES;
    dispatch_async(_session, ^{
        NSError *error = nil;
        if (![AVAudioSession.sharedInstance setActive:YES error:&error]) NSLog(@"sound: %@", error);
        dispatch_async(dispatch_get_main_queue(), ^{ [self start]; });
    });
}

- (void)start {
    // One that starts further on waits until it can go there, or its first second would be heard.
    if (_wanted && (_song.ready || _song.position == 0)) [_player play];
}

- (void)pause {
    _interrupted = NO;
    _wanted = NO;
    [_player pause];
    // One that was still loading does not change its state.
    if (_song.ready) [self say:PAUSED number:0];
    [self show];
}

- (void)seek:(int64_t)position {
    [self say:POSITION number:position];
    // The player throws when it is told before that.
    if (!_song.ready) {
        _song.position = position;
        return;
    }
    __weak Sound *me = self;
    [_player seekToTime:CMTimeMake(position, 1000) toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero completionHandler:^(BOOL finished) {
        dispatch_async(dispatch_get_main_queue(), ^{ [me show]; });
    }];
}

- (void)order:(int32_t)what number:(int64_t)number {
    switch (what) {
        case 0: [self dropNext]; break;
        case 1: [self play]; break;
        case 2: [self pause]; break;
        case 3: [self seek:number]; break;
        case 4:
            _volume = (float)number / 1000;
            _player.volume = _volume;
            break;
        default: break;
    }
}

// What the player tells.

- (void)say:(int32_t)what number:(int64_t)number {
    if (_song) music::Engine::shared().heard(_song.number, what, number, "");
}

- (void)fail:(Song *)song error:(NSError *)error {
    NSLog(@"sound: %@", error);
    // The one that follows is loaded again when its turn comes.
    if (song == _next) {
        [self dropNext];
        return;
    }
    if (song != _song || !song) return;
    [self letGo];
    music::Engine::shared().heard(song.number, FAILED, 0, (error.localizedDescription ?: @"the phone cannot play this").UTF8String);
}

static int64_t millis(CMTime time) {
    return CMTIME_IS_NUMERIC(time) ? (int64_t)(CMTimeGetSeconds(time) * 1000) : 0;
}

- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)object change:(NSDictionary *)change context:(void *)context {
    // It can come from a thread of the player.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (object == self->_player) [self moved];
        else [self loaded:object];
    });
}

- (void)loaded:(AVPlayerItem *)item {
    Song *song = item == _song.item ? _song : item == _next.item ? _next : nil;
    if (!song) return;
    if (item.status == AVPlayerItemStatusFailed) {
        [self fail:song error:item.error];
    } else if (item.status == AVPlayerItemStatusReadyToPlay && song == _song && !song.ready) {
        song.ready = YES;
        [self say:READY number:millis(item.duration)];
        if (song.position > 0) {
            [self seek:song.position];
            if (_wanted) [_player play];
        }
        [self moved];
    }
}

- (void)moved {
    if (!_song || _song.over) return;
    switch (_player.timeControlStatus) {
        case AVPlayerTimeControlStatusPlaying:
            [self letGo];
            [self say:PLAYING number:0];
            break;
        case AVPlayerTimeControlStatusWaitingToPlayAtSpecifiedRate:
            [self say:BUFFERING number:0];
            break;
        case AVPlayerTimeControlStatusPaused:
            if (_song.ready) [self say:PAUSED number:0];
            break;
    }
    [self show];
}

- (void)tick {
    if (_player.timeControlStatus != AVPlayerTimeControlStatusPlaying || _player.currentItem != _song.item) return;
    [self say:POSITION number:millis(_player.currentTime)];
}

- (void)ended:(NSNotification *)note {
    dispatch_async(dispatch_get_main_queue(), ^{
        Song *song = self->_song;
        if (!song.item || note.object != song.item) return;
        [self hold];
        song.over = YES;
        Song *next = self->_next;
        if (!next) {
            [self say:ENDED number:0];
            return;
        }
        // The player went on to it by itself.
        self->_next = nil;
        [self unwatch:song];
        self->_song = next;
        [self say:ADVANCED number:0];
        [self loaded:next.item];
        [self moved];
    });
}

- (void)broken:(NSNotification *)note {
    NSError *error = note.userInfo[AVPlayerItemFailedToPlayToEndTimeErrorKey];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (self->_song.item && note.object == self->_song.item) [self fail:self->_song error:error];
    });
}

- (void)interrupted:(NSNotification *)note {
    AVAudioSessionInterruptionType type = (AVAudioSessionInterruptionType)[note.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue];
    AVAudioSessionInterruptionOptions options = [note.userInfo[AVAudioSessionInterruptionOptionKey] unsignedIntegerValue];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (type == AVAudioSessionInterruptionTypeBegan) {
            self->_interrupted = self->_wanted;
        } else if (self->_interrupted && (options & AVAudioSessionInterruptionOptionShouldResume)) {
            [self play];
        }
    });
}

/// The headphones went away: the music does not go on aloud.
- (void)route:(NSNotification *)note {
    AVAudioSessionRouteChangeReason reason = (AVAudioSessionRouteChangeReason)[note.userInfo[AVAudioSessionRouteChangeReasonKey] unsignedIntegerValue];
    if (reason == AVAudioSessionRouteChangeReasonOldDeviceUnavailable) dispatch_async(dispatch_get_main_queue(), ^{ [self pause]; });
}

/// iOS threw away everything that sounds: the song is asked for again when the listener plays it.
- (void)reset {
    dispatch_async(dispatch_get_main_queue(), ^{
        Song *song = self->_song;
        [self->_player removeTimeObserver:self->_clock];
        [self->_player removeObserver:self forKeyPath:@"timeControlStatus"];
        [self dropNext];
        [self unwatch:song];
        [self open];
        [self fail:song error:nil];
    });
}

// The keys.

- (BOOL)resourceLoader:(AVAssetResourceLoader *)loader shouldWaitForLoadingOfRequestedResource:(AVAssetResourceLoadingRequest *)request {
    NSURL *address = request.request.URL;
    if (![address.scheme isEqualToString:SCHEME]) return NO;
    int64_t number = address.host.longLongValue;
    Song *song = _song.number == number ? _song : _next.number == number ? _next : nil;
    if (!song) return NO;
    request.contentInformationRequest.contentType = @"public.m3u-playlist";
    request.contentInformationRequest.contentLength = (long long)song.playlist.length;
    AVAssetResourceLoadingDataRequest *wanted = request.dataRequest;
    if (wanted) {
        NSUInteger from = MIN((NSUInteger)wanted.requestedOffset, song.playlist.length);
        NSUInteger most = song.playlist.length - from;
        NSUInteger length = wanted.requestsAllDataToEndOfResource ? most : MIN((NSUInteger)wanted.requestedLength, most);
        [wanted respondWithData:[song.playlist subdataWithRange:NSMakeRange(from, length)]];
    }
    [request finishLoading];
    return YES;
}

- (void)contentKeySession:(AVContentKeySession *)session didProvideContentKeyRequest:(AVContentKeyRequest *)request {
    [self unlock:request];
}

- (void)contentKeySession:(AVContentKeySession *)session didProvideRenewingContentKeyRequest:(AVContentKeyRequest *)request {
    [self unlock:request];
}

- (void)contentKeySession:(AVContentKeySession *)session contentKeyRequest:(AVContentKeyRequest *)request didFailWithError:(NSError *)error {
    NSLog(@"key: %@", error);
}

- (void)unlock:(AVContentKeyRequest *)request {
    // The key goes by the audio's file: its hexadecimal name in UTF-8. Spotify answers 500 to UTF-16, which is
    // what its page gives Safari, that turns it into this.
    NSString *name = [request.identifier isKindOfClass:NSString.class] ? request.identifier : [request.identifier absoluteString];
    NSData *file = [[name stringByReplacingOccurrencesOfString:@"skd://" withString:@""] dataUsingEncoding:NSUTF8StringEncoding];
    Song *song = [self songOf:name];
    if (!file || !song) {
        [request processContentKeyResponseError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCancelled userInfo:nil]];
        return;
    }
    [self certificate:^(NSData *certificate, NSError *error) {
        if (!certificate) {
            [request processContentKeyResponseError:error];
            return;
        }
        [request makeStreamingContentKeyRequestDataForApp:certificate contentIdentifier:file options:nil completionHandler:^(NSData *asked, NSError *error) {
            if (!asked) {
                [request processContentKeyResponseError:error];
                return;
            }
            NSMutableURLRequest *license = [NSMutableURLRequest requestWithURL:song.license];
            license.HTTPMethod = @"POST";
            license.HTTPBody = asked;
            license.allHTTPHeaderFields = song.headers;
            [license setValue:@"application/octet-stream" forHTTPHeaderField:@"content-type"];
            [self fetch:license done:^(NSData *key, NSError *error) {
                if (key) [request processContentKeyResponse:[AVContentKeyResponse contentKeyResponseWithFairPlayStreamingKeyResponseData:key]];
                else [request processContentKeyResponseError:error];
            }];
        }];
    }];
}

- (Song *)songOf:(NSString *)name {
    for (Song *song in @[ _next ?: [Song new], _song ?: [Song new] ]) {
        if (song.playlist && [song.playlist rangeOfData:[name dataUsingEncoding:NSUTF8StringEncoding] options:0 range:NSMakeRange(0, song.playlist.length)].location != NSNotFound) return song;
    }
    return nil;
}

- (void)certificate:(void (^)(NSData *, NSError *))done {
    if (_certificate) {
        done(_certificate, nil);
        return;
    }
    [self fetch:[NSURLRequest requestWithURL:[NSURL URLWithString:CERTIFICATE]] done:^(NSData *certificate, NSError *error) {
        self->_certificate = certificate;
        done(certificate, error);
    }];
}

/// The answer, or why there is none, on the main thread.
- (void)fetch:(NSURLRequest *)request done:(void (^)(NSData *, NSError *))done {
    [[NSURLSession.sharedSession dataTaskWithRequest:request completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
        NSInteger status = [response isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse *)response).statusCode : 0;
        if (!error && (status != 200 || data.length == 0)) {
            NSString *why = [NSString stringWithFormat:@"Spotify answered %ld", (long)status];
            error = [NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorBadServerResponse userInfo:@{NSLocalizedDescriptionKey: why}];
        }
        dispatch_async(dispatch_get_main_queue(), ^{ done(error ? nil : data, error); });
    }] resume];
}

// The lock screen, the Dynamic Island, the car and the headphones.

- (void)buttons {
    MPRemoteCommandCenter *center = MPRemoteCommandCenter.sharedCommandCenter;
    __weak Sound *me = self;
    MPRemoteCommandHandlerStatus (^on)(dispatch_block_t) = ^MPRemoteCommandHandlerStatus(dispatch_block_t work) {
        dispatch_async(dispatch_get_main_queue(), work);
        return MPRemoteCommandHandlerStatusSuccess;
    };
    [center.playCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) { return on(^{ [me play]; }); }];
    [center.pauseCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) { return on(^{ [me pause]; }); }];
    [center.togglePlayPauseCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) { return on(^{ [me toggle]; }); }];
    // What follows is the app's to know.
    [center.nextTrackCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) { return on(^{ [me askFor:NEXT]; }); }];
    [center.previousTrackCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) { return on(^{ [me askFor:PREVIOUS]; }); }];
    [center.changePlaybackPositionCommand addTargetWithHandler:^(MPRemoteCommandEvent *event) {
        double to = ((MPChangePlaybackPositionCommandEvent *)event).positionTime;
        return on(^{ [me seek:(int64_t)(to * 1000)]; });
    }];
}

- (void)toggle {
    if (_player.timeControlStatus == AVPlayerTimeControlStatusPaused) [self play];
    else [self pause];
}

- (void)askFor:(int32_t)what {
    [self hold];
    music::Engine::shared().heard(0, what, 0, "");
}

- (void)show {
    Song *song = _song;
    if (!song.item) return;
    NSMutableDictionary *info = [@{
        MPMediaItemPropertyTitle: song.name,
        MPMediaItemPropertyArtist: song.artist,
        MPMediaItemPropertyAlbumTitle: song.album,
        MPNowPlayingInfoPropertyMediaType: @(MPNowPlayingInfoMediaTypeAudio),
        MPNowPlayingInfoPropertyElapsedPlaybackTime: @(MAX(0, millis(song.item.currentTime)) / 1000.0),
        MPNowPlayingInfoPropertyPlaybackRate: @(_player.timeControlStatus == AVPlayerTimeControlStatusPlaying ? 1.0 : 0.0),
        MPNowPlayingInfoPropertyDefaultPlaybackRate: @1.0,
    } mutableCopy];
    int64_t length = millis(song.item.duration);
    if (length > 0) info[MPMediaItemPropertyPlaybackDuration] = @(length / 1000.0);
    if (song.artwork) info[MPMediaItemPropertyArtwork] = song.artwork;
    if (@available(iOS 26.0, *)) {
        if (song.animated) info[MPNowPlayingInfoProperty3x4AnimatedArtwork] = song.animated;
    }
    MPNowPlayingInfoCenter.defaultCenter.nowPlayingInfo = info;
}

- (void)picture:(Song *)song {
    if (!song.cover) return;
    __weak Sound *me = self;
    [self fetch:[NSURLRequest requestWithURL:song.cover] done:^(NSData *data, NSError *error) {
        UIImage *image = data ? [UIImage imageWithData:data] : nil;
        if (!image) return;
        song.picture = image;
        song.artwork = [[MPMediaItemArtwork alloc] initWithBoundsSize:image.size requestHandler:^(CGSize size) { return image; }];
        [me showIf:song];
        [me film:song];
    }];
}

/// From iOS 26 the lock screen has the cover as tall as the player does.
- (void)film:(Song *)song {
    if (@available(iOS 26.0, *)) {
        if (![MPNowPlayingInfoCenter.supportedAnimatedArtworkKeys containsObject:MPNowPlayingInfoProperty3x4AnimatedArtwork]) return;
        __weak Sound *me = self;
        __weak Song *of = song;
        phoneFilm(song.picture, ^(NSURL *file, UIImage *picture) {
            Song *song = of;
            if (!file) return;
            if (!song) {
                [NSFileManager.defaultManager removeItemAtURL:file error:nil];
                return;
            }
            song.film = file;
            NSString *name = [NSString stringWithFormat:@"%lld", song.number];
            song.animated = [[MPMediaItemAnimatedArtwork alloc] initWithArtworkID:name previewImageRequestHandler:^(CGSize size, void (^give)(UIImage *)) {
                give(picture);
            } videoAssetFileURLRequestHandler:^(CGSize size, void (^give)(NSURL *)) {
                give(file);
            }];
            [me showIf:song];
        });
    }
}

- (void)showIf:(Song *)song {
    if (song == _song) [self show];
}

@end

static NSString *text(const char *text) {
    return (text ? [NSString stringWithUTF8String:text] : nil) ?: @"";
}

void phoneLoad(void *, const MusicSong *given) {
    Song *song = [Song new];
    song.number = given->song;
    song.position = (int64_t)given->position;
    song.file = [NSURL URLWithString:text(given->url)];
    song.playlist = [text(given->playlist) dataUsingEncoding:NSUTF8StringEncoding];
    song.license = [NSURL URLWithString:text(given->licenseUrl)];
    song.name = text(given->title);
    song.artist = text(given->artist);
    song.album = text(given->album);
    song.cover = given->cover && *given->cover ? [NSURL URLWithString:text(given->cover)] : nil;
    NSArray<NSString *> *parts = [text(given->licenseHeaders) componentsSeparatedByString:@"\n"];
    NSMutableDictionary *headers = [NSMutableDictionary dictionary];
    for (NSUInteger i = 0; i + 1 < parts.count; i += 2) headers[parts[i]] = parts[i + 1];
    song.headers = headers;
    BOOL next = given->next, play = given->play;
    dispatch_async(dispatch_get_main_queue(), ^{ [Sound.only load:song next:next play:play]; });
}

void phoneOrder(void *, int32_t what, int64_t number) {
    dispatch_async(dispatch_get_main_queue(), ^{ [Sound.only order:what number:number]; });
}
