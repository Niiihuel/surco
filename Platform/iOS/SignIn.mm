#import <AuthenticationServices/AuthenticationServices.h>
#import <WebKit/WebKit.h>

#import "Phone.h"
#include "Engine.h"

/// Deezer's own page in Safari's sheet, which knows the accounts and the passwords of the phone. Google only signs in there: it
/// refuses a web view. Deezer hands its login over as it does to its app for computers, by an address of its own.
@interface SignInPage : NSObject <ASWebAuthenticationPresentationContextProviding>
@end

static NSString *const page =
    @"https://www.deezer.com/login?redirect_type=page&redirect_link=https%3A%2F%2Fwww.deezer.com%2Fdesktop%2Flogin%2Felectron%2Fcallback";

@implementation SignInPage {
    UIWindow *_window;
    ASWebAuthenticationSession *_session;
}

+ (SignInPage *)only {
    static SignInPage *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [SignInPage new]; });
    return only;
}

- (void)openOver:(UIWindow *)window {
    if (_session) return;
    _window = window;
    _session = [[ASWebAuthenticationSession alloc]
              initWithURL:[NSURL URLWithString:page]
        callbackURLScheme:@"deezer"
        completionHandler:^(NSURL *answer, NSError *error) {
          self->_session = nil;
          // deezer://autolog/<login>. Without it the user closed the page.
          NSString *login = [answer.host isEqualToString:@"autolog"] ? answer.lastPathComponent : nil;
          if (login.length > 0) music::Engine::shared().signIn(login.UTF8String);
          else NSLog(@"sign in: %@", error);
        }];
    _session.presentationContextProvider = self;
    if (![_session start]) _session = nil;
}

- (ASPresentationAnchor)presentationAnchorForWebAuthenticationSession:(ASWebAuthenticationSession *)session {
    return _window;
}

@end

/// Spotify's own page, which hands its login to no app: it is read from the cookies of a web view, that go with it. Google and
/// the others refuse to sign in here: it is for the email and the password.
@interface SpotifyPage : UIViewController <WKNavigationDelegate, WKHTTPCookieStoreObserver, UIAdaptivePresentationControllerDelegate>
@end

// `continue` on open.spotify.com is an iOS Universal Link that hands the login to the official Spotify app before
// this web view finishes its cookies. Stay on accounts.spotify.com and refuse any hop to open.spotify.com.
static NSString *const spotifyPage = @"https://accounts.spotify.com/en/login?continue=https%3A%2F%2Faccounts.spotify.com%2Fstatus";
static __weak UIViewController *shownPage;

@implementation SpotifyPage {
    WKWebView *_web;
    BOOL _over;
}

- (void)loadView {
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    _web = [[WKWebView alloc] initWithFrame:UIScreen.mainScreen.bounds configuration:configuration];
    _web.navigationDelegate = self;
    _web.allowsBackForwardNavigationGestures = YES;
    self.view = _web;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                                                          target:self
                                                                                          action:@selector(close)];
    [_web.configuration.websiteDataStore.httpCookieStore addObserver:self];
    [_web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:spotifyPage]]];
}

- (void)webView:(WKWebView *)web didCommitNavigation:(WKNavigation *)navigation {
    // Whose page asks for the password.
    self.navigationItem.title = web.URL.host;
    [self takeCookies];
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    // Not into other apps: neither custom schemes nor the Universal Link that opens the Spotify app.
    NSString *scheme = action.request.URL.scheme;
    NSString *host = action.request.URL.host;
    if (![@[ @"https", @"about" ] containsObject:scheme] || [host isEqualToString:@"open.spotify.com"]) {
        if ([host isEqualToString:@"open.spotify.com"]) [self takeCookies];
        decide(WKNavigationActionPolicyCancel);
        return;
    }
    decide(WKNavigationActionPolicyAllow);
}

- (void)takeCookies {
    __weak SpotifyPage *me = self;
    [_web.configuration.websiteDataStore.httpCookieStore getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
      [me takeCookiesFrom:cookies];
    }];
}

