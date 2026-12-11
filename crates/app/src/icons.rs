//! Embedded Surco SVG icon asset source and crisp vector icon helpers with anchored GPUI tooltips.

use std::borrow::Cow;

use gpui_kit::{
    component::{hover_card::HoverCard, Placement},
    prelude::*,
    *,
};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

const PLAY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M4 2.5v11l9.5-5.5Z"/></svg>"#;
const PAUSE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="3.5" y="2.5" width="3.25" height="11" rx="0.75"/><rect x="9.25" y="2.5" width="3.25" height="11" rx="0.75"/></svg>"#;
const HEART_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><path d="M8 13.75 2.4 8.4A3.6 3.6 0 0 1 7.5 3.3L8 3.85l.5-.55a3.6 3.6 0 0 1 5.1 5.1Z"/></svg>"#;
const HEART_FILL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M8 14 2.15 8.4A3.75 3.75 0 0 1 7.45 3.1L8 3.7l.55-.6a3.75 3.75 0 0 1 5.3 5.3Z"/></svg>"#;
const MUSIC_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6 12V3.5l7-1.25V10.5"/><circle cx="4.25" cy="12" r="1.75"/><circle cx="11.25" cy="10.5" r="1.75"/></svg>"#;
const SORT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M2.5 4h11M2.5 8h7.5M2.5 12h4.5"/></svg>"#;
const CLOCK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 4.5V8l2.5 1.5"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2.5 5.5 8 11l5.5-5.5"/></svg>"#;
const MORE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><circle cx="3" cy="8" r="1.35"/><circle cx="8" cy="8" r="1.35"/><circle cx="13" cy="8" r="1.35"/></svg>"#;
const CARET_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M5 14l6-6-6-6z"/></svg>"#;
const DISC_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="8" cy="8" r="6"/><circle cx="8" cy="8" r="2"/></svg>"#;
const QUEUE_ADD_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M2 13h12M2 9h12M8 5h6M4 2v6M1 5h6"/></svg>"#;
const ARROW_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.5v10.5M3.5 8.75 8 13.25l4.5-4.5"/></svg>"#;
const ARROW_UP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M8 13.5V3M3.5 7.25 8 2.75l4.5 4.5"/></svg>"#;
const SPARKLE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M12 1.5c.8 6.2 4.3 9.7 10.5 10.5-6.2.8-9.7 4.3-10.5 10.5-.8-6.2-4.3-9.7-10.5-10.5C7.7 11.2 11.2 7.7 12 1.5Z"/></svg>"#;
/// A pointing hand, tilted toward its fingertip, for the Wrapped swipe hint.
const HAND_POINT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path transform="rotate(-25 12 12)" d="M7 3.2a1.7 1.7 0 0 1 3.4 0v7a1.6 1.6 0 0 1 3.2.2v.6a1.5 1.5 0 0 1 3 .3v.7a1.4 1.4 0 0 1 2.8.4v4.1c0 3.3-2.5 5.6-5.7 5.6h-1.5c-2 0-3.4-.9-4.5-2.5l-3.6-5.2a1.6 1.6 0 0 1 2.4-2.1l.5.6Z"/></svg>"#;
/// Surco's own mark: the app icon's seven symmetric sound bars.
const BRAND_MARK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M2 10.8a1 1 0 0 1 2 0V13.2a1 1 0 0 1-2 0ZM5 8.8a1 1 0 0 1 2 0V15.2a1 1 0 0 1-2 0ZM8 6.8a1 1 0 0 1 2 0V17.2a1 1 0 0 1-2 0ZM11 4a1 1 0 0 1 2 0V20a1 1 0 0 1-2 0ZM14 6.8a1 1 0 0 1 2 0V17.2a1 1 0 0 1-2 0ZM17 8.8a1 1 0 0 1 2 0V15.2a1 1 0 0 1-2 0ZM20 10.8a1 1 0 0 1 2 0V13.2a1 1 0 0 1-2 0Z"/></svg>"#;

/// Serves Surco's bundled vector glyphs under `surco/<name>.svg` and falls back to GPUI Kit assets.
pub struct SurcoAssets;

gpui_kit::assets::icon_assets!(DetailMenuIcons, [Copy, UserPlus, UserMinus, Trash]);

