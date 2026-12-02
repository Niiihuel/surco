use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use surco_engine::motion::{ScalarSpring, SpringMotion};

use super::*;

const HANDLE_HEIGHT: f32 = 30.;
/// How long a height change or a released drag takes, critically damped like UIKit's sheets.
const SETTLE: Duration = Duration::from_millis(350);
/// UIKit's normal deceleration loses 0.998 of its speed per millisecond: 2.002 per second.
const DECAY_PER_SECOND: f32 = 2.002;
/// A fling down faster than this (points per second) dismisses even before half the sheet is gone.
const FLING_DISMISS: f32 = 1000.;

#[derive(Clone, Copy)]
pub(crate) enum SheetSize {
    Content,
    Peek(f32),
    Full,
}

struct Drag {
    start_height: f32,
    rest: f32,
    height: f32,
    sampled_at: Instant,
    velocity: f32,
}

#[derive(Default)]
struct Sheet {
    // Where the sheet rests when nobody holds it: the default height, or the measured content.
    resting: Option<f32>,
    expanded: bool,
    drag: Option<Drag>,
    // Drives the height. A retarget keeps its position and speed, so a change never jumps.
    spring: Option<ScalarSpring>,
    closing: bool,
    natural: Rc<Cell<f32>>,
}

impl Sheet {
    /// Sends the spring to `target` from wherever it is now; without motion the height snaps.
    fn glide(&mut self, target: f32, motion: bool, now: Instant) {
        let spring = self
            .spring
            .get_or_insert_with(|| ScalarSpring::new(target, now).motion(SpringMotion::settling_in(SETTLE)));
        if (spring.target() - target).abs() <= 0.5 {
            return;
        }
        if motion {
            let (from, velocity) = (spring.value(now), spring.velocity(now));
            spring.release(from, velocity, target, now);
        } else {
            spring.snap_to(target, now);
        }
    }

    /// Eases from a released height to the target a release chose, carrying the finger's speed.
    fn settle(&mut self, height: f32, velocity: f32, target: f32, motion: bool, now: Instant) {
        let mut spring = ScalarSpring::new(height, now).motion(SpringMotion::settling_in(SETTLE));
        if motion {
            spring.release(height, velocity.clamp(-1800., 1800.), target, now);
        } else {
            spring.snap_to(target, now);
        }
        self.spring = Some(spring);
        self.closing = target == 0.;
    }

    /// The height on screen; None until a Content sheet is measured.
    fn height(&self, now: Instant) -> Option<f32> {
        match (&self.drag, &self.spring) {
            (Some(drag), _) => Some(drag.height),
            (None, Some(spring)) => Some(spring.value(now).max(0.)),
            (None, None) => None,
        }
    }
}

/// The sheet's height under the finger: it follows 1:1 within its range and rubber-bands past
/// `open`, or below `rest` when the sheet cannot be dismissed.
fn follow_finger(raw: f32, rest: f32, open: f32, dismissible: bool) -> f32 {
    if raw > open {
        open + rubber_band(raw - open, open)
    } else if raw < rest && !dismissible {
        rest - rubber_band(rest - raw, rest)
    } else {
        raw.max(0.)
    }
}

/// UIKit's rubber band: an overshoot of `distance` past an edge of a sheet `extent` tall. It grows
/// ever more slowly and never passes `extent`.
fn rubber_band(distance: f32, extent: f32) -> f32 {
    if extent <= 0. || distance <= 0. {
        return 0.;
    }
    (1. - 1. / (distance * 0.55 / extent + 1.)) * extent
}

/// Where a release carries the sheet: its position plus the distance a fling travels before decay.
fn project(position: f32, velocity: f32) -> f32 {
    position + velocity / DECAY_PER_SECOND
}

/// Whether a release dismisses: a fast fling down, or a sheet carried below half its rest height.
fn dismisses(projected: f32, velocity: f32, rest: f32) -> bool {
    velocity < -FLING_DISMISS || projected < rest * 0.5
}

