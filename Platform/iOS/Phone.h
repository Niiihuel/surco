#pragma once

#import <UIKit/UIKit.h>
#include "MusicEngine.h"

// What the engine asks of the web view where Deezer plays, from any thread.
void phoneOpen(void *context, const MusicSite *site);
void phoneRun(void *context, const char *code);
// Shows Deezer's own page over `front`.
void phoneSignIn(UIViewController *front);
