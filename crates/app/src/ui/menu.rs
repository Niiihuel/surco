use std::{
    cell::Cell,
    f32::consts::FRAC_PI_2,
    rc::{Rc, Weak},
    time::Duration,
};

use gpui_kit::{
    base::{ElementExt, POPUP_PRIORITY},
    component::{
        button::Button,
        input::{Input, InputEvent, InputState},
        scroll::Scrollbar,
        Placement,
    },
    prelude::*,
    *,
};

use super::modals::{sheet, SheetSize};
use crate::{
    host::SurcoApp,
    icons::{glyph, tip_at},
    theme::{encore, ACCENT, TEXT_PRIMARY},
};

pub(crate) const ROW_HEIGHT: f32 = 40.;
const MARGIN: Pixels = px(8.);
const SUBMENU_GAP: Pixels = px(4.);
const MAX_WIDTH: Pixels = px(350.);
/// How far one tick of a hovered scroll arrow moves the submenu, and how often it ticks.
const ARROW_STEP: Pixels = px(20.);
const ARROW_TICK: Duration = Duration::from_millis(50);

/// Spotify's context menu: `#282828`, radius 4, 4px padding, two shadows.
pub(crate) fn surface() -> Div {
    div()
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow(vec![
            BoxShadow {
                color: rgba(0x0000004D).into(),
                offset: point(px(0.), px(16.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: rgba(0x00000033).into(),
                offset: point(px(0.), px(6.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            },
        ])
}

pub(crate) fn row(id: impl Into<ElementId>) -> Stateful<Div> {
    row_base(id, true)
}

fn row_base(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .py_2()
        .pl_3()
        .pr_2()
        .rounded(px(encore::RADIUS_SM))
        .when(enabled, |d| {
            d.hover(|s| {
                s.bg(rgba(encore::BACKGROUND_TINTED_BASE))
                    .text_color(rgb(TEXT_PRIMARY))
            })
            .cursor_pointer()
        })
        .when(!enabled, |d| d.opacity(0.5))
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .text_color(rgba(0xFFFFFFE6))
}

type Handler = Rc<dyn Fn(&mut SurcoApp, &mut Context<SurcoApp>)>;

#[derive(Clone)]
pub(crate) struct Item {
    label: SharedString,
    icon: Option<&'static str>,
    checked: Option<bool>,
    /// The option in effect: its label is in the accent color, as its check mark is.
    active: bool,
    run: Handler,
    separator: bool,
    disabled: bool,
    searchable: bool,
    submenu: Option<Submenu>,
    /// Its check is a box at the right, filled in the accent color while checked.
    checkbox: bool,
    /// A subdued title over the rows, which nothing runs.
    heading: bool,
}

#[derive(Clone)]
struct Submenu {
    items: Vec<Item>,
    search: Option<SharedString>,
}

impl Item {
    pub(crate) fn new(
        label: impl Into<SharedString>,
        run: impl Fn(&mut SurcoApp, &mut Context<SurcoApp>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon: None,
            checked: None,
            active: false,
            run: Rc::new(run),
            separator: false,
            disabled: false,
            searchable: false,
            submenu: None,
            checkbox: false,
            heading: false,
        }
    }

    /// A check box at the right, as Spotify's Columns menu has: the label turns the accent
    /// color while it is checked.
    pub(crate) fn checkbox(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self.checkbox = true;
        self
    }

    /// A title over the rows that follow.
    pub(crate) fn heading(label: impl Into<SharedString>) -> Self {
        let mut item = Self::new(label, |_: &mut SurcoApp, _: &mut Context<SurcoApp>| {});
        item.heading = true;
        item.disabled = true;
        item
    }

    pub(crate) fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    pub(crate) fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub(crate) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// A hairline above this row.
    pub(crate) fn separator_before(mut self) -> Self {
        self.separator = true;
        self
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Opens a second panel of `items` to the right of this row on hover, or on Right.
    pub(crate) fn submenu(mut self, items: Vec<Item>) -> Self {
        self.submenu = Some(Submenu {
            items,
            search: None,
        });
        self
    }

    /// Gives the submenu a search field above its rows, placeholder `placeholder`.
    pub(crate) fn search(mut self, placeholder: impl Into<SharedString>) -> Self {
        if let Some(submenu) = &mut self.submenu {
            submenu.search = Some(placeholder.into());
        }
        self
    }

    /// Hidden in a submenu whose search field does not match its label.
    pub(crate) fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }
}

#[derive(Clone, Copy)]
enum AnchorAt {
    Trigger(Bounds<Pixels>),
    Pointer(Point<Pixels>),
}

pub(crate) struct Menu {
    id: SharedString,
    anchor: AnchorAt,
    width: Pixels,
    items: Vec<Item>,
    selection: Option<usize>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    /// Where each row was last painted, to anchor its submenu.
    rows: Vec<Rc<Cell<Bounds<Pixels>>>>,
    open: Option<Open>,
    /// Where the pointer was last seen, to tell whether it is heading for the open submenu.
    pointer: Cell<Option<Point<Pixels>>>,
    /// The row the pointer rests on while it may still be crossing to the open submenu, and the
    /// epoch of the wait for it: a later move starts a new epoch, which ends the old wait.
    pending: Rc<Cell<(Option<usize>, u32)>>,
    _blur: Subscription,
}

/// The submenu that is open: its row, where its panel was last painted, and its search field.
struct Open {
    index: usize,
    panel: Rc<Cell<Bounds<Pixels>>>,
    query: Option<Entity<InputState>>,
    /// Set when the field opens, and taken by the render that focuses it.
    focus_pending: Cell<bool>,
    _changed: Option<Subscription>,
    /// The keyboard-highlighted row, by its position among the filtered rows.
    highlight: Option<usize>,
    scroll: ScrollHandle,
    /// Hover epochs of the up and down arrows: a hover tick runs only while its epoch is current.
    arrows: [Rc<Cell<u32>>; 2],
}

pub(crate) fn dropdown(
    id: &'static str,
    button: Button,
    min_width: f32,
    items: Vec<Item>,
    tooltip: Option<(&'static str, Placement)>,
    cx: &Context<SurcoApp>,
) -> impl IntoElement {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let clicked = bounds.clone();
    let button = button.on_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
        if app.popup_menu.as_ref().is_some_and(|menu| menu.id == id) {
            dismiss(app, true, window, cx);
            return;
        }
        let bounds = match event {
            ClickEvent::Keyboard(key) => key.bounds,
            _ => clicked.get(),
        };
        open(
            app,
            id.into(),
            AnchorAt::Trigger(bounds),
            px(min_width).max(bounds.size.width),
            items.clone(),
            window,
            cx,
        );
    }));
    let button = match tooltip {
        Some((label, placement)) => {
            tip_at(button, (ElementId::from(id), "tip"), label, placement).into_any_element()
        }
        None => button.into_any_element(),
    };
    div()
        .flex_shrink_0()
        .child(button)
        .on_prepaint(move |rect, _, _| bounds.set(rect))
}

/// Opens `items` under `trigger`, as a dropdown opens under its button.
pub(crate) fn open_under(
    app: &mut SurcoApp,
    id: SharedString,
    trigger: Bounds<Pixels>,
    width: f32,
    items: Vec<Item>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    if app.popup_menu.as_ref().is_some_and(|menu| menu.id == id) {
        dismiss(app, true, window, cx);
        return;
    }
    open(
        app,
        id,
        AnchorAt::Trigger(trigger),
        px(width),
        items,
        window,
        cx,
    );
}

pub(crate) fn open_context(
    app: &mut SurcoApp,
    id: SharedString,
    cursor: Point<Pixels>,
    items: Vec<Item>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    open(
        app,
        id,
        AnchorAt::Pointer(cursor),
        px(160.),
        items,
        window,
        cx,
    );
}

fn open(
    app: &mut SurcoApp,
    id: SharedString,
    anchor: AnchorAt,
    width: Pixels,
    items: Vec<Item>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    if items.is_empty() {
        return;
    }
    let previous_focus = app
        .popup_menu
        .take()
        .and_then(|menu| menu.previous_focus)
        .or_else(|| window.focused(cx));
    let focus = cx.focus_handle();
    let blur = cx.on_focus_out(&focus, window, |app, _, window, cx| {
        // The submenu's search field takes the focus without leaving the menu.
        if !submenu_field_focused(app, window, cx) {
            dismiss(app, false, window, cx)
        }
    });
    let selection = items.iter().position(|item| item.checked == Some(true));
    let scroll = ScrollHandle::new();
    if let Some(index) = selection {
        scroll.scroll_to_item(index);
    }
    let rows = items
        .iter()
        .map(|_| Rc::new(Cell::new(Bounds::default())))
        .collect();
    focus.focus(window, cx);
    app.popup_menu = Some(Menu {
        id,
        anchor,
        width,
        items,
        selection,
        scroll,
        focus,
        previous_focus,
        rows,
        open: None,
        pointer: Cell::new(None),
        pending: Rc::new(Cell::new((None, 0))),
        _blur: blur,
    });
    cx.notify();
}

fn dismiss(
    app: &mut SurcoApp,
    restore_focus: bool,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    let Some(menu) = app.popup_menu.take() else {
        return;
    };
    if restore_focus {
        match menu.previous_focus {
            Some(focus) => focus.focus(window, cx),
            None => window.blur(cx),
        }
    }
    cx.notify();
}

/// Opens the submenu of row `index`, or closes the open one when the row has none.
fn open_submenu(app: &mut SurcoApp, index: usize, window: &mut Window, cx: &mut Context<SurcoApp>) {
    let Some(menu) = &mut app.popup_menu else {
        return;
    };
    if menu.open.as_ref().is_some_and(|open| open.index == index) {
        return;
    }
    let search = menu
        .items
        .get(index)
        .and_then(|item| item.submenu.as_ref())
        .map(|sub| sub.search.clone());
    // The field of the submenu that closes holds the focus; the menu takes it back first.
    let field = menu
        .open
        .as_ref()
        .and_then(|open| open.query.as_ref())
        .map(|query| query.read(cx).focus_handle(cx));
    if field.is_some_and(|field| field.is_focused(window)) {
        menu.focus.focus(window, cx);
    }
    let Some(search) = search else {
        menu.open = None;
        cx.notify();
        return;
    };
    let (query, changed) = match search {
        Some(placeholder) => {
            let input =
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_string()));
            let changed = cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify());
            (Some(input), Some(changed))
        }
        None => (None, None),
    };
    menu.open = Some(Open {
        index,
        panel: Rc::new(Cell::new(Bounds::default())),
        focus_pending: Cell::new(query.is_some()),
        query,
        _changed: changed,
        highlight: None,
        scroll: ScrollHandle::new(),
        arrows: [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))],
    });
    cx.notify();
}

