#import "Keyboard.h"
#include "Morphglass/Views/TextField/TextField.h"

@implementation MusicHostView {
    // The key that the system is making text of.
    NSEvent *_key;
    // Of an accent that waits for its letter, or of an input method.
    NSRange _marked;
}

- (std::shared_ptr<morphglass::TextField>)field {
    return std::dynamic_pointer_cast<morphglass::TextField>(self.windowScene->textInput());
}

- (void)keyDown:(NSEvent *)event {
    if (!self.field || event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl)) {
        [super keyDown:event];
        return;
    }
    _key = event;
    [self interpretKeyEvents:@[ event ]];
    _key = nil;
}

// An arrow, Return or another key without text.
- (void)doCommandBySelector:(SEL)command {
    if (_key) {
        [super keyDown:_key];
    }
}

- (void)insertText:(id)text replacementRange:(NSRange)range {
    if (const auto field = self.field) {
        if (range.location != NSNotFound) {
            // The letter that was held, by the one that was chosen.
            field->setSelectedTextRange({range.location, range.length});
        }
        NSString *plain = [text isKindOfClass:NSAttributedString.class] ? [text string] : text;
        field->insertText(plain.UTF8String ?: "");
    }
}

- (void)setMarkedText:(id)text selectedRange:(NSRange)selected replacementRange:(NSRange)range {
    if (const auto field = self.field) {
        NSString *plain = [text isKindOfClass:NSAttributedString.class] ? [text string] : text;
        field->setMarkedText(plain.UTF8String ?: "", {selected.location, selected.length});
        _marked = NSMakeRange(field->selectedTextRange().location - selected.location, plain.length);
    }
}

- (void)unmarkText {
    if (const auto field = self.field) {
        field->unmarkText();
    }
}

- (BOOL)hasMarkedText {
    const auto field = self.field;
    return field && field->hasMarkedText();
}

- (NSRange)markedRange {
    return self.hasMarkedText ? _marked : NSMakeRange(NSNotFound, 0);
}

- (NSRange)selectedRange {
    const auto field = self.field;
    if (!field) {
        return NSMakeRange(NSNotFound, 0);
    }
    const auto range = field->selectedTextRange();
    return NSMakeRange(range.location, range.length);
}

- (NSArray<NSAttributedStringKey> *)validAttributesForMarkedText {
    return @[];
}

- (NSAttributedString *)attributedSubstringForProposedRange:(NSRange)range actualRange:(NSRangePointer)actual {
    const auto field = self.field;
    NSString *text = field ? @(field->text().c_str()) : nil;
    const NSRange there = NSIntersectionRange(range, NSMakeRange(0, text.length));
    if (!there.length) {
        return nil;
    }
    if (actual) {
        *actual = there;
    }
    return [[NSAttributedString alloc] initWithString:[text substringWithRange:there]];
}

- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actual {
    const auto field = self.field;
    if (!field) {
        return NSZeroRect;
    }
    const auto caret = field->caretRect();
    const NSRect here = NSMakeRect(caret.origin.x, caret.origin.y, caret.size.width, caret.size.height);
    return [self.window convertRectToScreen:[self convertRect:here toView:nil]];
}

- (NSUInteger)characterIndexForPoint:(NSPoint)point {
    return NSNotFound;
}

@end
