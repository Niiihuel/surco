#pragma once

#import "MorphglassHostView.h"

// Morphglass' view with the system's keyboard, which it does not ask for itself on Apple's systems.
// shortcut: only for its text fields; take it out once Morphglass has it.
@interface MusicHostView : MorphglassHostView <UITextFieldDelegate>
@end
