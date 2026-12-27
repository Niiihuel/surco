#pragma once

#import "MorphglassHostView.h"

// Morphglass' view with the system's text input, which it does not ask for itself on Apple's systems.
// shortcut: take it out once Morphglass has it.
@interface MusicHostView : MorphglassHostView <NSTextInputClient>
@end
