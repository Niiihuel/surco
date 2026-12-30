#import <AVFoundation/AVFoundation.h>
#import <AVKit/AVKit.h>
#import <MediaPlayer/MediaPlayer.h>
#import <WebKit/WebKit.h>
#include <string_view>

#import "Phone.h"
#include "Engine.h"

/// Where it sounds: the service's own site in a web view that nobody sees, which the engine drives, and the system's audio
/// session and controls for the files of the device, which the engine plays itself. All of it is for the main thread.
@interface Sound : NSObject <WKScriptMessageHandler, WKNavigationDelegate>
@end

@implementation Sound {
    WKWebView *_web;
    int64_t _number;
    UIBackgroundTaskIdentifier _hold;
    BOOL _localActive;
    std::string _lastLocalCover;
    MPMediaItemArtwork *_lastArtwork;
    AVRoutePickerView *_routePicker;
}

+ (Sound *)only {
    static Sound *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [Sound new]; });
    return only;
}

- (instancetype)init {
    self = [super init];
    _hold = UIBackgroundTaskInvalid;
    // WebKit has a session of its own for the music, which goes on with the screen off. This one is only of the silent video
    // behind a song: one that does not mix would stop the music.
    NSError *error = nil;
    if (![AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback
                                        withOptions:AVAudioSessionCategoryOptionMixWithOthers
                                              error:&error]) NSLog(@"sound: %@", error);
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self selector:@selector(interrupted:) name:AVAudioSessionInterruptionNotification object:nil];
    [center addObserver:self selector:@selector(routeChanged:) name:AVAudioSessionRouteChangeNotification object:nil];
    static const auto always = std::make_shared<int>();
    music::Engine::shared().observe(always, [] { [Sound.only stateChanged]; });
    return self;
}

- (void)stateChanged {
    [self hold];
    const auto &state = music::Engine::shared().state();
    const BOOL isLocal = music::isLocal(state.address);
    if (isLocal) {
        if (!_localActive) {
            _localActive = YES;
            NSError *error = nil;
            [AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback withOptions:0 error:&error];
            [AVAudioSession.sharedInstance setActive:YES error:&error];
            [self installLocalCommands];
        }
        [self updateLocalNowPlaying];
    } else if (_localActive) {
        _localActive = NO;
        _lastLocalCover.clear();
        _lastArtwork = nil;
        [self removeLocalCommands];
        MPNowPlayingInfoCenter.defaultCenter.nowPlayingInfo = nil;
        NSError *error = nil;
        [AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback
                                       withOptions:AVAudioSessionCategoryOptionMixWithOthers
                                             error:&error];
    }
}