fn embedded(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "add-circle.svg" => include_bytes!("../assets/icons/glyph/add-circle.svg"),
        "added-circle.svg" => include_bytes!("../assets/icons/glyph/added-circle.svg"),
        "arrow-down.svg" => ARROW_DOWN_SVG,
        "arrow-up.svg" => ARROW_UP_SVG,
        "backward.svg" => include_bytes!("../assets/icons/glyph/backward.svg"),
        "bell-fill.svg" => include_bytes!("../assets/icons/glyph/bell-fill.svg"),
        "bell.svg" => include_bytes!("../assets/icons/glyph/bell.svg"),
        "brand-mark.svg" => BRAND_MARK_SVG,
        // The platforms' own marks, from Simple Icons (CC0), for the import's tiles.
        "brand-spotify.svg" => include_bytes!("../assets/icons/brand/spotify.svg"),
        "brand-applemusic.svg" => include_bytes!("../assets/icons/brand/applemusic.svg"),
        "brand-youtubemusic.svg" => include_bytes!("../assets/icons/brand/youtubemusic.svg"),
        "brand-deezer.svg" => include_bytes!("../assets/icons/brand/deezer.svg"),
        "brand-lastdotfm.svg" => include_bytes!("../assets/icons/brand/lastdotfm.svg"),
        "hand-point.svg" => HAND_POINT_SVG,
        "browse-fill.svg" => include_bytes!("../assets/icons/glyph/browse-fill.svg"),
        "browse.svg" => include_bytes!("../assets/icons/glyph/browse.svg"),
        "caret-right.svg" => CARET_RIGHT_SVG,
        "check.svg" => include_bytes!("../assets/icons/glyph/check.svg"),
        "chevron-down.svg" => CHEVRON_DOWN_SVG,
        "chevron-left.svg" => include_bytes!("../assets/icons/glyph/chevron-left.svg"),
        "chevron-right.svg" => include_bytes!("../assets/icons/glyph/chevron-right.svg"),
        "clock.svg" => CLOCK_SVG,
        "close.svg" => include_bytes!("../assets/icons/glyph/close.svg"),
        "connect-device.svg" => include_bytes!("../assets/icons/glyph/connect-device.svg"),
        "copy-pair.svg" => include_bytes!("../assets/icons/glyph/copy-pair.svg"),
        "create-folder.svg" => include_bytes!("../assets/icons/glyph/create-folder.svg"),
        "create-mixed.svg" => include_bytes!("../assets/icons/glyph/create-mixed.svg"),
        "create-playlist.svg" => include_bytes!("../assets/icons/glyph/create-playlist.svg"),
        "disc.svg" => DISC_SVG,
        "display.svg" => include_bytes!("../assets/icons/glyph/display.svg"),
        "download-circle.svg" => include_bytes!("../assets/icons/glyph/download-circle.svg"),
        "download.svg" => include_bytes!("../assets/icons/glyph/download.svg"),
        "downloaded.svg" => include_bytes!("../assets/icons/glyph/downloaded.svg"),
        "equalizer.svg" => include_bytes!("../assets/icons/glyph/equalizer.svg"),
        "forward.svg" => include_bytes!("../assets/icons/glyph/forward.svg"),
        "friends.svg" => include_bytes!("../assets/icons/glyph/users-round.svg"),
        "fullscreen.svg" => include_bytes!("../assets/icons/glyph/fullscreen.svg"),
        "handoff.svg" => include_bytes!("../assets/icons/glyph/handoff.svg"),
        "heart.svg" => HEART_SVG,
        "heart-fill.svg" => HEART_FILL_SVG,
        "home-fill.svg" => include_bytes!("../assets/icons/glyph/home-fill.svg"),
        "home.svg" => include_bytes!("../assets/icons/glyph/home.svg"),
        "info.svg" => include_bytes!("../assets/icons/glyph/info.svg"),
        "library-collapse.svg" => include_bytes!("../assets/icons/glyph/library-collapse.svg"),
        "library-expand.svg" => include_bytes!("../assets/icons/glyph/library-expand.svg"),
        "library.svg" => include_bytes!("../assets/icons/glyph/library.svg"),
        "languages.svg" => include_bytes!("../assets/icons/languages.svg"),
        "listen.svg" => include_bytes!("../assets/icons/glyph/listen.svg"),
        "menu-add-queue.svg" => include_bytes!("../assets/icons/glyph/menu-add-queue.svg"),
        "menu-create-playlist.svg" => {
            include_bytes!("../assets/icons/glyph/menu-create-playlist.svg")
        }
        "menu-delete.svg" => include_bytes!("../assets/icons/glyph/menu-delete.svg"),
        "menu-exclude.svg" => include_bytes!("../assets/icons/glyph/menu-exclude.svg"),
        "menu-folder.svg" => include_bytes!("../assets/icons/glyph/menu-folder.svg"),
        "menu-invite.svg" => include_bytes!("../assets/icons/glyph/menu-invite.svg"),
        "menu-lock.svg" => include_bytes!("../assets/icons/glyph/menu-lock.svg"),
        "menu-pin.svg" => include_bytes!("../assets/icons/glyph/menu-pin.svg"),
        "menu-plus.svg" => include_bytes!("../assets/icons/glyph/menu-plus.svg"),
        "menu-profile.svg" => include_bytes!("../assets/icons/glyph/menu-profile.svg"),
        "menu-share.svg" => include_bytes!("../assets/icons/glyph/menu-share.svg"),
        "menu-unlock.svg" => include_bytes!("../assets/icons/glyph/menu-unlock.svg"),
        "microphone.svg" => include_bytes!("../assets/icons/glyph/microphone.svg"),
        "minimize.svg" => include_bytes!("../assets/icons/glyph/minimize.svg"),
        "moon.svg" => include_bytes!("../assets/icons/glyph/moon.svg"),
        "more.svg" => MORE_SVG,
        "music-notes.svg" => include_bytes!("../assets/icons/glyph/music-notes.svg"),
        "music.svg" => MUSIC_SVG,
        "next.svg" => include_bytes!("../assets/icons/glyph/next.svg"),
        "now-playing-view.svg" => include_bytes!("../assets/icons/glyph/now-playing-view.svg"),
        "panel-right.svg" => include_bytes!("../assets/icons/glyph/panel-right.svg"),
        "pause.svg" => PAUSE_SVG,
        "pencil.svg" => include_bytes!("../assets/icons/glyph/pencil.svg"),
        "picture.svg" => include_bytes!("../assets/icons/glyph/picture.svg"),
        "play.svg" => PLAY_SVG,
        "plus.svg" => include_bytes!("../assets/icons/glyph/plus.svg"),
        "previous.svg" => include_bytes!("../assets/icons/glyph/previous.svg"),
        "profile.svg" => include_bytes!("../assets/icons/glyph/profile.svg"),
        "qr-code.svg" => include_bytes!("../assets/icons/glyph/qr-code.svg"),
        "queue-add.svg" => QUEUE_ADD_SVG,
        "queue.svg" => include_bytes!("../assets/icons/glyph/queue.svg"),
        "repeat-one.svg" => include_bytes!("../assets/icons/glyph/repeat-one.svg"),
        "repeat.svg" => include_bytes!("../assets/icons/glyph/repeat.svg"),
        "replay.svg" => include_bytes!("../assets/icons/glyph/replay.svg"),
        "search.svg" => include_bytes!("../assets/icons/glyph/search.svg"),
        "settings.svg" => include_bytes!("../assets/icons/glyph/settings.svg"),
        "share-2.svg" => include_bytes!("../assets/icons/share-2.svg"),
        "shuffle-smart.svg" => include_bytes!("../assets/icons/glyph/shuffle-smart.svg"),
        "shuffle.svg" => include_bytes!("../assets/icons/glyph/shuffle.svg"),
        "sleep-timer.svg" => CLOCK_SVG,
        "sort.svg" => SORT_SVG,
        "sparkle.svg" => SPARKLE_SVG,
        "together.svg" => include_bytes!("../assets/icons/glyph/together.svg"),
        "video.svg" => include_bytes!("../assets/icons/glyph/video.svg"),
        "view-compact-grid.svg" => include_bytes!("../assets/icons/glyph/view-compact-grid.svg"),
        "view-compact-list.svg" => include_bytes!("../assets/icons/glyph/view-compact-list.svg"),
        "view-grid.svg" => include_bytes!("../assets/icons/glyph/view-grid.svg"),
        "volume-high.svg" => include_bytes!("../assets/icons/glyph/volume-high.svg"),
        "volume-low.svg" => include_bytes!("../assets/icons/glyph/volume-low.svg"),
        "volume-off.svg" => include_bytes!("../assets/icons/glyph/volume-off.svg"),
        _ => return None,
    })
}