- (void)takeCookiesFrom:(NSArray<NSHTTPCookie *> *)cookies {
    NSMutableArray<NSString *> *found = [NSMutableArray array];
    BOOL login = NO;
    for (NSHTTPCookie *cookie in cookies) {
        if (![cookie.domain isEqualToString:@"spotify.com"] && ![cookie.domain hasSuffix:@".spotify.com"]) continue;
        login |= [cookie.name isEqualToString:@"sp_dc"];
        [found addObject:[NSString stringWithFormat:@"%@=%@", cookie.name, cookie.value]];
    }
    if (login) [self signInWith:[found componentsJoinedByString:@"; "]];
}

- (void)cookiesDidChangeInCookieStore:(WKHTTPCookieStore *)store {
    [self takeCookies];
}

- (void)signInWith:(NSString *)cookies {
    if (_over) return;
    _over = YES;
    [self end];
    // What says how it went comes over the app, once this is gone.
    [self.navigationController dismissViewControllerAnimated:YES
                                                  completion:^{ music::Engine::shared().signIn(cookies.UTF8String); }];
}

- (void)close {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)end {
    [_web.configuration.websiteDataStore.httpCookieStore removeObserver:self];
    [_web stopLoading];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    [self close];
}

@end

/// Apple Music's page in a store of its own. Its session cookie is `media-user-token` on apple.com.
@interface AppleMusicPage : UIViewController <WKNavigationDelegate, WKHTTPCookieStoreObserver, UIAdaptivePresentationControllerDelegate>
@property(nonatomic, copy) NSString *url;
@end

@implementation AppleMusicPage {
    WKWebView *_web;
    BOOL _over;
}

- (void)loadView {
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    _web = [[WKWebView alloc] initWithFrame:UIScreen.mainScreen.bounds configuration:configuration];
    _web.navigationDelegate = self;
    _web.allowsBackForwardNavigationGestures = YES;
    self.view = _web;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                                                          target:self
                                                                                          action:@selector(close)];
    [_web.configuration.websiteDataStore.httpCookieStore addObserver:self];
    NSString *address = self.url.length > 0 ? self.url : @"https://music.apple.com/browse";
    [_web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:address]]];
}

- (void)webView:(WKWebView *)web didCommitNavigation:(WKNavigation *)navigation {
    self.navigationItem.title = web.URL.host;
}

- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)navigation {
    [self look];
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSString *scheme = action.request.URL.scheme;
    decide([@[ @"https", @"about" ] containsObject:scheme] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)cookiesDidChangeInCookieStore:(WKHTTPCookieStore *)store {
    [self look];
}

- (void)look {
    __weak AppleMusicPage *me = self;
    [_web.configuration.websiteDataStore.httpCookieStore getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
      for (NSHTTPCookie *cookie in cookies) {
          BOOL apple = [cookie.domain isEqualToString:@"apple.com"] || [cookie.domain hasSuffix:@".apple.com"];
          if (apple && [cookie.name isEqualToString:@"media-user-token"] && cookie.value.length > 0) {
              [me signInWith:[NSString stringWithFormat:@"media-user-token=%@", cookie.value]];
              return;
          }
      }
    }];
}

- (void)signInWith:(NSString *)login {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES
                                                  completion:^{ music::Engine::shared().signIn(login.UTF8String); }];
}

- (void)close {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)end {
    [_web.configuration.websiteDataStore.httpCookieStore removeObserver:self];
    [_web stopLoading];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    [self close];
}

@end

/// Tidal's PKCE page, which comes back to the app's address with `code=`.
@interface TidalPage : UIViewController <WKNavigationDelegate, UIAdaptivePresentationControllerDelegate>
@property(nonatomic, copy) NSString *url;
@end

@implementation TidalPage {
    WKWebView *_web;
    BOOL _over;
}

- (void)loadView {
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    _web = [[WKWebView alloc] initWithFrame:UIScreen.mainScreen.bounds configuration:configuration];
    _web.navigationDelegate = self;
    _web.allowsBackForwardNavigationGestures = YES;
    self.view = _web;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                                                          target:self
                                                                                          action:@selector(close)];
    NSString *address = self.url.length > 0 ? self.url : @"https://tidal.com/login";
    [_web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:address]]];
}