/// Runs row `index` of the menu, or opens its submenu.
fn choose(app: &mut SurcoApp, index: usize, window: &mut Window, cx: &mut Context<SurcoApp>) {
    let Some(item) = app
        .popup_menu
        .as_ref()
        .and_then(|menu| menu.items.get(index))
    else {
        return;
    };
    if item.disabled {
        return;
    }
    if item.submenu.is_some() {
        open_submenu(app, index, window, cx);
        return;
    }
    let run = item.run.clone();
    dismiss(app, true, window, cx);
    run(app, cx);
}

/// Runs row `child` of the submenu of row `parent`.
fn choose_sub(
    app: &mut SurcoApp,
    parent: usize,
    child: usize,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    let run = app
        .popup_menu
        .as_ref()
        .and_then(|menu| menu.items.get(parent))
        .and_then(|item| item.submenu.as_ref())
        .and_then(|sub| sub.items.get(child))
        .filter(|item| !item.disabled)
        .map(|item| item.run.clone());
    if let Some(run) = run {
        dismiss(app, true, window, cx);
        run(app, cx);
    }
}

fn handle_key(
    app: &mut SurcoApp,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    if event.keystroke.modifiers.alt && matches!(event.keystroke.key.as_str(), "left" | "right") {
        dismiss(app, true, window, cx);
        return;
    }
    if handle_submenu_key(app, &event.keystroke.key, window, cx) {
        return;
    }
    let Some(menu) = &mut app.popup_menu else {
        return;
    };
    let typing = menu
        .open
        .as_ref()
        .and_then(|open| open.query.as_ref())
        .is_some_and(|query| query.read(cx).focus_handle(cx).is_focused(window));
    if typing && event.keystroke.key != "escape" {
        return;
    }
    let last = menu.items.len() - 1;
    let index = match event.keystroke.key.as_str() {
        "up" => menu
            .selection
            .map_or(last, |index| index.checked_sub(1).unwrap_or(last)),
        "down" => menu
            .selection
            .map_or(0, |index| (index + 1) % menu.items.len()),
        "right" => {
            if let Some(index) = menu.selection {
                cx.stop_propagation();
                open_submenu(app, index, window, cx);
            }
            return;
        }
        "home" => 0,
        "end" => last,
        "enter" | "space" => {
            let selected = menu.selection.unwrap_or(0);
            cx.stop_propagation();
            choose(app, selected, window, cx);
            return;
        }
        "escape" => {
            cx.stop_propagation();
            dismiss(app, true, window, cx);
            return;
        }
        _ => return,
    };
    cx.stop_propagation();
    menu.selection = Some(index);
    menu.scroll.scroll_to_item(index);
    cx.notify();
}