// Accept the extracted, monochrome path-only wrapper, not arbitrary SVG content.
fn encore_glyph(bytes: &[u8]) -> Option<()> {
    let svg = std::str::from_utf8(bytes).ok()?.trim();
    let (root, paths) = svg.strip_suffix("</svg>")?.split_once('>')?;
    if ![16, 24].into_iter().any(|n| {
        root == format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{n}" height="{n}" viewBox="0 0 {n} {n}" fill="currentColor""#
        )
    }) {
        return None;
    }
    let mut rest = paths.trim_start();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let (data, tail) = rest.strip_prefix(r#"<path d=""#)?.split_once('"')?;
        if !data.starts_with(['M', 'm'])
            || !data.bytes().any(|b| b.is_ascii_digit())
            || !data.bytes().all(|b| {
                b.is_ascii_digit()
                    || b.is_ascii_whitespace()
                    || b"MmZzLlHhVvCcSsQqTtAaEe.,+-".contains(&b)
            })
        {
            return None;
        }
        rest = tail.strip_prefix("/>")?.trim_start();
    }
    Some(())
}

fn local_glyph(path: &str) -> Option<Vec<u8>> {
    let name = path.strip_prefix("surco/")?;
    // Keep Surco's slider-shaped equalizer glyph (no Spotify equalizer icon exists).
    if name == "equalizer.svg" {
        return None;
    }
    let bytes = crate::theme::read_local_encore(name, 16 * 1024)?;
    encore_glyph(&bytes)?;
    Some(bytes)
}

