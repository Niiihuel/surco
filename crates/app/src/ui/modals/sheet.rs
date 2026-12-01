use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use surco_engine::motion::{ScalarSpring, ScalarTransition, SpringMotion};

use super::*;

const HANDLE_HEIGHT: f32 = 30.;

#[derive(Clone, Copy)]
pub(crate) enum SheetSize {
    Content,
    Peek(f32),
    Full,
}

struct Drag {
    start_height: f32,
    height: f32,
    sampled_at: Instant,
    velocity: f32,
}

#[derive(Default)]
struct Sheet {
    resting: Option<f32>,
    expanded: bool,
    drag: Option<Drag>,
    spring: Option<ScalarSpring>,
    closing: bool,
    natural: Rc<Cell<f32>>,
    shown: Option<ScalarTransition>,
    last_natural: f32,
}

impl Sheet {
    // Eases a Content sheet's height to its measured content; the canvas measures one frame late.
    fn grow(
        &mut self,
        measured: f32,
        chrome: f32,
        available: f32,
        motion: bool,
        now: Instant,
    ) -> Option<f32> {
        let target = (measured + chrome).min(available);
        if measured > 0. {
            if self.last_natural <= 0. {
                self.last_natural = target; // first open: the entrance spring handles it
            } else if self.shown.is_none() && (target - self.last_natural).abs() > 1. {
                // Measured only at rest: mid-glide the content is clipped to the glide's height.
                let mut shown = self
                    .shown
                    .take()
                    .unwrap_or_else(|| ScalarTransition::new(self.last_natural, now));
                shown.retarget_with_motion(target, now, Duration::from_millis(280), !motion);
                self.shown = Some(shown);
                self.last_natural = target;
            }
        }
        match &self.shown {
            Some(shown) if shown.is_active(now) => Some(shown.value(now)),
            _ => {
                self.shown = None;
                None
            }
        }
    }

    fn settle(&mut self, height: f32, velocity: f32, target: f32, motion: bool, now: Instant) {
        let mut spring = ScalarSpring::new(height, now)
            .motion(SpringMotion::settling_in(Duration::from_millis(240)));
        if motion {
            spring.release(height, velocity.clamp(-1800., 1800.), target, now);
        } else {
            spring.snap_to(target, now);
        }
        self.spring = Some(spring);
        self.closing = target == 0.;
    }

    fn height(&mut self, maximum: f32, now: Instant) -> Option<f32> {
        if let Some(drag) = &self.drag {
            return Some(drag.height.clamp(0., maximum));
        }
        if let Some(spring) = &self.spring {
            if spring.is_active(now) && !(self.closing && spring.value(now) <= 1.) {
                return Some(spring.value(now).clamp(0., maximum));
            }
            self.spring = None;
        }
        if self.closing {
            Some(0.)
        } else {
            self.expanded.then_some(maximum)
        }
    }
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
        let settled = state.height(available, now);
        let height = if settled.is_none() && matches!(size, SheetSize::Content) {
            let measured = natural.get();
            state.grow(measured, chrome, available, motion, now)
        } else {
            state.shown = None;
            settled.or(default_height)
        };
        if state.spring.is_some() || state.shown.is_some() {
            window.request_animation_frame();
        }
        // A sheet gliding to its content's new height keeps its full scrim; only a pull dims it.
        let scrim = match (height, state.resting) {
            _ if state.shown.is_some() => 1.,
            (Some(height), Some(rest)) if rest > 0. => (height / rest).clamp(0., 1.),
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
        .max_h(px(available))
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
            SheetSize::Content => div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(content)
                .child(
                    canvas(
                        move |bounds, _, _| natural.set(f32::from(bounds.size.height)),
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
                    .height(available, now)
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
        move |_, bounds, window, cx| {
            {
                let mut sheet = entity.read(cx).borrow_mut();
                if !sheet.expanded
                    && sheet.drag.is_none()
                    && sheet.spring.is_none()
                    && !sheet.closing
                {
                    sheet.resting = Some((bottom - f32::from(bounds.top())).clamp(0., available));
                }
            }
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
                    let height = (bottom - f32::from(bounds.top())).clamp(0., available);
                    state.drag = Some(Drag {
                        start_height: height,
                        height,
                        sampled_at: now,
                        velocity: 0.,
                    });
                    state.spring = None;
                } else if let Some(mut drag) = state.drag.take() {
                    let height = (drag.start_height - delta).clamp(0., available);
                    let elapsed = now.saturating_duration_since(drag.sampled_at).as_secs_f32();
                    if event.phase == TouchPhase::Moved {
                        if elapsed > 0.003 {
                            drag.velocity = (height - drag.height) / elapsed;
                            drag.sampled_at = now;
                        }
                        drag.height = height;
                        state.drag = Some(drag);
                    } else {
                        let rest = state.resting.unwrap_or(drag.start_height).min(available);
                        let velocity = if elapsed < 0.1 { drag.velocity } else { 0. };
                        let projected = height + velocity * 0.1;
                        let target = if event.phase == TouchPhase::Cancelled {
                            if state.expanded { available } else { rest }
                        } else if dismissible && projected < rest - (rest * 0.3).clamp(50., 112.) {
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