/// The rows of `items` that `query` leaves visible, with their index in `items`.
fn filter_items(items: &[Item], query: &str) -> Vec<(usize, Item)> {
    let query = query.trim().to_lowercase();
    items
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, item)| {
            query.is_empty() || !item.searchable || item.label.to_lowercase().contains(&query)
        })
        .collect()
}

/// The index in `items` of the first row `query` leaves visible, the one Enter in the field runs.
fn first_visible(items: &[Item], query: &str) -> Option<usize> {
    filter_items(items, query).first().map(|(index, _)| *index)
}

/// The child index of filtered row `position` among the submenu's list children: its field,
/// then one per row and one more for each separator before it.
fn list_child_index(rows: &[(usize, Item)], position: usize, field: bool) -> usize {
    let before: usize = rows
        .iter()
        .take(position)
        .map(|(_, item)| 1 + usize::from(item.separator))
        .sum();
    usize::from(field)
        + before
        + rows
            .get(position)
            .map_or(0, |(_, item)| usize::from(item.separator))
}

/// The submenu's rows, after its search field's filter.
fn submenu_rows(menu: &Menu, parent: usize, query: &str) -> Vec<(usize, Item)> {
    let Some(sub) = menu
        .items
        .get(parent)
        .and_then(|item| item.submenu.as_ref())
    else {
        return Vec::new();
    };
    filter_items(&sub.items, query)
}

/// Sets the keyboard highlight of the open submenu, scrolling it to the row.
fn set_highlight(
    app: &mut SurcoApp,
    highlight: Option<usize>,
    field: bool,
    rows: &[(usize, Item)],
) {
    let Some(open) = app.popup_menu.as_mut().and_then(|menu| menu.open.as_mut()) else {
        return;
    };
    open.highlight = highlight;
    if let Some(position) = highlight {
        open.scroll
            .scroll_to_item(list_child_index(rows, position, field));
    }
}

