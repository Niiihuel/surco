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

static NSString *const spotifyPage = @"https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
static __weak SpotifyPage *shownPage;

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
}

- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    // Not into other apps.
    NSString *scheme = action.request.URL.scheme;
    decide([@[ @"https", @"about" ] containsObject:scheme] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)cookiesDidChangeInCookieStore:(WKHTTPCookieStore *)store {
    __weak SpotifyPage *me = self;
    [store getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
      NSMutableArray<NSString *> *found = [NSMutableArray array];
      BOOL login = NO;
      for (NSHTTPCookie *cookie in cookies) {
          if (![cookie.domain isEqualToString:@"spotify.com"] && ![cookie.domain hasSuffix:@".spotify.com"]) continue;
          login |= [cookie.name isEqualToString:@"sp_dc"];
          [found addObject:[NSString stringWithFormat:@"%@=%@", cookie.name, cookie.value]];
      }
      // The engine takes from them what it needs.
      if (login) [me signInWith:[found componentsJoinedByString:@"; "]];
    }];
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

void phoneSignIn(UIViewController *front, bool spotify) {
    if (!front) return;
    if (!spotify) {
        [SignInPage.only openOver:front.view.window];
        return;
    }
    if (shownPage) return;
    SpotifyPage *made = [SpotifyPage new];
    shownPage = made;
    UINavigationController *over = [[UINavigationController alloc] initWithRootViewController:made];
    over.presentationController.delegate = made;
    [front presentViewController:over animated:YES completion:nil];
}
