#import <AuthenticationServices/AuthenticationServices.h>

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

void phoneSignIn(UIViewController *front) {
    if (front) [SignInPage.only openOver:front.view.window];
}