- (void)webView:(WKWebView *)web didCommitNavigation:(WKNavigation *)navigation {
    self.navigationItem.title = web.URL.host;
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSString *address = action.request.URL.absoluteString;
    if ([address hasPrefix:@"https://tidal.com/android/login/auth"] && [address rangeOfString:@"code="].location != NSNotFound) {
        decide(WKNavigationActionPolicyCancel);
        [self signInWith:address];
        return;
    }
    NSString *scheme = action.request.URL.scheme;
    decide([@[ @"https", @"about" ] containsObject:scheme] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)signInWith:(NSString *)address {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES
                                                  completion:^{ music::Engine::shared().signIn(address.UTF8String); }];
}

- (void)close {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)end {
    [_web stopLoading];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    [self close];
}

@end

/// Holds no page strongly: the web view retains its content controller, which retains this handler.
@interface QobuzBridge : NSObject <WKScriptMessageHandler>
@property(nonatomic, copy) void (^received)(NSString *text);
@end

@implementation QobuzBridge

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    if ([message.name isEqualToString:@"qobuzLogin"] && [message.body isKindOfClass:NSString.class] && _received) {
        _received(message.body);
    }
}

@end

@interface QobuzPage : UIViewController <WKNavigationDelegate, UIAdaptivePresentationControllerDelegate>
@property(nonatomic, copy) NSString *url;
@end

@implementation QobuzPage {
    WKWebView *_web;
    QobuzBridge *_bridge;
    BOOL _over;
}

- (void)loadView {
    WKWebViewConfiguration *configuration = [WKWebViewConfiguration new];
    configuration.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    NSString *hook =
        @"(function () {"
          @"if (window.__surcoQobuzPatched) return;"
          @"window.__surcoQobuzPatched = true;"
          @"window.__surcoQobuzAppId = window.__surcoQobuzAppId || '';"
          @"function isApi(u) { return u && u.indexOf('/api.json/') !== -1; }"
          @"function isLogin(u) { return isApi(u) && u.indexOf('/user/login') !== -1; }"
          @"function headerApp(h) {"
            @"if (!h) return '';"
            @"try {"
              @"if (typeof h.get === 'function') return h.get('X-App-Id') || h.get('x-app-id') || '';"
              @"if (Array.isArray(h)) {"
                @"for (var i = 0; i < h.length; i++) { if (String(h[i][0]).toLowerCase() === 'x-app-id') return String(h[i][1]); }"
                @"return '';"
              @"}"
              @"for (var k in h) { if (Object.prototype.hasOwnProperty.call(h, k) && k.toLowerCase() === 'x-app-id') return String(h[k]); }"
            @"} catch (e) {}"
            @"return '';"
          @"}"
          @"function noteApp(u, a) { if (isApi(u) && a) window.__surcoQobuzAppId = a; }"
          @"function report(uid, token) {"
            @"if (!uid || !token || window.__surcoQobuzSent) return;"
            @"var tries = 0;"
            @"function tick() {"
              @"if (window.__surcoQobuzSent) return;"
              @"var a = window.__surcoQobuzAppId || '';"
              @"tries++;"
              @"if (a || tries >= 25) {"
                @"window.__surcoQobuzSent = true;"
                @"window.webkit.messageHandlers.qobuzLogin.postMessage(JSON.stringify({ user_id: String(uid), user_auth_token: String(token), app_id: String(a) }));"
                @"return;"
              @"}"
              @"setTimeout(tick, 200);"
            @"}"
            @"tick();"
          @"}"
          @"function handle(data) {"
            @"if (!data || typeof data !== 'object') return;"
            @"var uid = (data.user && (data.user.id || data.user.user_id)) || data.user_id;"
            @"var token = data.user_auth_token || (data.user && data.user.user_auth_token);"
            @"if (uid && token) report(uid, token);"
          @"}"
          @"if (window.fetch) {"
            @"var of = window.fetch;"
            @"window.fetch = function (input, init) {"
              @"var u = typeof input === 'string' ? input : (input && input.url) || '';"
              @"noteApp(u, headerApp((init && init.headers) || (input && input.headers)));"
              @"return of.apply(this, arguments).then(function (resp) {"
                @"if (isLogin(u) && resp) {"
                  @"try { resp.clone().text().then(function (t) { try { handle(JSON.parse(t)); } catch (e) {} }, function () {}); } catch (e) {}"
                @"}"
                @"return resp;"
              @"});"
            @"};"
          @"}"
          @"var oo = XMLHttpRequest.prototype.open;"
          @"var os = XMLHttpRequest.prototype.setRequestHeader;"
          @"var od = XMLHttpRequest.prototype.send;"
          @"XMLHttpRequest.prototype.open = function (m, u) { this.__surcoUrl = String(u || ''); this.__surcoAppId = ''; return oo.apply(this, arguments); };"
          @"XMLHttpRequest.prototype.setRequestHeader = function (n, v) {"
            @"if (String(n).toLowerCase() === 'x-app-id' && v) { this.__surcoAppId = String(v); noteApp(this.__surcoUrl, this.__surcoAppId); }"
            @"return os.apply(this, arguments);"
          @"};"
          @"XMLHttpRequest.prototype.send = function () {"
            @"var s = this;"
            @"noteApp(s.__surcoUrl, s.__surcoAppId);"
            @"if (isLogin(s.__surcoUrl)) { s.addEventListener('load', function () { try { handle(JSON.parse(s.responseText)); } catch (e) {} }); }"
            @"return od.apply(this, arguments);"
          @"};"
        @"})();";
    [configuration.userContentController addUserScript:[[WKUserScript alloc] initWithSource:hook
                                                                              injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                                                           forMainFrameOnly:YES]];
    _bridge = [QobuzBridge new];
    __weak QobuzPage *me = self;
    _bridge.received = ^(NSString *text) { [me signInWith:text]; };
    [configuration.userContentController addScriptMessageHandler:_bridge name:@"qobuzLogin"];
    _web = [[WKWebView alloc] initWithFrame:UIScreen.mainScreen.bounds configuration:configuration];
    _web.navigationDelegate = self;
    _web.allowsBackForwardNavigationGestures = YES;
    self.view = _web;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                                                          target:self
                                                                                          action:@selector(close)];
    NSString *address = self.url.length > 0 ? self.url : @"https://play.qobuz.com/login";
    [_web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:address]]];
}

