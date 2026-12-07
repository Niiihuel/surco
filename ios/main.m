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

static void SurcoShareItem(id item) {
    void (^present)(void) = ^{
        UIViewController *top = SurcoTopController();
        if (!top) return;
        UIActivityViewController *controller = [[UIActivityViewController alloc] initWithActivityItems:@[item] applicationActivities:nil];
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
}

int surco_ios_share(const char *text) {
    if (!text) return 0;
    @autoreleasepool {
        NSString *item = [NSString stringWithUTF8String:text];
        if (!item) return 0;
        SurcoShareItem(item);
        return 1;
    }
}

int surco_ios_share_image(const uint8_t *bytes, size_t length) {
    if (!bytes || length == 0) return 0;
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:bytes length:length];
        UIImage *item = [UIImage imageWithData:data];
        if (!item) return 0;
        SurcoShareItem(item);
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

@interface SurcoScannerController : UIViewController <AVCaptureMetadataOutputObjectsDelegate>
@end

@implementation SurcoScannerController {
    AVCaptureSession *_session;
    AVCaptureVideoPreviewLayer *_preview;
    CAShapeLayer *_dim;
    UIView *_frame;
    BOOL _handled;
}

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;

    NSError *error = nil;
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    AVCaptureDeviceInput *input = device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:&error] : nil;
    AVCaptureSession *session = [AVCaptureSession new];
    AVCaptureMetadataOutput *output = [AVCaptureMetadataOutput new];
    if (!input || ![session canAddInput:input] || ![session canAddOutput:output]) {
        NSLog(@"Surco could not set up the QR scanner: %@", error);
        dispatch_async(dispatch_get_main_queue(), ^{
            [self dismissViewControllerAnimated:NO completion:nil];
        });
        return;
    }
    [session addInput:input];
    [session addOutput:output];
    // The types must be set after the output has joined the session.
    output.metadataObjectTypes = @[AVMetadataObjectTypeQRCode];
    [output setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
    _session = session;

    AVCaptureVideoPreviewLayer *preview = [AVCaptureVideoPreviewLayer layerWithSession:session];
    preview.videoGravity = AVLayerVideoGravityResizeAspectFill;
    preview.frame = self.view.bounds;
    [self.view.layer addSublayer:preview];
    _preview = preview;

    // Dim layer sits above the preview layer; subviews added below always draw above both layers.
    _dim = [CAShapeLayer layer];
    _dim.fillRule = kCAFillRuleEvenOdd;
    _dim.fillColor = [UIColor colorWithWhite:0 alpha:0.55].CGColor;
    [self.view.layer addSublayer:_dim];

    // The scan frame is a plain bordered view; its hole in the dim layer is cut in viewDidLayoutSubviews.
    _frame = [UIView new];
    _frame.translatesAutoresizingMaskIntoConstraints = NO;
    _frame.layer.borderColor = UIColor.whiteColor.CGColor;
    _frame.layer.borderWidth = 2;
    _frame.layer.cornerRadius = 12;
    [self.view addSubview:_frame];

    UIImageView *wave = [[UIImageView alloc] initWithImage:[UIImage systemImageNamed:@"waveform" withConfiguration:[UIImageSymbolConfiguration configurationWithPointSize:36]]];
    wave.translatesAutoresizingMaskIntoConstraints = NO;
    wave.tintColor = UIColor.whiteColor;
    [self.view addSubview:wave];

    UILabel *label = [UILabel new];
    label.translatesAutoresizingMaskIntoConstraints = NO;
    label.text = @"Apuntá la cámara al código de Surco.";
    label.textColor = UIColor.whiteColor;
    label.font = [UIFont boldSystemFontOfSize:17];
    label.textAlignment = NSTextAlignmentCenter;
    label.numberOfLines = 0;
    label.preferredMaxLayoutWidth = 280;
    [self.view addSubview:label];

    UIButton *typeButton = [UIButton buttonWithType:UIButtonTypeSystem];
    typeButton.translatesAutoresizingMaskIntoConstraints = NO;
    [typeButton setTitle:@"Escribir el código" forState:UIControlStateNormal];
    [typeButton setTitleColor:UIColor.whiteColor forState:UIControlStateNormal];
    typeButton.tintColor = UIColor.whiteColor;
    typeButton.titleLabel.font = [UIFont boldSystemFontOfSize:15];
    [typeButton addTarget:self action:@selector(typeTapped) forControlEvents:UIControlEventTouchUpInside];
    [self.view addSubview:typeButton];

    UIButton *close = [UIButton buttonWithType:UIButtonTypeSystem];
    close.translatesAutoresizingMaskIntoConstraints = NO;
    [close setImage:[UIImage systemImageNamed:@"xmark" withConfiguration:[UIImageSymbolConfiguration configurationWithPointSize:20 weight:UIImageSymbolWeightMedium]] forState:UIControlStateNormal];
    close.tintColor = UIColor.whiteColor;
    [close addTarget:self action:@selector(closeTapped) forControlEvents:UIControlEventTouchUpInside];
    [self.view addSubview:close];

    // Frame width is min(view width - 96, 280): the 280 is breakable against the view-width bound.
    NSLayoutConstraint *frameWidth = [_frame.widthAnchor constraintEqualToConstant:280];
    frameWidth.priority = 999;
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [_frame.centerXAnchor constraintEqualToAnchor:self.view.centerXAnchor],
        // Center at 40% of the view height: the multiplier scales the view's bottom edge.
        [NSLayoutConstraint constraintWithItem:_frame attribute:NSLayoutAttributeCenterY relatedBy:NSLayoutRelationEqual toItem:self.view attribute:NSLayoutAttributeBottom multiplier:0.4 constant:0],
        [_frame.widthAnchor constraintLessThanOrEqualToAnchor:self.view.widthAnchor constant:-96],
        frameWidth,
        [_frame.heightAnchor constraintEqualToAnchor:_frame.widthAnchor multiplier:1.25],
        [wave.centerXAnchor constraintEqualToAnchor:self.view.centerXAnchor],
        [wave.topAnchor constraintEqualToAnchor:_frame.bottomAnchor constant:24],
        [label.centerXAnchor constraintEqualToAnchor:self.view.centerXAnchor],
        [label.topAnchor constraintEqualToAnchor:wave.bottomAnchor constant:16],
        [label.widthAnchor constraintLessThanOrEqualToConstant:280],
        [typeButton.centerXAnchor constraintEqualToAnchor:self.view.centerXAnchor],
        [typeButton.topAnchor constraintEqualToAnchor:label.bottomAnchor constant:20],
        [close.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:8],
        [close.topAnchor constraintEqualToAnchor:safe.topAnchor constant:8],
        [close.widthAnchor constraintEqualToConstant:44],
        [close.heightAnchor constraintEqualToConstant:44],
    ]];
}

