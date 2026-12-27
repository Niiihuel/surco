#import <AVFoundation/AVFoundation.h>
#import "Phone.h"
#include "Artwork.h"

// Three wide and four tall, which is what the system asks for.
static constexpr size_t filmWidth = 720;
static constexpr size_t filmHeight = 960;

// A file nobody has yet. Those of the last time the app ran are of no use, so they go first.
static NSURL *freshFile() {
    static NSURL *folder;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      folder = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:@"films"]
                          isDirectory:YES];
      [NSFileManager.defaultManager removeItemAtURL:folder error:nil];
      [NSFileManager.defaultManager createDirectoryAtURL:folder
                             withIntermediateDirectories:YES
                                              attributes:nil
                                                   error:nil];
    });
    return [folder URLByAppendingPathComponent:[NSUUID.UUID.UUIDString stringByAppendingString:@".mp4"]];
}

// Over pixels in BGRA.
static CGContextRef contextOver(void *pixels, size_t height, size_t stride) {
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef context = CGBitmapContextCreate(
        pixels, filmWidth, height, 8, stride, space,
        (CGBitmapInfo)kCGBitmapByteOrder32Little | (CGBitmapInfo)kCGImageAlphaPremultipliedFirst
    );
    CGColorSpaceRelease(space);
    return context;
}

// Two seconds of a picture.
static void hold(const std::vector<uint8_t> &picture, void (^done)(NSURL *)) {
    NSURL *file = freshFile();
    AVAssetWriter *writer = [AVAssetWriter assetWriterWithURL:file fileType:AVFileTypeMPEG4 error:nil];
    AVAssetWriterInput *input = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo
                                                                   outputSettings:@{
                                                                       AVVideoCodecKey : AVVideoCodecTypeH264,
                                                                       AVVideoWidthKey : @(filmWidth),
                                                                       AVVideoHeightKey : @(filmHeight),
                                                                   }];
    AVAssetWriterInputPixelBufferAdaptor *frames = [AVAssetWriterInputPixelBufferAdaptor
        assetWriterInputPixelBufferAdaptorWithAssetWriterInput:input
                                   sourcePixelBufferAttributes:@{
                                       (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                       (id)kCVPixelBufferWidthKey : @(filmWidth),
                                       (id)kCVPixelBufferHeightKey : @(filmHeight),
                                   }];
    CVPixelBufferRef pixels = NULL;
    if (writer && [writer canAddInput:input]) {
        [writer addInput:input];
        if ([writer startWriting]) {
            [writer startSessionAtSourceTime:kCMTimeZero];
            CVPixelBufferPoolCreatePixelBuffer(NULL, frames.pixelBufferPool, &pixels);
        }
    }
    if (!pixels) {
        NSLog(@"film: %@", writer.error);
        done(nil);
        return;
    }
    CVPixelBufferLockBaseAddress(pixels, 0);
    auto *rows = static_cast<uint8_t *>(CVPixelBufferGetBaseAddress(pixels));
    for (size_t y = 0; y < filmHeight; ++y) {
        std::copy_n(picture.data() + y * filmWidth * 4, filmWidth * 4, rows + y * CVPixelBufferGetBytesPerRow(pixels));
    }
    CVPixelBufferUnlockBaseAddress(pixels, 0);
    __block int64_t at = 0;
    [input requestMediaDataWhenReadyOnQueue:dispatch_get_global_queue(QOS_CLASS_UTILITY, 0)
                                 usingBlock:^{
                                   while (input.readyForMoreMediaData && at < 3) {
                                       const BOOL added = [frames appendPixelBuffer:pixels
                                                               withPresentationTime:CMTimeMake(at, 1)];
                                       at = added ? at + 1 : 3;
                                   }
                                   if (at < 3) {
                                       return;
                                   }
                                   [input markAsFinished];
                                   CVPixelBufferRelease(pixels);
                                   [writer finishWritingWithCompletionHandler:^{
                                     const BOOL whole = writer.status == AVAssetWriterStatusCompleted;
                                     if (!whole) {
                                         NSLog(@"film: %@", writer.error);
                                     }
                                     done(whole ? file : nil);
                                   }];
                                 }];
}

void phoneFilm(UIImage *cover, void (^done)(NSURL *, UIImage *)) {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
      std::vector<uint8_t> pixels(filmWidth * filmWidth * 4);
      CGContextRef context = contextOver(pixels.data(), filmWidth, filmWidth * 4);
      CGContextSetInterpolationQuality(context, kCGInterpolationHigh);
      CGContextDrawImage(context, CGRectMake(0, 0, filmWidth, filmWidth), cover.CGImage);
      CGContextRelease(context);
      auto melted = music::meltedPicture(pixels, filmWidth, filmHeight);
      context = contextOver(melted.data(), filmHeight, filmWidth * 4);
      CGImageRef image = CGBitmapContextCreateImage(context);
      CGContextRelease(context);
      UIImage *picture = [UIImage imageWithCGImage:image];
      CGImageRelease(image);
      hold(melted, ^(NSURL *file) {
        dispatch_async(dispatch_get_main_queue(), ^{
          done(file, file ? picture : nil);
        });
      });
    });
}
