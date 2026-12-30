#pragma once

#import <UIKit/UIKit.h>
#include "MusicEngine.h"

// What the engine asks of the web view where the songs play, from any thread.
void phoneOpen(void *context, const MusicSite *site);
void phoneRun(void *context, const char *code);
// Shows the login page of `service` over `front`, opening `url` where the service gives one.
void phoneSignIn(UIViewController *front, NSString *service, NSString *url);
// Shows the photos over `front`, for the picture of the account.
void phonePickAvatar(UIViewController *front);
// Shows the system document picker over `front` to import offline audio files or folders.
void phonePickLocalFiles(UIViewController *front);
void phonePickLocalFolder(UIViewController *front);
// Shows the system document picker over `front` to choose a Widevine device (.wvd) file.
void phonePickWidevineDevice(UIViewController *front);
// Prepares iOS audio session and lock-screen observation for offline local playback.
void phonePrepareSound();
// Shows the system's list of AirPlay, unless nothing was played yet.
bool phoneRoutes();