impl AssetSource for SurcoAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix("surco-bundled/") {
            return Ok(embedded(name).map(Cow::Borrowed));
        }
        if let Some(bytes) = path.strip_prefix("surco/").and_then(embedded) {
            return Ok(Some(match local_glyph(path) {
                Some(local) => Cow::Owned(local),
                None => Cow::Borrowed(bytes),
            }));
        }
        let path = if path == "surco/copy.svg" {
            "icons/copy.svg"
        } else {
            path
        };
        if let Some(bytes) = DetailMenuIcons.load(path)? {
            return Ok(Some(bytes));
        }
        // The complete catalog: `Assets` embeds only the default subset, so menu icons like `icons/lock.svg` were missing.
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

pub(crate) fn glyph(name: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(format!("surco/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

pub(crate) fn bundled_glyph(name: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(format!("surco-bundled/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

pub(crate) fn icon_btn(
    id: impl Into<SharedString>,
    icon_name: &'static str,
    tip: impl Into<SharedString>,
    icon_size: f32,
    box_size: f32,
    active: bool,
    disabled: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    icon_btn_at(
        id,
        icon_name,
        tip,
        Placement::Top,
        icon_size,
        box_size,
        active,
        disabled,
        cx,
    )
}

/// Anchored circular icon button. Drawn directly rather than with gpui_kit's `Button`, whose
/// small size pins the icon to a 14px box, so `icon_size` is honoured. The tooltip is anchored
/// centred above or below the button, in Spotify's style.
pub(crate) fn icon_btn_at(
    id: impl Into<SharedString>,
    icon_name: &'static str,
    tip: impl Into<SharedString>,
    placement: Placement,
    icon_size: f32,
    box_size: f32,
    active: bool,
    disabled: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let id = id.into();
    let action = id.to_string();
    let group = SharedString::from(format!("icon-btn:{id}"));
    let color = if disabled {
        TEXT_MUTED
    } else if active && icon_name == "added-circle" {
        crate::theme::ACCENT
    } else if active {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    // Only idle buttons react to hover: the glyph brightens and the ghost surface appears.
    let hover = !active && !disabled;

    let btn = div()
        .id(id.clone())
        .group(group.clone())
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(box_size))
        .rounded_full()
        .when(!disabled, |d| d.cursor_pointer())
        .when(hover, |d| d.hover(|s| s.bg(rgba(0x26262680))))
        .child(glyph(icon_name, icon_size, color).when(hover, |g| {
            g.group_hover(group, |s| s.text_color(rgb(TEXT_PRIMARY)))
        }))
        .when(!disabled, |d| {
            d.on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            }))
        });

    div()
        .relative()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(tip_at(btn, format!("tip:{id}"), tip, placement))
        .when(active && !disabled && placement == Placement::Top, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(px(1.))
                    .size(px(3.5))
                    .rounded_full()
                    .bg(rgb(crate::theme::ACCENT)),
            )
        })
}

pub(crate) fn with_tooltip(el: Stateful<Div>, tip: impl Into<SharedString>) -> Stateful<Div> {
    el.tooltip(spotify_tip(tip.into()))
}

/// Spotify desktop tooltip: #282828 box, white 14px text, 4px radius, no border, 200ms fade.
pub(crate) fn spotify_tip(
    text: SharedString,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| SpotifyTip { text: text.clone() }).into()
}

