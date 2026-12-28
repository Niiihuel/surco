#import <WebKit/WebKit.h>
#import "Phone.h"
#include "Engine.h"

// Deezer's own page, which closes once it has a login. What it keeps goes with it.
@interface SignInPage : UIViewController <WKNavigationDelegate, WKHTTPCookieStoreObserver, UIAdaptivePresentationControllerDelegate>
@end

static NSString *const page = @"https://www.deezer.com/login?redirect_type=page&redirect_link=%2F%3Ffrom%3Dsign-in";
static __weak SignInPage *shownPage;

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
      for (NSHTTPCookie *cookie in cookies) {
          const BOOL theirs = [cookie.domain isEqualToString:@"deezer.com"] || [cookie.domain hasSuffix:@".deezer.com"];
          if (theirs && [cookie.name isEqualToString:@"arl"] && cookie.value.length > 0) {
              [me signInWith:cookie.value];
              return;
          }
      }
    }];
}

- (void)signInWith:(NSString *)login {
    if (!_over) {
        music::Engine::shared().signIn(login.UTF8String);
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
    if (shownPage || !front) {
        return;
    }
    SignInPage *made = [SignInPage new];
    shownPage = made;
    UINavigationController *over = [[UINavigationController alloc] initWithRootViewController:made];
    over.presentationController.delegate = made;
    [front presentViewController:over animated:YES completion:nil];
}