pub(crate) fn render(
    id: &'static str,
    content: impl IntoElement,
    dismiss: Option<&'static str>,
    size: SheetSize,
    motion: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let now = Instant::now();
    let (top, bottom) = crate::safe_area();
    let keyboard = f32::from(window.insets().ime.bottom);
    let viewport = f32::from(window.viewport_size().height);
    let available = (viewport - keyboard - top - 8.).max(0.);
    let default_height = match size {
        SheetSize::Content => None,
        SheetSize::Peek(fraction) => Some(available * fraction),
        SheetSize::Full => Some(available),
    };
    let padding = if keyboard > 0. { 12. } else { bottom + 12. };
    let entity = window.use_keyed_state(id, cx, |_, _| RefCell::new(Sheet::default()));
    let natural = Rc::clone(&entity.read(cx).borrow().natural);
    let chrome = padding + if dismiss.is_some() { HANDLE_HEIGHT } else { 0. };
    let (height, closing, scrim) = {
        let mut state = entity.read(cx).borrow_mut();
        // The content's height comes from the canvas below, one frame late.
        let rest = match size {
            SheetSize::Content => (natural.get() > 0.).then(|| (natural.get() + chrome).min(available)),
            _ => default_height,
        };
        state.resting = rest.or(state.resting);
        if state.drag.is_none() && !state.closing {
            let open = if state.expanded { Some(available) } else { rest };
            if let Some(target) = open {
                state.glide(target, motion, now);
            }
        }
        let height = state.height(now);
        if state.spring.as_ref().is_some_and(|spring| spring.is_active(now)) {
            window.request_animation_frame();
        }
        // The scrim dims only while the sheet is pulled or dismissed.
        let scrim = match (height, state.resting) {
            (Some(height), Some(rest)) if rest > 0. && (state.drag.is_some() || state.closing) => {
                (height / rest).clamp(0., 1.)
            }
            _ => 1.,
        };
        (height, state.closing, scrim)
    };
    if closing && height == Some(0.) {
        if let Some(action) = dismiss {
            let app = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.root_focus.focus(window, cx);
                    app.dispatch(UiAction::Clicked { id: action.into() }, cx);
                });
            });
            window.request_animation_frame();
        }
    }

    let grip = div()
        .h(px(HANDLE_HEIGHT))
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(36.))
                .h(px(4.))
                .rounded_full()
                .bg(rgba(0xFFFFFF66)),
        )
        .child(drag_handle(
            entity.clone(),
            cx.weak_entity(),
            viewport - keyboard,
            available,
            motion,
            dismiss.is_some(),
        ));
    let surface = div()
        .id(id)
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(keyboard))
        .when_some(height, |d, height| d.h(px(height)))
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
        .occlude()
        .rounded_t(px(20.))
        .bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
        .when(matches!(size, SheetSize::Full), |d| {
            d.bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0x303036), 0.),
                linear_color_stop(rgb(BG_ELEVATED), 1.),
            ))
        })
        .pb(px(padding))
        .when(dismiss.is_some(), |d| d.child(grip))
        .child(match size {
            // The wrapper keeps its measured height when the sheet is clipped mid-glide, and
            // caps it so a scrolling body inside can still shrink and scroll.
            SheetSize::Content => div()
                .relative()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .max_h(px((available - chrome).max(0.)))
                .child(content)
                .child(
                    canvas(
                        move |bounds, window, _| {
                            let measured = f32::from(bounds.size.height);
                            if natural.get() != measured {
                                natural.set(measured);
                                window.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element(),
            _ => content.into_any_element(),
        });

    let backdrop = div()
        .id(format!("{id}-scrim"))
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x00000099).opacity(scrim))
        .when(dismiss.is_some(), |d| {
            d.on_click(cx.listener(move |app, _, window, cx| {
                app.root_focus.focus(window, cx);
                let mut state = entity.read(cx).borrow_mut();
                let now = Instant::now();
                let height = state
                    .height(now)
                    .or(state.resting)
                    .unwrap_or(available);
                state.drag = None;
                state.settle(height, 0., 0., app.bridge.state.motion, now);
                drop(state);
                cx.notify();
            }))
        });
    let surface = if motion {
        let travel = match size {
            SheetSize::Peek(_) => default_height.unwrap_or_default().min(300.),
            _ => 22.,
        };
        surface
            .with_animation(
                format!("{id}-enter"),
                Animation::new(encore::MOTION_FAST).with_easing(entrance_opacity),
                move |surface, progress| {
                    surface
                        .bottom(px(keyboard - (1. - progress) * travel))
                        .opacity(progress)
                },
            )
            .into_any_element()
    } else {
        surface.into_any_element()
    };
    div().absolute().inset_0().child(backdrop).child(surface)
}

fn drag_handle(
    entity: Entity<RefCell<Sheet>>,
    app: WeakEntity<SurcoApp>,
    bottom: f32,
    available: f32,
    motion: bool,
    dismissible: bool,
) -> impl IntoElement {
    canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut state = entity.read(cx).borrow_mut();
                let y = f32::from(event.position.y);
                let delta = y - f32::from(event.start_position.y);
                let now = Instant::now();
                if event.phase == TouchPhase::Started {
                    if !bounds.contains(&event.start_position)
                        || state.drag.is_some()
                        || state.closing
                    {
                        return;
                    }
                    window.prevent_default();
                    let height = (bottom - f32::from(bounds.top())).max(0.);
                    state.drag = Some(Drag {
                        start_height: height,
                        rest: state.resting.unwrap_or(height),
                        height,
                        sampled_at: now,
                        velocity: 0.,
                    });
                    state.spring = None;
                } else if let Some(mut drag) = state.drag.take() {
                    let height = follow_finger(
                        drag.start_height - delta,
                        drag.rest,
                        available,
                        dismissible,
                    );
                    let elapsed = now.saturating_duration_since(drag.sampled_at).as_secs_f32();
                    if event.phase == TouchPhase::Moved {
                        if elapsed > 0.003 {
                            drag.velocity = (height - drag.height) / elapsed;
                            drag.sampled_at = now;
                        }
                        drag.height = height;
                        state.drag = Some(drag);
                    } else {
                        let rest = drag.rest;
                        let velocity = if elapsed < 0.1 { drag.velocity } else { 0. };
                        let projected = project(height, velocity);
                        let target = if event.phase == TouchPhase::Cancelled {
                            if state.expanded { available } else { rest }
                        } else if dismissible && dismisses(projected, velocity, rest) {
                            0.
                        } else if (delta.abs() < 6. && !state.expanded)
                            || (delta.abs() >= 6. && projected > (rest + available) * 0.5)
                        {
                            available
                        } else {
                            rest
                        };
                        state.expanded = target > rest + 1.;
                        state.settle(height, velocity, target, motion, now);
                    }
                } else {
                    return;
                }
                let closing_now = state.closing;
                drop(state);
                let _ = app.update(cx, |app, cx| {
                    if closing_now {
                        app.root_focus.focus(window, cx);
                    }
                    cx.notify();
                });
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{dismisses, follow_finger, project, rubber_band, Sheet};

    #[test]
    fn rubber_band_slows_down_and_stays_within_the_extent() {
        assert_eq!(rubber_band(0., 400.), 0.);
        let near = rubber_band(20., 400.);
        let far = rubber_band(200., 400.);
        assert!(near > 0. && near < 20.);
        assert!(far > near && far < 400.);
    }

    #[test]
    fn finger_is_one_to_one_inside_the_range() {
        assert_eq!(follow_finger(450., 300., 600., true), 450.);
        assert_eq!(follow_finger(-20., 300., 600., true), 0.);
        let up = follow_finger(650., 300., 600., true);
        assert!(up > 600. && up < 650.);
        // A sheet that cannot be dismissed rubber-bands below its rest height instead.
        let down = follow_finger(200., 300., 600., false);
        assert!(down > 200. && down < 300.);
    }

    #[test]
    fn release_dismisses_on_a_fling_or_past_half_the_sheet() {
        assert!((project(100., 0.) - 100.).abs() < 1e-3);
        assert!(project(100., 1000.) > 100. + 450.);
        assert!(dismisses(project(280., -1200.), -1200., 300.));
        assert!(dismisses(140., -10., 300.));
        assert!(!dismisses(200., -100., 300.));
        assert!(!dismisses(280., 0., 300.));
    }

    #[test]
    fn a_retarget_starts_from_the_current_height_and_snaps_without_motion() {
        let t0 = Instant::now();
        let mut sheet = Sheet::default();
        sheet.glide(200., true, t0);
        assert_eq!(sheet.height(t0), Some(200.));
        let t1 = t0 + Duration::from_millis(100);
        sheet.glide(300., true, t0);
        let before = sheet.height(t1).unwrap();
        assert!(before > 200. && before < 300.);
        sheet.glide(400., true, t1);
        assert_eq!(sheet.height(t1), Some(before));
        assert_eq!(sheet.height(t1 + Duration::from_secs(2)), Some(400.));
        let t2 = t1 + Duration::from_secs(2);
        sheet.glide(100., false, t2);
        assert_eq!(sheet.height(t2), Some(100.));
    }
}
