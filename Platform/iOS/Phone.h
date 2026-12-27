#pragma once

#import <UIKit/UIKit.h>
#include "MusicEngine.h"

// What the engine asks of the phone's player, from any thread.
void phoneLoad(void *context, const MusicSong *song);
void phoneOrder(void *context, int32_t what, int64_t number);
// Shows Spotify's own page over `front`.
void phoneSignIn(UIViewController *front);
// What the lock screen shows as tall as it lets it: the cover as the player has it, melting into its color. Gives a
// video of it, which is what the system takes, and the picture; both nil when they cannot be made.
void phoneFilm(UIImage *cover, void (^done)(NSURL *file, UIImage *picture));
