#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import "MorphglassHostView.h"
#include "Actions.h"
#include "App.h"
#include "Engine.h"
#include "Settings.h"
#include "Updates.h"
#include "Words.h"

@interface MusicAppDelegate : NSObject <NSApplicationDelegate>
@end

@implementation MusicAppDelegate {
    NSWindow *_window;
    // What opens once this closes.
    NSString *_next;
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    const std::string language = NSLocale.preferredLanguages.firstObject.UTF8String ?: "";
    music::setLanguage(language);
    NSMenu *menu = [NSMenu new];
    NSMenuItem *item = [NSMenuItem new];
    item.submenu = [[NSMenu alloc] initWithTitle:@"Surco"];
    [item.submenu addItemWithTitle:@(music::tr("Check for Updates…")) action:@selector(checkForUpdates:) keyEquivalent:@""];
    [item.submenu addItem:NSMenuItem.separatorItem];
    [item.submenu addItemWithTitle:@(music::tr("Settings…")) action:@selector(showSettings:) keyEquivalent:@","];
    [item.submenu addItem:NSMenuItem.separatorItem];
    [item.submenu addItemWithTitle:@(music::tr("Quit Surco")) action:@selector(terminate:) keyEquivalent:@"q"];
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
    options.translation = language;
    options.dispatch = [](std::function<void()> work) {
        dispatch_async(dispatch_get_main_queue(), ^{
          work();
        });
    };
    options.pickAvatar = [self] {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.allowedContentTypes = @[ UTTypeJPEG, UTTypePNG ];
        [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
          if (response == NSModalResponseOK) music::pickedPicture(panel.URL.fileSystemRepresentation);
        }];
    };
    options.pickLocalFiles = [self] {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.allowsMultipleSelection = YES;
        panel.canChooseFiles = YES;
        panel.canChooseDirectories = NO;
        NSMutableArray<UTType *> *types = [NSMutableArray arrayWithObject:UTTypeAudio];
        for (NSString *ext in @[ @"flac", @"opus", @"ogg", @"oga", @"mka", @"webm", @"caf", @"m3u", @"m3u8" ]) {
            UTType *type = [UTType typeWithFilenameExtension:ext];
            if (type) [types addObject:type];
        }
        panel.allowedContentTypes = types;
        [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
          if (response != NSModalResponseOK) return;
          std::vector<std::string> paths;
          for (NSURL *url in panel.URLs) {
              if (const char *path = url.fileSystemRepresentation) paths.emplace_back(path);
          }
          music::importLocal(paths);
        }];
    };
    options.pickLocalFolder = [self] {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.allowsMultipleSelection = YES;
        panel.canChooseFiles = NO;
        panel.canChooseDirectories = YES;
        [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
          if (response != NSModalResponseOK) return;
          std::vector<std::string> paths;
          for (NSURL *url in panel.URLs) {
              if (const char *path = url.fileSystemRepresentation) paths.emplace_back(path);
          }
          music::importLocal(paths);
        }];
    };
    options.pickWidevineDevice = [self] {
        NSOpenPanel *panel = [NSOpenPanel openPanel];
        panel.allowsMultipleSelection = NO;
        panel.canChooseFiles = YES;
        panel.canChooseDirectories = NO;
        [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
          if (response != NSModalResponseOK || !panel.URL) {
              music::pickedWidevine("");
              return;
          }
          music::pickedWidevine(panel.URL.fileSystemRepresentation);
        }];
    };
    options.restart = [self](const std::string &program) {
        _next = @(program.c_str());
        [NSApp terminate:nil];
    };
    options.appearance = [](morphglass::UserInterfaceStyle style) {
        const BOOL dark = style == morphglass::UserInterfaceStyle::Dark;
        NSApp.appearance = style == morphglass::UserInterfaceStyle::Unspecified
                               ? nil
                               : [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    };
    const auto failure = music::Engine::shared().start(std::move(options));
    if (!failure.empty()) {
        NSAlert *alert = [NSAlert new];
        alert.messageText = @(music::tr("Surco cannot start"));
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
    _window.title = @"Surco";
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
    if (_next) {
        [NSTask launchedTaskWithExecutableURL:[NSURL fileURLWithPath:@"/usr/bin/open"]
                                    arguments:@[ @"-n", _next ]
                                        error:nil
                           terminationHandler:nil];
    }
}

- (void)showSettings:(id)sender {
    music::showSettings();
}

- (void)checkForUpdates:(id)sender {
    music::showUpdate();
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