/// Keys of an open submenu's search field and its rows. Returns whether the key was used.
/// Down from the field moves to the first row, Up from the first row returns to the field,
/// and Enter runs the first visible row from the field or the highlighted row.
fn handle_submenu_key(
    app: &mut SurcoApp,
    key: &str,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> bool {
    let Some(menu) = app.popup_menu.as_ref() else {
        return false;
    };
    let Some(open) = menu.open.as_ref() else {
        return false;
    };
    let Some(input) = open.query.clone() else {
        return false;
    };
    let parent = open.index;
    let highlight = open.highlight;
    let field_focused = input.read(cx).focus_handle(cx).is_focused(window);
    let query = input.read(cx).value().to_string();
    let rows = submenu_rows(menu, parent, &query);
    let first = menu
        .items
        .get(parent)
        .and_then(|item| item.submenu.as_ref())
        .and_then(|sub| first_visible(&sub.items, &query));
    let menu_focus = menu.focus.clone();
    let input_focus = input.read(cx).focus_handle(cx);

    if field_focused {
        match key {
            "enter" => {
                cx.stop_propagation();
                if let Some(child) = first {
                    choose_sub(app, parent, child, window, cx);
                }
            }
            "down" if !rows.is_empty() => {
                cx.stop_propagation();
                set_highlight(app, Some(0), true, &rows);
                menu_focus.focus(window, cx);
                cx.notify();
            }
            _ => return false,
        }
        return true;
    }

    let Some(position) = highlight else {
        return false;
    };
    match key {
        "down" if !rows.is_empty() => {
            set_highlight(app, Some((position + 1) % rows.len()), true, &rows)
        }
        "up" if position == 0 => {
            set_highlight(app, None, true, &rows);
            input_focus.focus(window, cx);
        }
        "up" => set_highlight(app, Some(position - 1), true, &rows),
        "enter" => {
            cx.stop_propagation();
            if let Some((child, _)) = rows.get(position) {
                choose_sub(app, parent, *child, window, cx);
            }
            return true;
        }
        _ => return false,
    }
    cx.stop_propagation();
    cx.notify();
    true
}

/// Scrolls the submenu's list by `ARROW_STEP` each tick while the arrow is hovered: the hover
/// that started this tick is epoch `epoch`, and a later hover or leave ends it.
fn scroll_while_hovered(
    arrow: Weak<Cell<u32>>,
    epoch: u32,
    scroll: ScrollHandle,
    up: bool,
    cx: &mut Context<SurcoApp>,
) {
    cx.spawn(async move |this, cx| loop {
        let Some(current) = arrow.upgrade() else {
            break;
        };
        if current.get() != epoch {
            break;
        }
        let offset = scroll.offset();
        let max = scroll.max_offset().y;
        let next = if up {
            (offset.y + ARROW_STEP).min(px(0.))
        } else {
            (offset.y - ARROW_STEP).max(-max)
        };
        if next == offset.y {
            break;
        }
        scroll.set_offset(point(offset.x, next));
        if this.update(cx, |_, cx| cx.notify()).is_err() {
            break;
        }
        cx.background_executor().timer(ARROW_TICK).await;
    })
    .detach();
}

/// Spotify's check box: 16px, radius 2; filled in the accent color with a dark check while
/// checked, else a grey outline.
fn check_box(checked: bool) -> Div {
    let face = div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(2.))
        .flex()
        .items_center()
        .justify_center();
    if checked {
        face.bg(rgb(ACCENT)).child(glyph("check", 12., 0x000000))
    } else {
        face.border_1().border_color(rgb(0x7C7C7C))
    }
}

/// Whether the open submenu's search field holds the focus.
fn submenu_field_focused(app: &SurcoApp, window: &Window, cx: &App) -> bool {
    app.popup_menu
        .as_ref()
        .and_then(|menu| menu.open.as_ref())
        .and_then(|open| open.query.as_ref())
        .is_some_and(|query| query.read(cx).focus_handle(cx).is_focused(window))
}

/// How long a row the pointer crosses on its way to the open submenu waits before it takes over.
const AIM_DELAY: Duration = Duration::from_millis(300);

/// Whether a pointer that moved from `from` to `to` is heading for `panel`: `to` lies in the
/// triangle between `from` and the panel's near edge, as in Spotify's menus.
fn aims_at(from: Point<Pixels>, to: Point<Pixels>, panel: Bounds<Pixels>) -> bool {
    if panel.size.width <= px(0.) || from == to {
        return false;
    }
    let edge = if panel.left() >= from.x {
        panel.left()
    } else {
        panel.right()
    };
    let (a, b) = (
        point(edge, panel.top() - px(8.)),
        point(edge, panel.bottom() + px(8.)),
    );
    let side = |p: Point<Pixels>, q: Point<Pixels>, r: Point<Pixels>| {
        f32::from(q.x - p.x) * f32::from(r.y - p.y) - f32::from(q.y - p.y) * f32::from(r.x - p.x)
    };
    let (d1, d2, d3) = (side(from, a, to), side(a, b, to), side(b, from, to));
    let negative = d1 < 0. || d2 < 0. || d3 < 0.;
    let positive = d1 > 0. || d2 > 0. || d3 > 0.;
    !(negative && positive)
}