const TIP_SHADOW_ROOM: f32 = 12.;

/// A tooltip anchored to its trigger's bounds: centred above (`Placement::Top`) or below the
/// control, unlike the native `.tooltip` which spawns at the mouse cursor.
pub(crate) fn tip_at(
    trigger: impl IntoElement + 'static,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    placement: Placement,
) -> AnyElement {
    // A phone has no hover: a touch must not leave a desktop tip hanging over the page.
    if crate::ui::mobile_layout() {
        return trigger.into_any_element();
    }
    hover_tip(trigger, id, text, placement).into_any_element()
}

/// The desktop tip card itself, for callers that style its trigger wrapper.
pub(crate) fn hover_tip(
    trigger: impl IntoElement + 'static,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    placement: Placement,
) -> HoverCard {
    let text = text.into();
    let above = placement == Placement::Top;
    HoverCard::new(id)
        // The card sits on the opposite side of the anchor: `BottomCenter` puts it above the trigger.
        .anchor(if above {
            Anchor::BottomCenter
        } else {
            Anchor::TopCenter
        })
        .appearance(false)
        .open_delay(std::time::Duration::from_millis(400))
        .close_delay(std::time::Duration::from_millis(30))
        .trigger(trigger)
        .content(move |_, _, _| {
            // The popup clips to its box, so transparent padding leaves room for the card's
            // shadows. The negative margin on the anchored side keeps the card 6px from the
            // trigger, after the popover's own 4px inset on that side.
            let inset = px(6. - 4. - TIP_SHADOW_ROOM);
            div()
                .p(px(TIP_SHADOW_ROOM))
                .when(above, |d| d.mb(inset))
                .when(!above, |d| d.mt(inset))
                .child(tip_card(text.clone()))
        })
}

struct SpotifyTip {
    text: SharedString,
}

impl Render for SpotifyTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tip_card(self.text.clone())
    }
}

