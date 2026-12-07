use std::time::{Duration, Instant};

use gpui_kit::{point, px, KeyDownEvent, Pixels, Point, ScrollEvent, ScrollSource, TouchPhase};

use super::story::StoryAction;

pub(super) fn shortcut(event: &KeyDownEvent, story_focused: bool) -> Option<StoryAction> {
    let key = &event.keystroke;
    if event.is_held || key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
        return None;
    }
    match key.key.as_str() {
        "down" | "pagedown" => Some(StoryAction::Next),
        "space" if story_focused => Some(StoryAction::Next),
        "up" | "pageup" => Some(StoryAction::Previous),
        "right" => Some(StoryAction::NextItem),
        "left" => Some(StoryAction::PrevItem),
        "escape" => Some(StoryAction::Close),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct PageScroll {
    sum: Point<Pixels>,
    turned: bool,
    last_pointer: Option<Instant>,
}

impl PageScroll {
    pub(super) fn turn(&mut self, event: &ScrollEvent, now: Instant) -> Option<StoryAction> {
        match event.source {
            ScrollSource::Touch => match event.touch_phase {
                TouchPhase::Started => self.reset(),
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.turned = true; // Discard the touch momentum until another finger lands.
                    return None;
                }
                TouchPhase::Moved => {}
            },
            ScrollSource::Pointer => {
                if self
                    .last_pointer
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(180))
                {
                    self.reset();
                }
                self.last_pointer = Some(now);
            }
        }
        if self.turned {
            return None;
        }
        self.sum += event.delta.pixel_delta(px(45.));
        let threshold = if event.source == ScrollSource::Touch {
            px(48.)
        } else {
            px(29.)
        };
        if self.sum.y.abs() >= threshold && self.sum.y.abs() >= self.sum.x.abs() * 1.25 {
            self.turned = true;
            return Some(if self.sum.y < px(0.) {
                StoryAction::Next
            } else {
                StoryAction::Previous
            });
        }
        if self.sum.x.abs() >= threshold && self.sum.x.abs() >= self.sum.y.abs() * 1.25 {
            self.turned = true;
            return Some(if self.sum.x < px(0.) {
                StoryAction::NextItem
            } else {
                StoryAction::PrevItem
            });
        }
        None
    }

    fn reset(&mut self) {
        self.sum = point(px(0.), px(0.));
        self.turned = false;
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Modifiers, ScrollDelta};

    use super::*;

    #[test]
    fn a_touch_turns_one_slide_and_ignores_momentum_after_release() {
        let now = Instant::now();
        let mut scroll = PageScroll::default();
        let touch = |phase, y| ScrollEvent {
            position: point(px(80.), px(150.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(y))),
            modifiers: Modifiers::default(),
            touch_phase: phase,
            source: ScrollSource::Touch,
        };
        assert_eq!(scroll.turn(&touch(TouchPhase::Started, 0.), now), None);
        assert_eq!(scroll.turn(&touch(TouchPhase::Moved, -30.), now), None);
        assert_eq!(
            scroll.turn(&touch(TouchPhase::Moved, -30.), now),
            Some(StoryAction::Next)
        );
        assert_eq!(scroll.turn(&touch(TouchPhase::Ended, 0.), now), None);
        assert_eq!(scroll.turn(&touch(TouchPhase::Moved, -120.), now), None);
        assert_eq!(
            scroll.turn(&touch(TouchPhase::Started, 50.), now),
            Some(StoryAction::Previous)
        );
    }
}
