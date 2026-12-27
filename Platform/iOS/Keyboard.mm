#import "Keyboard.h"
#include "Morphglass/Views/SearchTextField/SearchTextField.h"

using morphglass::TextField;

@implementation MusicHostView {
    // Out of sight, it has the keyboard: what is typed, corrected or dictated in it goes to the field that is edited.
    UITextField *_typed;
    std::weak_ptr<TextField> _edited;
    BOOL _copies;
}

- (instancetype)initWithFrame:(CGRect)frame
           rootViewController:(std::shared_ptr<morphglass::ViewController>)controller {
    if (self = [super initWithFrame:frame rootViewController:controller]) {
        _typed = [UITextField new];
        _typed.hidden = YES;
        _typed.delegate = self;
        [_typed addTarget:self action:@selector(textChanged) forControlEvents:UIControlEventEditingChanged];
        [self addSubview:_typed];
    }
    return self;
}

- (void)renderIfNeeded {
    [self followField];
    [super renderIfNeeded];
}

- (void)followField {
    const auto scene = self.windowScene;
    const auto field = std::dynamic_pointer_cast<TextField>(scene ? scene->textInput() : nullptr);
    const bool another = field != _edited.lock();
    _edited = field;
    if (!field) {
        if (_typed.isFirstResponder) {
            [_typed resignFirstResponder];
        }
        return;
    }
    _copies = YES;
    NSString *text = @(field->text().c_str()) ?: @"";
    if (![_typed.text isEqualToString:text]) {
        _typed.text = text;
    }
    const auto chosen = field->selectedTextRange();
    const NSRange range = NSMakeRange(chosen.location, chosen.length);
    if (!_typed.markedTextRange && !NSEqualRanges(range, self.chosen)) {
        UITextPosition *start = [_typed positionFromPosition:_typed.beginningOfDocument offset:range.location];
        UITextPosition *end = start ? [_typed positionFromPosition:start offset:range.length] : nil;
        if (end) {
            _typed.selectedTextRange = [_typed textRangeFromPosition:start toPosition:end];
        }
    }
    _copies = NO;
    if (another) {
        const bool searches = std::dynamic_pointer_cast<morphglass::SearchTextField>(field) != nullptr;
        _typed.secureTextEntry = field->isSecureTextEntry();
        _typed.returnKeyType = searches ? UIReturnKeySearch : UIReturnKeyDone;
        // An artist's name is not a mistake.
        _typed.autocorrectionType = searches ? UITextAutocorrectionTypeNo : UITextAutocorrectionTypeDefault;
        _typed.autocapitalizationType =
            searches ? UITextAutocapitalizationTypeNone : UITextAutocapitalizationTypeSentences;
        [_typed reloadInputViews];
        [_typed becomeFirstResponder];
    }
}

- (NSRange)chosen {
    UITextRange *range = _typed.selectedTextRange;
    if (!range) {
        return NSMakeRange(_typed.text.length, 0);
    }
    return NSMakeRange(
        [_typed offsetFromPosition:_typed.beginningOfDocument toPosition:range.start],
        [_typed offsetFromPosition:range.start toPosition:range.end]
    );
}

- (void)textChanged {
    const auto field = _edited.lock();
    if (!field) {
        return;
    }
    // All of it: a correction can change any word.
    field->setSelectedTextRange({0, field->text().size()});
    field->insertText(_typed.text.UTF8String ?: "");
    [self textFieldDidChangeSelection:_typed];
}

- (void)textFieldDidChangeSelection:(UITextField *)typed {
    if (const auto field = _edited.lock(); field && !_copies) {
        const NSRange range = self.chosen;
        field->setSelectedTextRange({range.location, range.length});
    }
}

- (BOOL)textFieldShouldReturn:(UITextField *)typed {
    for (const bool pressed : {true, false}) {
        self.windowScene->dispatchKey({morphglass::Key::Return, pressed});
    }
    return NO;
}

// Also when an iPad's keyboard is put away.
- (void)textFieldDidEndEditing:(UITextField *)typed {
    if (const auto field = std::exchange(_edited, {}).lock()) {
        field->resignFirstResponder();
    }
}

@end