/// Follows the pointer over the menu: the row under it is highlighted and opens its submenu, or
/// closes the open one. While the pointer heads for the open submenu, a row it crosses waits
/// `AIM_DELAY` and takes over only if the pointer is still on it. Off the rows the open submenu
/// stays, as Spotify's does.
fn track_pointer(
    app: &mut SurcoApp,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    let Some(menu) = &mut app.popup_menu else {
        return;
    };
    let last = menu.pointer.replace(Some(position));
    let (_, epoch) = menu.pending.get();
    let next = epoch.wrapping_add(1);
    let in_submenu = menu
        .open
        .as_ref()
        .is_some_and(|open| open.panel.get().contains(&position));
    let row = menu
        .rows
        .iter()
        .position(|row| row.get().contains(&position))
        .filter(|_| !in_submenu);
    let Some(index) = row else {
        menu.pending.set((None, next));
        if menu.selection.is_some() && !window.last_input_was_keyboard() {
            menu.selection = None;
            cx.notify();
        }
        return;
    };
    let settled =
        menu.selection == Some(index) && menu.open.as_ref().is_none_or(|open| open.index == index);
    if settled {
        menu.pending.set((None, next));
        return;
    }
    let aiming = match (last, menu.open.as_ref()) {
        (Some(last), Some(open)) => {
            open.index != index && aims_at(last, position, open.panel.get())
        }
        _ => false,
    };
    if !aiming {
        menu.pending.set((None, next));
        enter_row(app, index, window, cx);
        return;
    }
    if menu.pending.get().0 == Some(index) {
        return;
    }
    menu.pending.set((Some(index), next));
    let pending = Rc::downgrade(&menu.pending);
    cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(AIM_DELAY).await;
        if pending
            .upgrade()
            .is_none_or(|pending| pending.get() != (Some(index), next))
        {
            return;
        }
        let _ = this.update_in(cx, |app, window, cx| {
            let Some(menu) = &app.popup_menu else { return };
            menu.pending.set((None, next.wrapping_add(1)));
            let still = menu.pointer.get().is_some_and(|at| {
                menu.rows
                    .get(index)
                    .is_some_and(|row| row.get().contains(&at))
            });
            if still {
                enter_row(app, index, window, cx);
            }
        });
    })
    .detach();
}

/// The pointer rests on row `index`: it is highlighted and opens its submenu, or closes the open one.
fn enter_row(app: &mut SurcoApp, index: usize, window: &mut Window, cx: &mut Context<SurcoApp>) {
    let Some(menu) = &mut app.popup_menu else {
        return;
    };
    let Some(item) = menu.items.get(index) else {
        return;
    };
    let (enabled, nested) = (!item.disabled, item.submenu.is_some());
    menu.selection = enabled.then_some(index);
    if enabled && nested {
        open_submenu(app, index, window, cx);
    } else if menu.open.is_some() {
        if submenu_field_focused(app, window, cx) {
            if let Some(menu) = &app.popup_menu {
                menu.focus.focus(window, cx);
            }
        }
        if let Some(menu) = &mut app.popup_menu {
            menu.open = None;
        }
    }
    cx.notify();
}

#[cfg(test)]
mod aim_tests {
    use super::aims_at;
    use gpui_kit::{point, px, size, Bounds};

    #[test]
    fn a_pointer_heading_right_into_the_submenu_aims_at_it() {
        let panel = Bounds::new(point(px(300.), px(100.)), size(px(200.), px(300.)));
        // Down and to the right, toward the panel's left edge.
        assert!(aims_at(
            point(px(200.), px(150.)),
            point(px(220.), px(170.)),
            panel
        ));
        // Straight down along the menu, away from the panel.
        assert!(!aims_at(
            point(px(200.), px(150.)),
            point(px(200.), px(190.)),
            panel
        ));
        // Left, back into the menu.
        assert!(!aims_at(
            point(px(200.), px(150.)),
            point(px(180.), px(150.)),
            panel
        ));
        // No panel painted yet.
        assert!(!aims_at(
            point(px(200.), px(150.)),
            point(px(220.), px(150.)),
            Bounds::default()
        ));
    }
}

