#import <AVFoundation/AVFoundation.h>
#import <PhotosUI/PhotosUI.h>
#import <QuartzCore/QuartzCore.h>
#import <UIKit/UIKit.h>
#include <stdlib.h>
#include <string.h>
#import "gpui_ios.h"

static UIViewController *SurcoTopController(void) {
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if ([scene isKindOfClass:UIWindowScene.class]) {
            UIWindowScene *windowScene = (UIWindowScene *)scene;
            window = windowScene.keyWindow ?: windowScene.windows.firstObject;
            if (window) break;
        }
    }
    if (!window) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        window = UIApplication.sharedApplication.keyWindow ?: UIApplication.sharedApplication.windows.firstObject;
#pragma clang diagnostic pop
    }
    UIViewController *top = window.rootViewController;
    while (top.presentedViewController) {
        top = top.presentedViewController;
    }
    return top;
}

void surco_ios_log(const char *message) {
    @autoreleasepool {
        NSLog(@"%s", message ?: "");
    }
}

void surco_ios_free(uint8_t *ptr) {
    free(ptr);
}

int surco_ios_share(const char *text) {
    if (!text) return 0;
    @autoreleasepool {
        NSString *sharedText = [NSString stringWithUTF8String:text];
        if (!sharedText) return 0;
        void (^present)(void) = ^{
            UIViewController *top = SurcoTopController();
            if (!top) return;
            UIActivityViewController *controller = [[UIActivityViewController alloc] initWithActivityItems:@[sharedText] applicationActivities:nil];
            UIPopoverPresentationController *popover = controller.popoverPresentationController;
            if (popover) {
                popover.sourceView = top.view;
                popover.sourceRect = CGRectMake(CGRectGetMidX(top.view.bounds), CGRectGetMidY(top.view.bounds), 1.0, 1.0);
                popover.permittedArrowDirections = 0;
            }
            [top presentViewController:controller animated:YES completion:nil];
        };
        if ([NSThread isMainThread]) {
            present();
        } else {
            dispatch_async(dispatch_get_main_queue(), present);
        }
        return 1;
    }
}

@interface SurcoPhotoPicker : NSObject <PHPickerViewControllerDelegate, UIImagePickerControllerDelegate, UINavigationControllerDelegate, UIAdaptivePresentationControllerDelegate>
@property (nonatomic, strong) dispatch_semaphore_t done;
@property (nonatomic, strong) NSData *data;
@end

static SurcoPhotoPicker *SurcoActivePicker = nil;

@implementation SurcoPhotoPicker {
    BOOL _finished;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _done = dispatch_semaphore_create(0);
    }
    return self;
}

- (void)finish:(NSData *)data {
    BOOL signal = NO;
    @synchronized (self) {
        if (!_finished) {
            _finished = YES;
            _data = data;
            signal = YES;
        }
    }
    if (signal) {
        dispatch_semaphore_signal(self.done);
        dispatch_async(dispatch_get_main_queue(), ^{
            if (SurcoActivePicker == self) {
                SurcoActivePicker = nil;
            }
        });
    }
}

- (void)presentGallery {
    UIViewController *top = SurcoTopController();
    if (!top) {
        [self finish:nil];
        return;
    }
    PHPickerConfiguration *configuration = [PHPickerConfiguration new];
    configuration.filter = PHPickerFilter.imagesFilter;
    configuration.selectionLimit = 1;
    PHPickerViewController *picker = [[PHPickerViewController alloc] initWithConfiguration:configuration];
    picker.delegate = self;
    picker.presentationController.delegate = self;
    [top presentViewController:picker animated:YES completion:nil];
}

- (void)presentCamera {
    if (![UIImagePickerController isSourceTypeAvailable:UIImagePickerControllerSourceTypeCamera]) {
        [self finish:nil];
        return;
    }
    void (^openCamera)(void) = ^{
        UIViewController *top = SurcoTopController();
        if (!top) {
            [self finish:nil];
            return;
        }
        UIImagePickerController *picker = [UIImagePickerController new];
        picker.sourceType = UIImagePickerControllerSourceTypeCamera;
        picker.delegate = self;
        picker.presentationController.delegate = self;
        [top presentViewController:picker animated:YES completion:nil];
    };
    AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
    if (status == AVAuthorizationStatusAuthorized) {
        openCamera();
    } else if (status == AVAuthorizationStatusNotDetermined) {
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
            dispatch_async(dispatch_get_main_queue(), ^{
                if (granted) {
                    openCamera();
                } else {
                    [self finish:nil];
                }
            });
        }];
    } else {
        [self finish:nil];
    }
}

- (void)picker:(PHPickerViewController *)picker didFinishPicking:(NSArray<PHPickerResult *> *)results {
    [picker dismissViewControllerAnimated:YES completion:nil];
    NSItemProvider *provider = results.firstObject.itemProvider;
    if (!provider || ![provider canLoadObjectOfClass:UIImage.class]) {
        [self finish:nil];
        return;
    }
    [provider loadObjectOfClass:UIImage.class completionHandler:^(__kindof id<NSItemProviderReading> object, NSError *error) {
        UIImage *image = [object isKindOfClass:UIImage.class] ? object : nil;
        [self finish:(image ? UIImageJPEGRepresentation(image, 0.9) : nil)];
    }];
}

