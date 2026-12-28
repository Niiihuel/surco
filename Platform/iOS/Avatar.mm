#import <PhotosUI/PhotosUI.h>

#import "Phone.h"
#include "Actions.h"

/// The system's photos, of which the app only gets the one that is chosen.
@interface AvatarPicker : NSObject <PHPickerViewControllerDelegate>
@end

@implementation AvatarPicker

+ (AvatarPicker *)only {
    static AvatarPicker *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [AvatarPicker new]; });
    return only;
}

- (void)picker:(PHPickerViewController *)picker didFinishPicking:(NSArray<PHPickerResult *> *)results {
    [picker dismissViewControllerAnimated:YES completion:nil];
    NSItemProvider *chosen = results.firstObject.itemProvider;
    if (!chosen) return;
    [chosen loadObjectOfClass:UIImage.class completionHandler:^(UIImage *image, NSError *error) {
      // The middle of it, as large as Deezer shows one, and a JPEG whatever it was. Where it was taken stays here.
      const CGFloat side = 1000;
      const CGSize size = image.size;
      const CGFloat scale = side / MAX(1, MIN(size.width, size.height));
      UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat new];
      format.scale = 1;
      format.opaque = YES;
      UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:CGSizeMake(side, side) format:format];
      NSData *picture = !image ? nil : [renderer JPEGDataWithCompressionQuality:0.9 actions:^(UIGraphicsImageRendererContext *context) {
        const CGSize drawn = CGSizeMake(size.width * scale, size.height * scale);
        [image drawInRect:CGRectMake((side - drawn.width) / 2, (side - drawn.height) / 2, drawn.width, drawn.height)];
      }];
      NSString *file = [NSTemporaryDirectory() stringByAppendingPathComponent:@"avatar.jpg"];
      [NSFileManager.defaultManager removeItemAtPath:file error:nil];
      if (![picture writeToFile:file options:NSDataWritingAtomic error:&error]) NSLog(@"picture: %@", error);
      dispatch_async(dispatch_get_main_queue(), ^{ music::setAvatar(file.UTF8String); });
    }];
}

@end

void phonePickAvatar(UIViewController *front) {
    PHPickerConfiguration *configuration = [PHPickerConfiguration new];
    configuration.filter = PHPickerFilter.imagesFilter;
    PHPickerViewController *picker = [[PHPickerViewController alloc] initWithConfiguration:configuration];
    picker.delegate = AvatarPicker.only;
    [front presentViewController:picker animated:YES completion:nil];
}
