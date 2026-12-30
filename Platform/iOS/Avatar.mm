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
      // All of it, upright and no larger than is cut from, and a JPEG whatever it was. Where it was taken stays here.
      const CGSize size = image.size;
      const CGFloat scale = MIN(1, 2048 / MAX(1, MAX(size.width, size.height)));
      const CGSize drawn = CGSizeMake(MAX(1, round(size.width * scale)), MAX(1, round(size.height * scale)));
      UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat new];
      format.scale = 1;
      format.opaque = YES;
      UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:drawn format:format];
      NSData *picture = !image ? nil : [renderer JPEGDataWithCompressionQuality:0.9 actions:^(UIGraphicsImageRendererContext *context) {
        [image drawInRect:CGRectMake(0, 0, drawn.width, drawn.height)];
      }];
      NSString *file = [NSTemporaryDirectory() stringByAppendingPathComponent:@"avatar.jpg"];
      [NSFileManager.defaultManager removeItemAtPath:file error:nil];
      if (![picture writeToFile:file options:NSDataWritingAtomic error:&error]) NSLog(@"picture: %@", error);
      dispatch_async(dispatch_get_main_queue(), ^{ music::pickedPicture(file.UTF8String); });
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
