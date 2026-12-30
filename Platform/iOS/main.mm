#import "MorphglassHostView.h"
#import "Phone.h"
#include "App.h"
#include "Engine.h"

namespace {

UIViewController *front() {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) {
            continue;
        }
        UIViewController *controller = ((UIWindowScene *)scene).windows.firstObject.rootViewController;
        while (controller.presentedViewController) {
            controller = controller.presentedViewController;
        }
        if (controller) {
            return controller;
        }
    }
    return nil;
}

// Why it did not start, or nothing.
std::string start() {
    NSURL *folder = [NSFileManager.defaultManager URLForDirectory:NSApplicationSupportDirectory
                                                         inDomain:NSUserDomainMask
                                                appropriateForURL:nil
                                                           create:YES
                                                            error:nil];
    music::Engine::Options options;
    // In a folder of its own: Surco 1 had its library in a file of the same name.
    options.dataDirectory = [folder URLByAppendingPathComponent:@"Music"].path.UTF8String ?: "";
    options.translation = NSLocale.preferredLanguages.firstObject.UTF8String ?: "";
    options.dispatch = [](std::function<void()> work) {
        dispatch_async(dispatch_get_main_queue(), ^{
          work();
        });
    };
    options.open = phoneOpen;
    options.run = phoneRun;
    options.signIn = [](const std::string &service, const std::string &url) {
        phoneSignIn(front(), @(service.c_str()), @(url.c_str()));
    };
    options.pickAvatar = [] { phonePickAvatar(front()); };
    options.pickLocalFiles = [] { phonePickLocalFiles(front()); };
    options.pickLocalFolder = [] { phonePickLocalFolder(front()); };
    options.pickWidevineDevice = [] { phonePickWidevineDevice(front()); };
    options.routes = phoneRoutes;
    options.share = [](const std::string &, const std::string &url) {
        UIViewController *over = front();
        // The system asks the page itself for its title and its picture.
        NSString *text = @(url.c_str()) ?: @"";
        const id link = [NSURL URLWithString:text] ?: text;
        UIActivityViewController *sheet =
            [[UIActivityViewController alloc] initWithActivityItems:@[ link ] applicationActivities:nil];
        // An iPad shows it as a popover, which comes out of somewhere.
        sheet.popoverPresentationController.sourceView = over.view;
        sheet.popoverPresentationController.sourceRect =
            CGRectMake(CGRectGetMidX(over.view.bounds), CGRectGetMidY(over.view.bounds), 1, 1);
        sheet.popoverPresentationController.permittedArrowDirections = 0;
        [over presentViewController:sheet animated:YES completion:nil];
    };
    const auto failure = music::Engine::shared().start(std::move(options));
    if (failure.empty()) {
        phonePrepareSound();
    }
    return failure;
}

} // namespace

@interface MusicViewController : UIViewController
@end

@implementation MusicViewController

- (void)loadView {
    // The scene can come back, and the engine is one.
    static const std::string failure = start();
    if (failure.empty()) {
        self.view = [[MorphglassHostView alloc] initWithFrame:UIScreen.mainScreen.bounds
                                           rootViewController:music::makeApp()];
        return;
    }
    UILabel *label = [UILabel new];
    label.backgroundColor = UIColor.systemBackgroundColor;
    label.textAlignment = NSTextAlignmentCenter;
    label.numberOfLines = 0;
    label.text = [@"Surco cannot start: " stringByAppendingString:@(failure.c_str())];
    self.view = label;
}

- (MorphglassHostView *)host {
    return [self.view isKindOfClass:MorphglassHostView.class] ? (MorphglassHostView *)self.view : nil;
}

- (void)viewSafeAreaInsetsDidChange {
    [super viewSafeAreaInsetsDidChange];
    if (UIDevice.currentDevice.userInterfaceIdiom != UIUserInterfaceIdiomPhone) {
        return;
    }
    // Nothing says where the island is. In every phone that has one it begins 48 points over the end of the safe area.
    const double top = self.view.safeAreaInsets.top;
    const double middle = CGRectGetMidX(self.view.bounds);
    music::shell().camera = top >= 59 ? lightmorph::Rect{middle - 63, top - 48, 126, 37} : lightmorph::Rect{};
}

- (UIStatusBarStyle)preferredStatusBarStyle {
    return self.host.preferredStatusBarStyle;
}

- (BOOL)prefersHomeIndicatorAutoHidden {
    return self.host.prefersHomeIndicatorAutoHidden;
}

@end

@interface MusicSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation MusicSceneDelegate

- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)options {
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = [MusicViewController new];
    [self.window makeKeyAndVisible];
}

@end

@interface MusicAppDelegate : UIResponder <UIApplicationDelegate>
@end

@implementation MusicAppDelegate

- (void)applicationWillTerminate:(UIApplication *)application {
    music::Engine::shared().stop();
}

@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(MusicAppDelegate.class));
    }
}