- (void)imagePickerController:(UIImagePickerController *)picker didFinishPickingMediaWithInfo:(NSDictionary<UIImagePickerControllerInfoKey, id> *)info {
    [picker dismissViewControllerAnimated:YES completion:nil];
    UIImage *image = info[UIImagePickerControllerOriginalImage];
    [self finish:(image ? UIImageJPEGRepresentation(image, 0.9) : nil)];
}

- (void)imagePickerControllerDidCancel:(UIImagePickerController *)picker {
    [picker dismissViewControllerAnimated:YES completion:nil];
    [self finish:nil];
}

- (void)presentationControllerDidDismiss:(UIPresentationController *)presentationController {
    [self finish:nil];
}

@end

uint8_t *surco_ios_pick_picture(int camera, size_t *length) {
    if (length) *length = 0;
    if (!length || [NSThread isMainThread]) return NULL;
    @autoreleasepool {
        SurcoPhotoPicker *picker = [SurcoPhotoPicker new];
        dispatch_async(dispatch_get_main_queue(), ^{
            if (SurcoActivePicker) {
                [picker finish:nil];
                return;
            }
            SurcoActivePicker = picker;
            if (camera) {
                [picker presentCamera];
            } else {
                [picker presentGallery];
            }
        });
        dispatch_semaphore_wait(picker.done, DISPATCH_TIME_FOREVER);
        NSData *data = picker.data;
        if (data.length == 0) return NULL;
        uint8_t *bytes = malloc(data.length);
        if (!bytes) return NULL;
        memcpy(bytes, data.bytes, data.length);
        *length = data.length;
        return bytes;
    }
}

@interface SurcoAppDelegate : UIResponder <UIApplicationDelegate>
@property (nonatomic, strong) UIWindow *window;
@property (nonatomic, assign) void *gpuiApp;
@property (nonatomic, assign) void *gpuiWindow;
@property (nonatomic, strong) CADisplayLink *displayLink;
@end

static void SurcoResumeFrames(void *context) {
    SurcoAppDelegate *delegate = (__bridge SurcoAppDelegate *)context;
    if ([NSThread isMainThread]) {
        delegate.displayLink.paused = NO;
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            delegate.displayLink.paused = NO;
        });
    }
}

@implementation SurcoAppDelegate

- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)launchOptions {
    NSError *error = nil;
    NSURL *supportDir = [NSFileManager.defaultManager URLForDirectory:NSApplicationSupportDirectory
                                                           inDomain:NSUserDomainMask
                                                  appropriateForURL:nil
                                                             create:YES
                                                              error:&error];
    if (!supportDir) {
        NSLog(@"Surco could not resolve its data directory: %@", error);
        return NO;
    }
    NSURL *offlineDir = [supportDir URLByAppendingPathComponent:@"offline" isDirectory:YES];
    [NSFileManager.defaultManager createDirectoryAtURL:offlineDir withIntermediateDirectories:YES attributes:nil error:nil];
    [offlineDir setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];

    self.gpuiApp = surco_ios_start(supportDir.fileSystemRepresentation);
    self.gpuiWindow = gpui_ios_get_window();
    if (self.gpuiWindow) {
        self.displayLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(renderFrame)];
        [self.displayLink addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
        gpui_ios_set_frame_waker(self.gpuiWindow, SurcoResumeFrames, (__bridge void *)self);
    }

    NSURL *launchURL = launchOptions[UIApplicationLaunchOptionsURLKey];
    if ([launchURL isKindOfClass:NSURL.class] && launchURL.absoluteString.length > 0) {
        gpui_ios_handle_open_url((__bridge void *)launchURL.absoluteString);
    }
    return YES;
}

- (void)renderFrame {
    if (self.gpuiWindow && !gpui_ios_request_frame(self.gpuiWindow)) {
        self.displayLink.paused = YES;
    }
}

- (void)applicationWillEnterForeground:(UIApplication *)application {
    gpui_ios_will_enter_foreground(self.gpuiApp);
    if (!self.displayLink && self.gpuiWindow) {
        self.displayLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(renderFrame)];
        [self.displayLink addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
        gpui_ios_set_frame_waker(self.gpuiWindow, SurcoResumeFrames, (__bridge void *)self);
    }
}

- (void)applicationDidBecomeActive:(UIApplication *)application {
    gpui_ios_did_become_active(self.gpuiApp);
}

- (void)applicationWillResignActive:(UIApplication *)application {
    gpui_ios_will_resign_active(self.gpuiApp);
}

- (void)applicationDidEnterBackground:(UIApplication *)application {
    gpui_ios_did_enter_background(self.gpuiApp);
    if (self.displayLink) {
        [self.displayLink invalidate];
        self.displayLink = nil;
    }
}

- (BOOL)application:(UIApplication *)application openURL:(NSURL *)url options:(NSDictionary<UIApplicationOpenURLOptionsKey, id> *)options {
    if (url.absoluteString.length > 0) {
        gpui_ios_handle_open_url((__bridge void *)url.absoluteString);
    }
    return YES;
}

- (void)applicationWillTerminate:(UIApplication *)application {
    if (self.displayLink) {
        [self.displayLink invalidate];
        self.displayLink = nil;
    }
    gpui_ios_will_terminate(self.gpuiApp);
}

@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([SurcoAppDelegate class]));
    }
}