- (void)installLocalCommands {
    MPRemoteCommandCenter *commands = MPRemoteCommandCenter.sharedCommandCenter;
    [commands.playCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *) {
      if (!music::Engine::shared().state().playing) music::Engine::shared().perform(MusicActionToggle);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
    [commands.pauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *) {
      if (music::Engine::shared().state().playing) music::Engine::shared().perform(MusicActionToggle);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
    [commands.togglePlayPauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *) {
      music::Engine::shared().perform(MusicActionToggle);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
    [commands.nextTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *) {
      music::Engine::shared().perform(MusicActionNext);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
    [commands.previousTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *) {
      music::Engine::shared().perform(MusicActionPrevious);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
    [commands.changePlaybackPositionCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
      auto *pos = (MPChangePlaybackPositionCommandEvent *)event;
      music::Engine::shared().perform(MusicActionSeek, pos.positionTime * 1000.0);
      return MPRemoteCommandHandlerStatusSuccess;
    }];
}

- (void)removeLocalCommands {
    MPRemoteCommandCenter *commands = MPRemoteCommandCenter.sharedCommandCenter;
    for (MPRemoteCommand *cmd in @[
             commands.playCommand, commands.pauseCommand, commands.togglePlayPauseCommand,
             commands.nextTrackCommand, commands.previousTrackCommand, commands.changePlaybackPositionCommand
         ]) {
        [cmd removeTarget:nil];
    }
}

- (void)updateLocalNowPlaying {
    const auto &state = music::Engine::shared().state();
    NSMutableDictionary *info = [NSMutableDictionary dictionary];
    info[MPMediaItemPropertyTitle] = @(state.heading().c_str());
    if (!state.artist.empty()) info[MPMediaItemPropertyArtist] = @(state.artist.c_str());
    if (!state.album.empty()) info[MPMediaItemPropertyAlbumTitle] = @(state.album.c_str());
    if (state.duration > 0) info[MPMediaItemPropertyPlaybackDuration] = @(double(state.duration) / 1000.0);
    info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = @(double(music::Engine::shared().position()) / 1000.0);
    info[MPNowPlayingInfoPropertyPlaybackRate] = @(state.playing && !state.buffering ? 1.0 : 0.0);
    if (state.cover != _lastLocalCover) {
        _lastLocalCover = state.cover;
        _lastArtwork = nil;
        constexpr std::string_view prefix = "local:cover:";
        if (state.cover.starts_with(prefix)) {
            const std::string path =
                music::Engine::shared().dataDirectory() + "/local-covers/" + state.cover.substr(prefix.size()) + ".img";
            UIImage *image = [UIImage imageWithContentsOfFile:@(path.c_str())];
            if (image) {
                _lastArtwork = [[MPMediaItemArtwork alloc] initWithBoundsSize:image.size
                                                               requestHandler:^UIImage *(CGSize) { return image; }];
            }
        }
    }
    if (_lastArtwork) info[MPMediaItemPropertyArtwork] = _lastArtwork;
    MPNowPlayingInfoCenter.defaultCenter.nowPlayingInfo = info;
}

- (void)interrupted:(NSNotification *)note {
    if (!_localActive) return;
    const NSUInteger type = [note.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue];
    dispatch_async(dispatch_get_main_queue(), ^{
      if (type == AVAudioSessionInterruptionTypeBegan && music::Engine::shared().state().playing) {
          music::Engine::shared().perform(MusicActionToggle);
      }
    });
}

- (void)routeChanged:(NSNotification *)note {
    if (!_localActive) return;
    const NSUInteger reason = [note.userInfo[AVAudioSessionRouteChangeReasonKey] unsignedIntegerValue];
    if (reason == AVAudioSessionRouteChangeReasonOldDeviceUnavailable) {
        dispatch_async(dispatch_get_main_queue(), ^{
          if (music::Engine::shared().state().playing) music::Engine::shared().perform(MusicActionToggle);
        });
    }
}

/// The song after this one has to come with the screen off, when nothing sounds and iOS would stop the app.
- (void)hold {
    const auto &state = music::Engine::shared().state();
    if (state.playing && state.buffering) {
        if (_hold != UIBackgroundTaskInvalid) return;
        __weak Sound *me = self;
        _hold = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"next song" expirationHandler:^{ [me letGo]; }];
    } else {
        [self letGo];
    }
}

- (void)letGo {
    if (_hold == UIBackgroundTaskInvalid) return;
    [UIApplication.sharedApplication endBackgroundTask:_hold];
    _hold = UIBackgroundTaskInvalid;
}

- (void)close {
    [_web.configuration.userContentController removeScriptMessageHandlerForName:@"surco"];
    [_web stopLoading];
    [_web removeFromSuperview];
    _web = nil;
}

- (void)open:(int64_t)number address:(NSString *)address script:(NSString *)script login:(NSString *)login {
    [self close];
    _number = number;
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    // Not a store in memory: of its pages WebKit gives the lock screen no title, artist or picture. This one is emptied.
    WKWebsiteDataStore *store = WKWebsiteDataStore.defaultDataStore;
    configuration.websiteDataStore = store;
    configuration.allowsInlineMediaPlayback = YES;
    configuration.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
    // As a computer: a phone is told to get Deezer's app.
    configuration.defaultWebpagePreferences.preferredContentMode = WKContentModeDesktop;
    configuration.applicationNameForUserAgent = @"Version/26.0 Safari/605.1.15";
    if (@available(iOS 17.0, *)) configuration.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;
    NSString *source = [@"window.surcoTell = (text) => webkit.messageHandlers.surco.postMessage(text);\n" stringByAppendingString:script];
    [configuration.userContentController addUserScript:[[WKUserScript alloc] initWithSource:source injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
    [configuration.userContentController addScriptMessageHandler:self name:@"surco"];
    WKWebView *web = [[WKWebView alloc] initWithFrame:CGRectMake(0, 0, 1280, 800) configuration:configuration];
    web.navigationDelegate = self;
    web.userInteractionEnabled = NO;
    web.accessibilityElementsHidden = YES;
    _web = web;
    // Behind the app: outside of every window it would be slowed down.
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        [((UIWindowScene *)scene).windows.firstObject insertSubview:web atIndex:0];
        break;
    }
    NSURLRequest *request = [NSURLRequest requestWithURL:[NSURL URLWithString:address]];
    BOOL apple = [address containsString:@"music.apple.com"];
    NSHTTPCookie *cookie = login.length == 0 ? nil : [NSHTTPCookie cookieWithProperties:@{
        NSHTTPCookieName: apple ? @"media-user-token" : @"arl",
        NSHTTPCookieValue: login,
        NSHTTPCookieDomain: apple ? @".music.apple.com" : @".deezer.com",
        NSHTTPCookiePath: @"/",
        NSHTTPCookieSecure: @"TRUE",
    }];
    [self forget:^{
        if (cookie) [store.httpCookieStore setCookie:cookie completionHandler:^{ [web loadRequest:request]; }];
        else [web loadRequest:request];
    }];
}

/// What the page before kept, which has the login.
- (void)forget:(void (^)(void))then {
    [WKWebsiteDataStore.defaultDataStore removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes
                                             modifiedSince:NSDate.distantPast
                                         completionHandler:then];
}

- (void)run:(NSString *)code {
    [_web evaluateJavaScript:code completionHandler:nil];
}

/// It is WebKit's session that goes to a speaker or a TV for Deezer, and AVRoutePickerView for local audio.
- (BOOL)showRoutes {
    if (_localActive) {
        if (!_routePicker) {
            _routePicker = [[AVRoutePickerView alloc] initWithFrame:CGRectZero];
            _routePicker.hidden = YES;
        }
        if (!_routePicker.window) {
            for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
                if (![scene isKindOfClass:UIWindowScene.class]) continue;
                [((UIWindowScene *)scene).windows.firstObject addSubview:_routePicker];
                break;
            }
        }
        for (UIView *subview in _routePicker.subviews) {
            if ([subview isKindOfClass:UIButton.class]) {
                [(UIButton *)subview sendActionsForControlEvents:UIControlEventTouchUpInside];
                return YES;
            }
        }
        return NO;
    }
    [self run:@"surco.routes()"];
    return _web != nil;
}

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    if (message.webView == _web && [message.body isKindOfClass:NSString.class]) {
        music::Engine::shared().said(_number, ((NSString *)message.body).UTF8String);
    }
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    // Not into other apps.
    NSString *scheme = action.request.URL.scheme;
    decide([@[ @"https", @"about", @"blob", @"data" ] containsObject:scheme] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self gone:web];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    [self gone:web];
}

- (void)gone:(WKWebView *)web {
    if (web != _web) return;
    [self close];
    music::Engine::shared().said(_number, nullptr);
}

@end

void phoneOpen(void *, const MusicSite *site) {
    if (!site) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [Sound.only close];
            [Sound.only forget:^{}];
        });
        return;
    }
    const int64_t number = site->page;
    NSString *address = @(site->address), *script = @(site->script), *login = @(site->login);
    dispatch_async(dispatch_get_main_queue(), ^{ [Sound.only open:number address:address script:script login:login]; });
}

void phonePrepareSound() {
    dispatch_async(dispatch_get_main_queue(), ^{ [Sound only]; });
}

bool phoneRoutes() {
    return [Sound.only showRoutes];
}

void phoneRun(void *, const char *code) {
    NSString *text = @(code);
    dispatch_async(dispatch_get_main_queue(), ^{ [Sound.only run:text]; });
}
