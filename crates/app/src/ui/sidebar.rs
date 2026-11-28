use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::{state::{Entry, Filter}, SIDE_RAIL_WIDTH};

use crate::host::SurcoApp;
use super::{button, pane, text};

pub(super) fn render(app: &SurcoApp, width: f32, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let sidebar = pane()
        .w(px(if state.library_open { state.left_width.min(width * 0.27) } else { SIDE_RAIL_WIDTH }))
        .flex_shrink_0().p_2().gap_2()
        .child(button("toggle-library-open", if state.library_open { "«" } else { "»" }, cx));
    if !state.library_open {
        return sidebar.child(button("liked", "♥", cx)).child(button("downloads", "↓", cx));
    }
    let filters = [
        (Filter::All, "filter:all", text("common-all")),
        (Filter::Lists, "filter:lists", text("common-playlist")),
        (Filter::Artists, "filter:artists", text("common-artists")),
        (Filter::Albums, "filter:albums", text("common-albums")),
    ];
    sidebar
        .child(div().font_weight(FontWeight::BOLD).child(text("common-library")))
        .child(div().flex().flex_wrap().children(filters.map(|(filter, id, label)| {
            let control = button(id, label, cx);
            if state.filter == filter { control.selected(true) } else { control }
        })))
        .child(div().id("library-rows").min_h_0().flex_1().overflow_y_scroll().flex().flex_col().items_start()
            .child(button("liked", text("common-liked-songs"), cx))
            .child(button("downloads", text("common-downloads"), cx))
            .children(state.collection.playlists.iter().enumerate().filter(|_| matches!(state.filter, Filter::All | Filter::Lists))
                .map(|(index, playlist)| button(format!("playlist:{index}"), playlist.name.clone(), cx)))
            .children(state.collection.kept.iter().enumerate().filter(|(_, entry)| match state.filter {
                Filter::All => true,
                Filter::Lists => false,
                Filter::Artists => matches!(entry, Entry::Artist(_)),
                Filter::Albums => matches!(entry, Entry::Album(_)),
            }).map(|(index, entry)| button(format!("kept:{index}"), entry.title().to_owned(), cx))))
        .child(div().flex().flex_wrap()
            .child(button("playlist-new", text("common-create-playlist"), cx))
            .child(button("import-open", text("common-import"), cx)))
}