pub(crate) fn tooltip_surface() -> Div {
    let shadow = |y, blur, alpha: u32| BoxShadow {
        color: rgba(alpha).into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    div()
        .rounded(px(crate::theme::encore::RADIUS_BASE))
        .bg(rgb(crate::theme::encore::CONTEXT_MENU_BG))
        .shadow(vec![
            shadow(16., 24., 0x0000004D),
            shadow(6., 8., 0x00000033),
        ])
}

/// The card shared by `spotify_tip` and `tip_at`.
fn tip_card(text: SharedString) -> impl IntoElement {
    tooltip_surface()
        .max_w(px(380.))
        .px_2()
        .py_1()
        .text_size(px(14.))
        .text_color(rgb(0xFFFFFF))
        .line_clamp(4)
        .child(text)
        .with_animation(
            "spotify-tip-fade",
            Animation::new(crate::theme::encore::MOTION_BASE).with_easing(ease_in_out),
            |el, t| el.opacity(t),
        )
}

#[cfg(test)]
mod tests {
    use super::SurcoAssets;
    use gpui_kit::AssetSource;

    #[test]
    fn encore_keeps_equalizer_on_builtin_slider_glyph() {
        let bytes = SurcoAssets.load("surco/equalizer.svg").unwrap().unwrap();
        assert!(std::str::from_utf8(&bytes).unwrap().contains("M3 1.5v13"));
    }

    #[test]
    fn encore_local_overlay_uses_only_allowed_valid_glyphs() {
        const FIXTURE: &str = concat!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" ",
            "viewBox=\"0 0 16 16\" fill=\"currentColor\"><path d=\"M2 2h12v12H2z\"/></svg>"
        );
        const ENV: &str = "SURCO_ENCORE_ASSETS";
        const PROBE: &str = "SURCO_ENCORE_TEST_PROBE";
        let load = |name| {
            SurcoAssets
                .load(&format!("surco/{name}.svg"))
                .unwrap()
                .unwrap()
        };
        if std::env::var_os(PROBE).is_some() {
            assert_eq!(&*load("search"), FIXTURE.as_bytes());
            assert_eq!(&*load("play"), FIXTURE.as_bytes());
            assert_eq!(&*load("connect-device"), FIXTURE.as_bytes());
            assert_eq!(&*load("fullscreen"), FIXTURE.as_bytes());
            let bundled_fullscreen = SurcoAssets.load("surco-bundled/fullscreen.svg").unwrap();
            assert_eq!(
                bundled_fullscreen.as_deref(),
                Some(include_bytes!("../assets/icons/glyph/fullscreen.svg").as_slice())
            );
            for name in ["home-fill", "equalizer", "close"] {
                assert!(
                    matches!(load(name), std::borrow::Cow::Borrowed(_)),
                    "{name}"
                );
            }
            assert!(!matches!(
                SurcoAssets.load("surco/../search.svg"),
                Ok(Some(_))
            ));
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let unsupported = FIXTURE.replace(
            r#"<path d="M2 2h12v12H2z"/>"#,
            r#"<image href="https://invalid.example/image.png"/>"#,
        );
        for (name, bytes) in [
            ("search", FIXTURE),
            ("play", FIXTURE),
            ("connect-device", FIXTURE),
            ("fullscreen", FIXTURE),
            ("home-fill", &unsupported),
            ("equalizer", FIXTURE),
        ] {
            std::fs::write(tmp.path().join(format!("{name}.svg")), bytes).unwrap();
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "icons::tests::encore_local_overlay_uses_only_allowed_valid_glyphs",
            ])
            .env(ENV, tmp.path())
            .env(PROBE, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn menu_icon_paths_load_from_the_gpui_kit_catalog() {
        for path in [
            "icons/copy.svg",
            "icons/folder.svg",
            "icons/folder-plus.svg",
            "icons/folder-input.svg",
            "icons/lock.svg",
            "icons/pin.svg",
            "icons/pin-off.svg",
            "icons/user-plus.svg",
            "icons/trash.svg",
            "icons/circle-minus.svg",
            "icons/list-plus.svg",
        ] {
            assert!(
                SurcoAssets.load(path).expect("asset load").is_some(),
                "missing menu icon: {path}"
            );
        }
    }

    #[test]
    fn all_chrome_icons_resolve_to_valid_svgs() {
        let used = [
            "chevron-left",
            "chevron-right",
            "home",
            "home-fill",
            "search",
            "close",
            "browse",
            "browse-fill",
            "listen",
            "bell",
            "bell-fill",
            "library",
            "plus",
            "handoff",
            "sort",
            "download",
            "heart-fill",
            "music",
            "add-circle",
            "added-circle",
            "shuffle",
            "shuffle-smart",
            "previous",
            "play",
            "pause",
            "next",
            "repeat",
            "repeat-one",
            "now-playing-view",
            "microphone",
            "queue",
            "connect-device",
            "equalizer",
            "volume-high",
            "volume-low",
            "volume-off",
            "fullscreen",
            "video",
            "clock",
            "more",
            "friends",
            "check",
            "library-collapse",
            "library-expand",
            "minimize",
            "view-compact-list",
            "view-compact-grid",
            "view-grid",
            "copy",
            "menu-add-queue",
            "menu-create-playlist",
            "menu-delete",
            "menu-exclude",
            "menu-folder",
            "menu-invite",
            "menu-lock",
            "menu-pin",
            "menu-plus",
            "menu-profile",
            "menu-share",
            "menu-unlock",
            "caret-right",
            "pencil",
            "download-circle",
            "downloaded",
            "queue",
            "profile",
            "share-2",
            "copy-pair",
            "qr-code",
            "arrow-down",
            "arrow-up",
            "sparkle",
            "brand-mark",
            "hand-point",
        ];
        for name in used {
            let bytes = SurcoAssets
                .load(&format!("surco/{name}.svg"))
                .expect("asset load")
                .unwrap_or_else(|| panic!("missing icon: {name}"));
            let text = std::str::from_utf8(&bytes).expect("utf8 svg");
            assert!(text.contains("<svg"), "icon {name} is not an SVG");
        }
    }
}