// CALayer has no autoresizing on iOS: the preview and dim layers follow the view's size here.
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    if (!_dim) return;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _preview.frame = self.view.bounds;
    _dim.frame = self.view.bounds;
    UIBezierPath *path = [UIBezierPath bezierPathWithRect:self.view.bounds];
    [path appendPath:[UIBezierPath bezierPathWithRoundedRect:_frame.frame cornerRadius:12]];
    _dim.path = path.CGPath;
    [CATransaction commit];
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    AVCaptureSession *session = _session;
    if (!session) return;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        if (!session.running) [session startRunning];
    });
}

- (void)viewWillDisappear:(BOOL)animated {
    [super viewWillDisappear:animated];
    [self stopSession];
}

- (void)stopSession {
    AVCaptureSession *session = _session;
    if (!session) return;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        if (session.running) [session stopRunning];
    });
}

- (void)closeTapped {
    if (_handled) return;
    _handled = YES;
    [self stopSession];
    [self dismissViewControllerAnimated:YES completion:nil];
}

- (void)typeTapped {
    if (_handled) return;
    _handled = YES;
    [self stopSession];
    [self dismissViewControllerAnimated:YES completion:^{
        gpui_ios_handle_open_url((__bridge void *)@"surco://handoff/type");
    }];
}