pub(crate) fn render(
    app: &SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let menu = app.popup_menu.as_ref()?;
    if crate::ui::mobile_layout() {
        return Some(render_sheet(app, menu, window, cx));
    }
    let viewport = window.viewport_size();
    let height = (viewport.height - px(24.))
        .min(px(if crate::ui::mobile_layout() {
            360.
        } else {
            440.
        }))
        .max(px(0.));
    // Phones keep the top of the panel below the status bar; desktop has no safe area.
    let margin = Edges {
        top: px(crate::safe_area().0) + MARGIN,
        ..Edges::all(MARGIN)
    };
    let anchor = menu.anchor;
    let selected = menu.selection;
    let open = menu.open.as_ref();
    let open_index = open.map(|open| open.index);

    let mut rows = Vec::new();
    for (index, item) in menu.items.iter().enumerate() {
        let cell = menu.rows[index].clone();
        let enabled = !item.disabled;
        let highlighted = enabled && (selected == Some(index) || open_index == Some(index));
        if item.separator {
            rows.push(
                div()
                    .my_1()
                    .h(px(1.))
                    .w_full()
                    .flex_shrink_0()
                    .bg(rgba(0xFFFFFF1A))
                    .into_any_element(),
            );
        }
        if item.heading {
            rows.push(
                div()
                    .on_prepaint(move |rect, _, _| cell.set(rect))
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xB3B3B3))
                    .child(item.label.clone())
                    .into_any_element(),
            );
            continue;
        }
        let row = row_base(index, enabled)
            .role(if item.checked.is_some() {
                Role::MenuItemRadio
            } else {
                Role::MenuItem
            })
            .aria_label(item.label.clone())
            .aria_selected(selected == Some(index))
            .when_some(item.checked, |d, checked| {
                d.aria_toggled(if checked {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
            })
            .when(highlighted, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
            .on_prepaint(move |rect, _, _| cell.set(rect))
            .on_click(cx.listener(move |app, _, window, cx| choose(app, index, window, cx)))
            .when_some(item.icon, |d, path| {
                d.child(
                    svg()
                        .path(path)
                        .size(px(16.))
                        .flex_shrink_0()
                        .text_color(rgba(0xFFFFFFE6)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(
                        item.active || (item.checkbox && item.checked == Some(true)),
                        |d| d.text_color(rgb(ACCENT)),
                    )
                    .child(item.label.clone()),
            )
            .when(item.checkbox, |d| {
                d.child(check_box(item.checked == Some(true)))
            })
            .when(!item.checkbox && item.checked == Some(true), |d| {
                d.child(glyph("check", 16., encore::TEXT_BRIGHT_ACCENT))
            })
            .when(item.submenu.is_some(), |d| {
                d.child(glyph("caret-right", 16., TEXT_PRIMARY).flex_shrink_0())
            });
        rows.push(row.into_any_element());
    }

    let items = div()
        .id("items")
        .max_h(height)
        .p_1()
        .overflow_y_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&menu.scroll)
        .children(rows);

    let mut panel = surface()
        .id((ElementId::from(menu.id.clone()), "popup"))
        .role(Role::Menu)
        .min_w(menu.width)
        .max_w(MAX_WIDTH)
        .occlude()
        .track_focus(&menu.focus)
        .on_key_down(cx.listener(handle_key))
        .on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, window, cx| {
            let in_trigger =
                matches!(anchor, AnchorAt::Trigger(bounds) if bounds.contains(&event.position));
            let in_submenu = app
                .popup_menu
                .as_ref()
                .and_then(|menu| menu.open.as_ref())
                .is_some_and(|open| open.panel.get().contains(&event.position));
            if !in_trigger && !in_submenu {
                dismiss(app, true, window, cx);
            }
        }))
        .child(items);

    if let (Some(open), Some(parent)) = (open, open_index) {
        if let Some(sub) = render_submenu(menu, open, parent, height, window, cx) {
            let cell = menu.rows[parent].get();
            panel = panel.child(
                deferred(
                    anchored()
                        .snap_to_window_with_margin(margin)
                        .attach(cell, Anchor::TopRight)
                        .offset(point(SUBMENU_GAP, px(0.)))
                        .child(sub),
                )
                .with_priority(POPUP_PRIORITY),
            );
        }
    }

    let anchored = anchored().snap_to_window_with_margin(margin);
    let anchored = match anchor {
        AnchorAt::Trigger(bounds) => anchored
            .attach(bounds, Anchor::BottomLeft)
            .offset(point(px(0.), px(4.))),
        AnchorAt::Pointer(point) => anchored.position(point),
    };
    // One listener follows the pointer over the whole window, so moving between the menu, the
    // gap and the submenu never depends on which element saw the pointer last.
    let view = cx.entity().downgrade();
    let pointer = canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let view = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button.is_none() {
                    let _ =
                        view.update(cx, |app, cx| track_pointer(app, event.position, window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0();
    Some(
        div()
            .absolute()
            .inset_0()
            .child(pointer)
            .child(deferred(anchored.child(panel)).with_priority(POPUP_PRIORITY)),
    )
}

/// Phones: the menu is a bottom sheet of full-width rows. A submenu replaces the rows, behind a
/// back row. Tapping outside the sheet closes the menu, as a scrim tap does.
fn render_sheet(
    app: &SurcoApp,
    menu: &Menu,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let mut header = None;
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(open) = menu.open.as_ref() {
        let parent = open.index;
        let label = menu
            .items
            .get(parent)
            .map(|item| item.label.clone())
            .unwrap_or_default();
        rows.push(
            row_base(SharedString::from("sheet-back"), true)
                .min_h(px(52.))
                .px_4()
                .py_0()
                .gap_4()
                .text_size(px(16.))
                .on_click(cx.listener(|app, _, window, cx| close_submenu(app, window, cx)))
                .child(glyph("chevron-left", 22., TEXT_PRIMARY).flex_shrink_0())
                .child(div().flex_1().min_w_0().truncate().child(label))
                .into_any_element(),
        );
        if let Some(input) = &open.query {
            rows.push(
                div()
                    .px_4()
                    .py_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .h(px(40.))
                            .px_3()
                            .gap_2()
                            .rounded(px(encore::RADIUS_BASE))
                            .bg(rgba(encore::BACKGROUND_TINTED_BASE))
                            .flex()
                            .items_center()
                            .text_sm()
                            .child(
                                svg()
                                    .path("surco/search.svg")
                                    .size(px(16.))
                                    .flex_shrink_0()
                                    .text_color(rgb(0xB3B3B3)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(input).appearance(false)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let query = open
            .query
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
            .unwrap_or_default();
        for (child, item) in submenu_rows(menu, parent, &query) {
            if item.separator {
                rows.push(sheet_rule());
            }
            rows.push(
                sheet_row(SharedString::from(format!("sheet:{parent}:{child}")), &item)
                    .on_click(cx.listener(move |app, _, window, cx| {
                        choose_sub(app, parent, child, window, cx)
                    }))
                    .into_any_element(),
            );
        }
    } else {
        for (index, item) in menu.items.iter().enumerate() {
            if item.heading && index == 0 {
                header = Some(
                    div()
                        .px_4()
                        .pt_4()
                        .pb_2()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(item.label.clone()),
                );
                continue;
            }
            if item.separator {
                rows.push(sheet_rule());
            }
            if item.heading {
                rows.push(
                    div()
                        .px_4()
                        .pt_3()
                        .pb_1()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xB3B3B3))
                        .child(item.label.clone())
                        .into_any_element(),
                );
                continue;
            }
            rows.push(
                sheet_row(SharedString::from(format!("sheet:{index}")), item)
                    .on_click(cx.listener(move |app, _, window, cx| choose(app, index, window, cx)))
                    .into_any_element(),
            );
        }
    }

    let content = div()
        .id("menu-sheet-panel")
        .track_focus(&menu.focus)
        .on_key_down(cx.listener(handle_key))
        .flex()
        .flex_col()
        .min_h_0()
        .children(header)
        .child(
            div()
                .id("menu-sheet-scroll")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows),
        );
    sheet(
        "menu-sheet",
        content,
        Some("popup-menu-close"),
        SheetSize::Content,
        app.bridge.state.motion,
        window,
        cx,
    )
}

/// A phone row: Spotify's 52px row with a 16px gutter, a 22px icon and a 16px label.
fn sheet_row(id: SharedString, item: &Item) -> Stateful<Div> {
    let enabled = !item.disabled;
    let checked = item.checked == Some(true);
    row_base(id, enabled)
        .min_h(px(52.))
        .px_4()
        .py_0()
        .gap_4()
        .text_size(px(16.))
        .when(!enabled, |d| d.opacity(0.4))
        .role(if item.checked.is_some() {
            Role::MenuItemRadio
        } else {
            Role::MenuItem
        })
        .aria_label(item.label.clone())
        .when_some(item.icon, |d, path| {
            d.child(
                svg()
                    .path(path)
                    .size(px(22.))
                    .flex_shrink_0()
                    .text_color(rgba(0xFFFFFFE6)),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(item.active || (item.checkbox && checked), |d| {
                    d.text_color(rgb(ACCENT))
                })
                .child(item.label.clone()),
        )
        .when(item.checkbox, |d| d.child(check_box(checked)))
        .when(!item.checkbox && checked, |d| {
            d.child(glyph("check", 18., encore::TEXT_BRIGHT_ACCENT))
        })
        .when(item.submenu.is_some(), |d| {
            d.child(glyph("caret-right", 18., TEXT_PRIMARY).flex_shrink_0())
        })
}

fn sheet_rule() -> AnyElement {
    div()
        .my_2()
        .h(px(1.))
        .w_full()
        .flex_shrink_0()
        .bg(rgba(0xFFFFFF1A))
        .into_any_element()
}

/// Phones: the back row closes the submenu that replaced the rows.
fn close_submenu(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) {
    let field = submenu_field_focused(app, window, cx);
    let Some(menu) = &mut app.popup_menu else {
        return;
    };
    if field {
        menu.focus.focus(window, cx);
    }
    menu.open = None;
    cx.notify();
}

/// The panel of an open submenu: its search field fixed on top, then its rows in a list that
/// scrolls under a thin scrollbar and up and down arrows where there is more to see.
fn render_submenu(
    menu: &Menu,
    open: &Open,
    parent: usize,
    height: Pixels,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Stateful<Div>> {
    menu.items.get(parent)?.submenu.as_ref()?;
    let query = open
        .query
        .as_ref()
        .map(|input| input.read(cx).value().to_string())
        .unwrap_or_default();
    let panel_cell = open.panel.clone();
    let mut head = None;
    if let Some(input) = &open.query {
        let focus = input.read(cx).focus_handle(cx);
        if open.focus_pending.replace(false) {
            focus.focus(window, cx);
        }
        // Spotify's field: 40px, 12px from its magnifier to its text, placeholder #b3b3b3.
        head = Some(
            div().px_1().pb_1().w_full().flex_shrink_0().child(
                div()
                    .h(px(40.))
                    .px_3()
                    .gap_2()
                    .rounded(px(encore::RADIUS_BASE))
                    .bg(rgba(encore::BACKGROUND_TINTED_BASE))
                    .flex()
                    .items_center()
                    .text_sm()
                    .child(
                        svg()
                            .path("surco/search.svg")
                            .size(px(16.))
                            .flex_shrink_0()
                            .text_color(rgb(0xB3B3B3)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(input).appearance(false)),
                    ),
            ),
        );
    }
    let mut rows = Vec::new();
    for (position, (child, item)) in submenu_rows(menu, parent, &query).into_iter().enumerate() {
        let enabled = !item.disabled;
        if item.separator {
            rows.push(
                div()
                    .my_1()
                    .h(px(1.))
                    .w_full()
                    .flex_shrink_0()
                    .bg(rgba(0xFFFFFF1A))
                    .into_any_element(),
            );
        }
        let highlighted = open.highlight == Some(position);
        let mut row = row_base(SharedString::from(format!("sub:{parent}:{child}")), enabled)
            .aria_label(item.label.clone())
            .when(item.checked == Some(true) || highlighted, |d| {
                d.bg(rgba(encore::BACKGROUND_TINTED_BASE))
            })
            .on_click(
                cx.listener(move |app, _, window, cx| choose_sub(app, parent, child, window, cx)),
            );
        if let Some(path) = item.icon {
            row = row.child(
                svg()
                    .path(path)
                    .size(px(16.))
                    .flex_shrink_0()
                    .text_color(rgba(0xFFFFFFE6)),
            );
        }
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(item.label.clone()),
        );
        rows.push(row.into_any_element());
    }

    // Spotify's scrollbar: a thin #ffffff4d thumb on a transparent track, shown on hover.
    let scrollbar = div().absolute().inset_0().child(
        Scrollbar::vertical(&open.scroll)
            .id(("submenu-scrollbar", parent))
            .viewport_from_layout()
            .styles(|styles| {
                styles
                    .track(|style| style.bg(transparent_black()))
                    .thumb(|style| style.bg(rgba(0xFFFFFF4D)))
                    .thumb_hover(|style| style.bg(rgba(0xFFFFFF4D)))
                    .thumb_active(|style| style.bg(rgba(0xFFFFFF4D)))
            }),
    );
    let list = div()
        .id("submenu-items")
        .max_h((height - px(52.)).max(px(0.)))
        .overflow_y_scroll()
        .track_scroll(&open.scroll)
        .flex()
        .flex_col()
        .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
        .children(rows)
        .child(scrollbar);

    // Carets show only while the list has more above or below, and hover scrolls it.
    let offset = open.scroll.offset().y;
    let max = open.scroll.max_offset().y;
    let can_up = offset < px(-0.5);
    let can_down = max + offset > px(0.5);
    let arrow = |up: bool| {
        let epoch = open.arrows[usize::from(!up)].clone();
        let weak = Rc::downgrade(&epoch);
        let scroll = open.scroll.clone();
        let turn = if up { -FRAC_PI_2 } else { FRAC_PI_2 };
        div()
            .id(if up { "submenu-up" } else { "submenu-down" })
            .absolute()
            .left_0()
            .right_0()
            .h(px(16.))
            .when(up, |d| d.top_0())
            .when(!up, |d| d.bottom_0())
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(encore::CONTEXT_MENU_BG))
            .child(
                glyph("chevron-right", 16., 0xB3B3B3)
                    .with_transformation(Transformation::rotate(radians(turn))),
            )
            .on_hover(cx.listener(move |_, entered: &bool, _, cx| {
                let next = epoch.get().wrapping_add(1);
                epoch.set(next);
                if *entered {
                    scroll_while_hovered(weak.clone(), next, scroll.clone(), up, cx);
                }
            }))
    };
    let mut body = div().relative().min_h_0().child(list);
    if can_up {
        body = body.child(arrow(true));
    }
    if can_down {
        body = body.child(arrow(false));
    }

    Some(
        surface()
            .id((ElementId::from(menu.id.clone()), "submenu"))
            .role(Role::Menu)
            .min_w(px(200.))
            .max_w(MAX_WIDTH)
            .p_1()
            .occlude()
            .children(head)
            .child(body)
            .on_prepaint(move |rect, _, _| panel_cell.set(rect)),
    )
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob import would bring gpui's `test` macro over the built-in `#[test]`.
    use super::{first_visible, list_child_index, Item};
    use crate::host::SurcoApp;
    use gpui_kit::Context;

    fn row(label: &str) -> Item {
        Item::new(label, |_: &mut SurcoApp, _: &mut Context<SurcoApp>| {}).searchable()
    }

    #[test]
    fn enter_runs_the_first_visible_row() {
        let items = vec![row("Rock"), row("Jazz"), row("Rock Classics")];
        assert_eq!(first_visible(&items, ""), Some(0));
        assert_eq!(first_visible(&items, "  JAZ "), Some(1));
        assert_eq!(first_visible(&items, "rock"), Some(0));
        assert_eq!(first_visible(&items, "classics"), Some(2));
    }

    #[test]
    fn enter_does_nothing_when_no_row_matches() {
        let items = vec![row("Rock"), row("Jazz")];
        assert_eq!(first_visible(&items, "metal"), None);
        assert_eq!(first_visible(&[], ""), None);
    }

    #[test]
    fn rows_that_are_not_searchable_stay_visible() {
        let items = vec![
            row("Rock"),
            Item::new(
                "Create folder",
                |_: &mut SurcoApp, _: &mut Context<SurcoApp>| {},
            ),
        ];
        assert_eq!(first_visible(&items, "zzz"), Some(1));
    }

    #[test]
    fn list_child_index_counts_field_and_separators() {
        let rows = vec![
            (0, row("a")),
            (1, row("b").separator_before()),
            (2, row("c")),
        ];
        assert_eq!(list_child_index(&rows, 0, false), 0);
        assert_eq!(list_child_index(&rows, 0, true), 1);
        assert_eq!(list_child_index(&rows, 1, false), 2);
        assert_eq!(list_child_index(&rows, 2, true), 4);
    }
}
