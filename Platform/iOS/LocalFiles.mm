#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#import "Phone.h"
#include "Actions.h"
#include "Engine.h"

namespace {

bool isSupportedAsset(NSString *filename) {
    NSString *ext = filename.pathExtension.lowercaseString;
    if (ext.length == 0) return NO;
    static NSSet<NSString *> *allowed = [NSSet setWithArray:@[
        @"flac", @"mp3", @"m4a", @"mp4", @"aac", @"ogg", @"oga", @"opus",
        @"wav", @"aif", @"aiff", @"webm", @"mka", @"caf", @"lrc", @"m3u", @"m3u8",
        @"jpg", @"jpeg", @"png", @"webp",
    ]];
    return [allowed containsObject:ext];
}

NSURL *uniqueDestination(NSURL *dir, NSString *name) {
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *clean = [[name lastPathComponent] stringByReplacingOccurrencesOfString:@"/" withString:@"_"];
    if (clean.length == 0 || [clean isEqualToString:@"."] || [clean isEqualToString:@".."]) clean = @"track";
    NSURL *target = [dir URLByAppendingPathComponent:clean];
    if (![fm fileExistsAtPath:target.path]) return target;
    NSString *stem = clean.stringByDeletingPathExtension;
    NSString *ext = clean.pathExtension;
    for (int n = 2; n < 10000; ++n) {
        NSString *candidate = ext.length > 0
                                  ? [NSString stringWithFormat:@"%@ (%d).%@", stem, n, ext]
                                  : [NSString stringWithFormat:@"%@ (%d)", stem, n];
        target = [dir URLByAppendingPathComponent:candidate];
        if (![fm fileExistsAtPath:target.path]) return target;
    }
    return target;
}

NSURL *managedLocalDirectory() {
    const std::string &dataDir = music::Engine::shared().dataDirectory();
    NSURL *dir = [[NSURL fileURLWithPath:@(dataDir.c_str())] URLByAppendingPathComponent:@"local" isDirectory:YES];
    [NSFileManager.defaultManager createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil];
    return dir;
}

void copyFolderContents(NSURL *sourceDir, NSURL *destDir) {
    NSFileManager *fm = NSFileManager.defaultManager;
    [fm createDirectoryAtURL:destDir withIntermediateDirectories:YES attributes:nil error:nil];
    NSString *basePath = sourceDir.URLByStandardizingPath.path;
    NSDirectoryEnumerator<NSURL *> *enumerator =
        [fm enumeratorAtURL:sourceDir
            includingPropertiesForKeys:@[ NSURLIsDirectoryKey ]
                               options:NSDirectoryEnumerationSkipsHiddenFiles
                          errorHandler:nil];
    for (NSURL *item in enumerator) {
        NSNumber *isDir = nil;
        [item getResourceValue:&isDir forKey:NSURLIsDirectoryKey error:nil];
        if (isDir.boolValue) continue;
        if (!isSupportedAsset(item.lastPathComponent)) continue;
        NSString *itemPath = item.URLByStandardizingPath.path;
        NSString *rel = [itemPath hasPrefix:basePath] ? [itemPath substringFromIndex:basePath.length] : item.lastPathComponent;
        if ([rel hasPrefix:@"/"]) rel = [rel substringFromIndex:1];
        NSURL *parent = [[destDir URLByAppendingPathComponent:rel] URLByDeletingLastPathComponent];
        [fm createDirectoryAtURL:parent withIntermediateDirectories:YES attributes:nil error:nil];
        NSURL *target = uniqueDestination(parent, item.lastPathComponent);
        [fm copyItemAtURL:item toURL:target error:nil];
    }
}

} // namespace

@interface LocalMusicPicker : NSObject <UIDocumentPickerDelegate>
@end

@implementation LocalMusicPicker

