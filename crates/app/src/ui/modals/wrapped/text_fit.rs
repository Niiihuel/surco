//! Picks the largest font size in a range whose wrapped text still fits a line budget.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use gpui_kit::{px, App, Font, IndentAdjustment, LineFragment, Pixels, TextSystem};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub size: Pixels,
    pub lines: usize,
}

/// Keyed by (text and family hash, width in quarter px, max lines).
#[derive(Default)]
pub(super) struct FitCache {
    entries: RefCell<HashMap<(u64, u32, u8), Fit>>,
}

impl FitCache {
    /// `(min, max, step)` are font sizes in logical px.
    pub(super) fn fit(
        &self,
        text: &str,
        font: Font,
        width: Pixels,
        max_lines: u8,
        (min, max, step): (f32, f32, f32),
        cx: &App,
    ) -> Fit {
        let mut hasher = DefaultHasher::new();
        (text, font.family.as_ref()).hash(&mut hasher);
        let key = (
            hasher.finish(),
            (f32::from(width) * 4.).round() as u32,
            max_lines,
        );
        self.get_or_insert(key, || {
            let text_system = cx.text_system();
            largest_fitting(min, max, step, max_lines, |size| {
                line_count(text_system, &font, text, width, size)
            })
        })
    }

    fn get_or_insert(&self, key: (u64, u32, u8), compute: impl FnOnce() -> Fit) -> Fit {
        let cached = self.entries.borrow().get(&key).copied();
        if let Some(fit) = cached {
            return fit;
        }
        let fit = compute();
        let mut entries = self.entries.borrow_mut();
        // shortcut: unbounded growth capped by clearing at 64 entries, upgrade to LRU if a story ever has more fitted texts.
        if entries.len() >= 64 {
            entries.clear();
        }
        entries.insert(key, fit);
        fit
    }
}

fn line_count(
    text_system: &Arc<TextSystem>,
    font: &Font,
    text: &str,
    width: Pixels,
    size: f32,
) -> usize {
    let mut wrapper = text_system.line_wrapper(font.clone(), px(size));
    text.split('\n')
        .map(|paragraph| {
            1 + wrapper
                .wrap_line(
                    &[LineFragment::text(paragraph)],
                    width,
                    IndentAdjustment::NoIndent,
                )
                .count()
        })
        .sum()
}

/// Binary search over the fixed-step sizes; line count must not decrease as size grows.
fn largest_fitting(
    min: f32,
    max: f32,
    step: f32,
    max_lines: u8,
    mut lines_at: impl FnMut(f32) -> usize,
) -> Fit {
    let steps = if step > 0. {
        ((max - min) / step).floor().max(0.) as usize
    } else {
        0
    };
    let size_at = |index: usize| (min + step * index as f32).min(max);
    let (mut lo, mut hi) = (0, steps + 1);
    let mut best = None;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let lines = lines_at(size_at(mid));
        if lines <= usize::from(max_lines) {
            best = Some((mid, lines));
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    match best {
        Some((index, lines)) => Fit {
            size: px(size_at(index)),
            lines,
        },
        None => Fit {
            size: px(min),
            lines: lines_at(min),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn picks_the_largest_size_that_fits_the_line_budget() {
        let calls = Cell::new(0);
        let fit = largest_fitting(12., 40., 2., 3, |size| {
            calls.set(calls.get() + 1);
            (size / 10.).ceil() as usize
        });
        assert_eq!(f32::from(fit.size), 30.);
        assert_eq!(fit.lines, 3);
        // 15 candidates: ceil(log2(15)) + 2 is the budget.
        assert!(calls.get() <= 4 + 2);
    }

    #[test]
    fn returns_min_when_nothing_fits() {
        let fit = largest_fitting(12., 40., 2., 3, |_| 10);
        assert_eq!(f32::from(fit.size), 12.);
        assert_eq!(fit.lines, 10);
    }

    #[test]
    fn returns_max_when_everything_fits() {
        let fit = largest_fitting(12., 40., 2., 3, |_| 1);
        assert_eq!(f32::from(fit.size), 40.);
        assert_eq!(fit.lines, 1);
    }

    #[test]
    fn cached_fit_skips_the_computation() {
        let cache = FitCache::default();
        let key = (7, 8, 2);
        let runs = Cell::new(0);
        let compute = || {
            runs.set(runs.get() + 1);
            Fit {
                size: px(20.),
                lines: 2,
            }
        };
        let first = cache.get_or_insert(key, compute);
        let second = cache.get_or_insert(key, compute);
        assert_eq!(first, second);
        assert_eq!(runs.get(), 1);
    }
}
