#import <AppKit/AppKit.h>
#import "MorphglassHostView.h"
#include "App.h"
#include "Engine.h"

@interface MusicAppDelegate : NSObject <NSApplicationDelegate>
@end

@implementation MusicAppDelegate {
    NSWindow *_window;
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSMenu *menu = [NSMenu new];
    NSMenuItem *item = [NSMenuItem new];
    item.submenu = [[NSMenu alloc] initWithTitle:@"Music"];
    [item.submenu addItemWithTitle:@"Quit Music" action:@selector(terminate:) keyEquivalent:@"q"];
    [menu addItem:item];
    NSApp.mainMenu = menu;

    NSURL *folder = [[NSFileManager.defaultManager URLForDirectory:NSApplicationSupportDirectory
                                                          inDomain:NSUserDomainMask
                                                 appropriateForURL:nil
                                                            create:YES
                                                             error:nil] URLByAppendingPathComponent:@"Morphglass/Music"];
    [NSFileManager.defaultManager createDirectoryAtURL:folder
                           withIntermediateDirectories:YES
                                            attributes:nil
                                                 error:nil];
    // It plays through Chromium, which also tells the system's Now Playing.
    music::Engine::Options options;
    options.dataDirectory = folder.path.UTF8String ?: "";
    options.deviceName = "Morphglass Music";
    options.language = "en";
    options.timeZone = NSTimeZone.localTimeZone.name.UTF8String;
    options.dispatch = [](std::function<void()> work) {
        dispatch_async(dispatch_get_main_queue(), ^{
          work();
        });
    };
    const auto failure = music::Engine::shared().start(std::move(options));
    if (!failure.empty()) {
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"Music cannot start";
        alert.informativeText = @(failure.c_str()) ?: @"";
        [alert runModal];
        [NSApp terminate:nil];
        return;
    }

    const NSRect frame = NSMakeRect(0, 0, 1244, 760);
    _window = [[NSWindow alloc] initWithContentRect:frame
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"Music";
    _window.contentMinSize = NSMakeSize(360, 480);
    _window.releasedWhenClosed = NO;
    const auto app = music::makeApp();
    // The buttons at the top touch neither the title bar nor the edge of the sidebar, which begins at 10.
    app->setAdditionalSafeAreaInsets({20, 0, 0, 0});
    _window.contentView = [[MorphglassHostView alloc] initWithFrame:frame rootViewController:app];
    [_window center];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return YES;
}

- (void)applicationWillTerminate:(NSNotification *)notification {
    music::Engine::shared().stop();
}

@end

int main() {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        __attribute__((objc_precise_lifetime)) MusicAppDelegate *delegate = [MusicAppDelegate new];
        NSApp.delegate = delegate;
        [NSApp run];
    }
    return 0;
}