- (void)captureOutput:(AVCaptureOutput *)output
didOutputMetadataObjects:(NSArray<__kindof AVMetadataObject *> *)metadataObjects
        fromConnection:(AVCaptureConnection *)connection {
    if (_handled) return;
    NSString *value = nil;
    for (AVMetadataObject *object in metadataObjects) {
        if (![object isKindOfClass:AVMetadataMachineReadableCodeObject.class]) continue;
        NSString *candidate = ((AVMetadataMachineReadableCodeObject *)object).stringValue;
        if ([candidate hasPrefix:@"surco://"]) {
            value = candidate;
            break;
        }
    }
    if (!value) return;

    _handled = YES;
    [[[UINotificationFeedbackGenerator alloc] init] notificationOccurred:UINotificationFeedbackTypeSuccess];
    [self stopSession];
    [self dismissViewControllerAnimated:YES completion:^{
        gpui_ios_handle_open_url((__bridge void *)value);
    }];
}

@end

static void SurcoPresentScanner(void) {
    UIViewController *top = SurcoTopController();
    if (!top || [top isKindOfClass:SurcoScannerController.class]) return;
    SurcoScannerController *scanner = [SurcoScannerController new];
    scanner.modalPresentationStyle = UIModalPresentationFullScreen;
    [top presentViewController:scanner animated:YES completion:nil];
}

static void SurcoPresentCameraDenied(void) {
    UIViewController *top = SurcoTopController();
    if (!top) return;
    UIAlertController *alert = [UIAlertController alertControllerWithTitle:@"Cámara desactivada"
                                                                   message:@"Permití la cámara para Surco en Ajustes para escanear el código."
                                                            preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"Ajustes"
                                              style:UIAlertActionStyleDefault
                                            handler:^(UIAlertAction *action) {
        NSURL *settings = [NSURL URLWithString:UIApplicationOpenSettingsURLString];
        [UIApplication.sharedApplication openURL:settings options:@{} completionHandler:nil];
    }]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancelar" style:UIAlertActionStyleCancel handler:nil]];
    [top presentViewController:alert animated:YES completion:nil];
}

void surco_ios_scan_code(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo]) {
            NSLog(@"Surco QR scanner: no camera on this device");
            return;
        }
        switch ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo]) {
            case AVAuthorizationStatusAuthorized:
                SurcoPresentScanner();
                break;
            case AVAuthorizationStatusNotDetermined:
                [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                        if (granted) {
                            SurcoPresentScanner();
                        } else {
                            SurcoPresentCameraDenied();
                        }
                    });
                }];
                break;
            default:
                SurcoPresentCameraDenied();
                break;
        }
    });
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
        NSNotificationCenter *notifications = NSNotificationCenter.defaultCenter;
        [notifications addObserver:self selector:@selector(keyboardFrameChanged:) name:UIKeyboardWillChangeFrameNotification object:nil];
        [notifications addObserver:self selector:@selector(keyboardFrameChanged:) name:UIKeyboardWillHideNotification object:nil];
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

- (void)keyboardFrameChanged:(NSNotification *)notification {
    UIWindow *window = SurcoTopController().view.window;
    CGFloat bottomInset = 0;
    NSValue *endFrame = notification.userInfo[UIKeyboardFrameEndUserInfoKey];
    if (window && endFrame && ![notification.name isEqualToString:UIKeyboardWillHideNotification]) {
        CGRect frame = [window convertRect:endFrame.CGRectValue fromCoordinateSpace:window.screen.coordinateSpace];
        CGRect overlap = CGRectIntersection(window.bounds, frame);
        if (!CGRectIsNull(overlap) &&
            CGRectGetMaxY(overlap) >= CGRectGetMaxY(window.bounds) - 1 &&
            CGRectGetWidth(overlap) >= CGRectGetWidth(window.bounds) - 1) {
            bottomInset = CGRectGetHeight(overlap);
        }
    }
    // UIKit can deliver this synchronously while GPUI changes the first responder.
    dispatch_async(dispatch_get_main_queue(), ^{
        surco_ios_keyboard_changed((float)bottomInset);
    });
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
