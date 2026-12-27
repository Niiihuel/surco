#import <WebKit/WebKit.h>
#import "Phone.h"
#include "Engine.h"

// Spotify's own page, which closes once it has a login. What it keeps goes with it.
@interface SignInPage : UIViewController <WKNavigationDelegate, WKHTTPCookieStoreObserver, UIAdaptivePresentationControllerDelegate>
@end

static NSString *const page = @"https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
static __weak SignInPage *open;

@implementation SignInPage {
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
    self.navigationItem.leftBarButtonItem =
        [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel
                                                      target:self
                                                      action:@selector(close)];
    [_web.configuration.websiteDataStore.httpCookieStore addObserver:self];
    [_web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:page]]];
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
    decide([scheme isEqualToString:@"https"] || [scheme isEqualToString:@"about"] ? WKNavigationActionPolicyAllow
                                                                                  : WKNavigationActionPolicyCancel);
}

- (void)cookiesDidChangeInCookieStore:(WKHTTPCookieStore *)store {
    __weak SignInPage *me = self;
    [store getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
      NSMutableArray<NSString *> *found = [NSMutableArray array];
      BOOL login = NO;
      for (NSHTTPCookie *cookie in cookies) {
          if (![cookie.domain isEqualToString:@"spotify.com"] && ![cookie.domain hasSuffix:@".spotify.com"]) {
              continue;
          }
          login |= [cookie.name isEqualToString:@"sp_dc"];
          [found addObject:[NSString stringWithFormat:@"%@=%@", cookie.name, cookie.value]];
      }
      if (login) {
          [me signInWith:[found componentsJoinedByString:@"; "]];
      }
    }];
}

- (void)signInWith:(NSString *)cookies {
    if (!_over) {
        music::Engine::shared().perform(MusicActionSignIn, 0, cookies.UTF8String);
        [self close];
    }
}

- (void)close {
    if (_over) {
        return;
    }
    _over = YES;
    [_web.configuration.websiteDataStore.httpCookieStore removeObserver:self];
    [_web stopLoading];
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    [self close];
}

@end

void phoneSignIn(UIViewController *front) {
    if (open || !front) {
        return;
    }
    SignInPage *made = [SignInPage new];
    open = made;
    UINavigationController *over = [[UINavigationController alloc] initWithRootViewController:made];
    over.presentationController.delegate = made;
    [front presentViewController:over animated:YES completion:nil];
}