- (void)webView:(WKWebView *)web didCommitNavigation:(WKNavigation *)navigation {
    self.navigationItem.title = web.URL.host;
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSString *scheme = action.request.URL.scheme;
    decide([@[ @"https", @"about" ] containsObject:scheme] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)signInWith:(NSString *)text {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES
                                                  completion:^{ music::Engine::shared().signIn(text.UTF8String); }];
}

- (void)close {
    if (_over) return;
    _over = YES;
    [self end];
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)end {
    [_web.configuration.userContentController removeScriptMessageHandlerForName:@"qobuzLogin"];
    _bridge.received = nil;
    [_web stopLoading];
}

- (void)dealloc {
    [_web.configuration.userContentController removeScriptMessageHandlerForName:@"qobuzLogin"];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    [self close];
}

@end

void phoneSignIn(UIViewController *front, NSString *service, NSString *url) {
    if (!front) return;
    if (!service.length || [service isEqualToString:@"Deezer"]) {
        [SignInPage.only openOver:front.view.window];
        return;
    }
    if (shownPage) return;
    UIViewController *made = nil;
    if ([service isEqualToString:@"Spotify"]) {
        made = [SpotifyPage new];
    } else if ([service isEqualToString:@"Apple Music"]) {
        AppleMusicPage *apple = [AppleMusicPage new];
        apple.url = url;
        made = apple;
    } else if ([service isEqualToString:@"Tidal"]) {
        TidalPage *tidal = [TidalPage new];
        tidal.url = url;
        made = tidal;
    } else if ([service isEqualToString:@"Qobuz"]) {
        QobuzPage *qobuz = [QobuzPage new];
        qobuz.url = url;
        made = qobuz;
    }
    if (!made) return;
    shownPage = made;
    UINavigationController *over = [[UINavigationController alloc] initWithRootViewController:made];
    over.presentationController.delegate = (id<UIAdaptivePresentationControllerDelegate>)made;
    [front presentViewController:over animated:YES completion:nil];
}