+ (LocalMusicPicker *)only {
    static LocalMusicPicker *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [LocalMusicPicker new]; });
    return only;
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    if (urls.count == 0) return;
    NSURL *managed = managedLocalDirectory();
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      NSFileManager *fm = NSFileManager.defaultManager;
      std::vector<std::string> imported;
      for (NSURL *url in urls) {
          const BOOL scoped = [url startAccessingSecurityScopedResource];
          NSNumber *isDir = nil;
          [url getResourceValue:&isDir forKey:NSURLIsDirectoryKey error:nil];
          if (isDir.boolValue) {
              NSURL *dest = uniqueDestination(managed, url.lastPathComponent ?: @"Music");
              copyFolderContents(url, dest);
              if (const char *path = dest.fileSystemRepresentation) imported.emplace_back(path);
          } else {
              NSURL *dest = uniqueDestination(managed, url.lastPathComponent ?: @"track");
              NSError *error = nil;
              if ([fm copyItemAtURL:url toURL:dest error:&error]) {
                  if (const char *path = dest.fileSystemRepresentation) imported.emplace_back(path);
              } else {
                  NSLog(@"local audio import: %@", error);
              }
          }
          if (scoped) [url stopAccessingSecurityScopedResource];
      }
      if (!imported.empty()) {
          dispatch_async(dispatch_get_main_queue(), ^{ music::importLocal(imported); });
      }
    });
}

@end

void phonePickLocalFiles(UIViewController *front) {
    if (!front) return;
    NSMutableArray<UTType *> *types = [NSMutableArray arrayWithObject:UTTypeAudio];
    for (NSString *ext in @[ @"flac", @"opus", @"ogg", @"oga", @"mka", @"webm", @"caf", @"m3u", @"m3u8" ]) {
        UTType *type = [UTType typeWithFilenameExtension:ext];
        if (type) [types addObject:type];
    }
    UIDocumentPickerViewController *picker =
        [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:types asCopy:YES];
    picker.allowsMultipleSelection = YES;
    picker.delegate = LocalMusicPicker.only;
    [front presentViewController:picker animated:YES completion:nil];
}

void phonePickLocalFolder(UIViewController *front) {
    if (!front) return;
    UIDocumentPickerViewController *picker =
        [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:@[ UTTypeFolder ]];
    picker.allowsMultipleSelection = NO;
    picker.delegate = LocalMusicPicker.only;
    [front presentViewController:picker animated:YES completion:nil];
}

@interface WidevineDevicePicker : NSObject <UIDocumentPickerDelegate>
@end

@implementation WidevineDevicePicker

+ (WidevineDevicePicker *)only {
    static WidevineDevicePicker *only;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ only = [WidevineDevicePicker new]; });
    return only;
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSURL *url = urls.firstObject;
    if (!url) return;
    const BOOL scoped = [url startAccessingSecurityScopedResource];
    NSString *temp = [NSTemporaryDirectory() stringByAppendingPathComponent:@"picked-device.wvd"];
    [NSFileManager.defaultManager removeItemAtPath:temp error:nil];
    NSError *error = nil;
    [NSFileManager.defaultManager copyItemAtURL:url toURL:[NSURL fileURLWithPath:temp] error:&error];
    if (scoped) [url stopAccessingSecurityScopedResource];
    dispatch_async(dispatch_get_main_queue(), ^{
        music::pickedWidevine(error ? std::string() : std::string(temp.UTF8String));
    });
}

- (void)documentPickerDidCancel:(UIDocumentPickerViewController *)controller {
    music::pickedWidevine("");
}

@end

void phonePickWidevineDevice(UIViewController *front) {
    if (!front) return;
    // .wvd has no registered UTI of its own: letting any file be picked beats greying it out in Files.
    UIDocumentPickerViewController *picker =
        [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:@[ UTTypeData ] asCopy:YES];
    picker.allowsMultipleSelection = NO;
    picker.delegate = WidevineDevicePicker.only;
    [front presentViewController:picker animated:YES completion:nil];
}
