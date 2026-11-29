use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        Icon, Sizable,
    },
    prelude::*,
    *,
};
use surco_engine::{state::{Page, State}, UiAction};

use crate::{host::SurcoApp, theme::TEXT_SECONDARY, ui::text};

type Action = (&'static str, &'static str);

fn actions(state: &State) -> Vec<Action> {
    let download = state.page_downloaded().map(|downloaded| (
        "page-download",
        if downloaded { "desktop-remove-download" } else { "desktop-download-offline" },
    ));
    match &state.page {
        Page::Artist(_) => vec![("keep", if state.keeps_page() { "native-unfollow" } else { "common-follow" })],
        Page::Album(_) => {
            let mut actions = vec![("keep", if state.keeps_page() { "native-remove-from-library" } else { "native-save-to-library" })];
            actions.extend(download);
            actions
        }
        Page::Playlist(id) => {
            let Some(playlist) = state.collection.playlist(*id) else { return Vec::new() };
            let mut actions = vec![("playlist-picture", "desktop-choose-photo")];
            // Empty playlist links aren't accepted by the engine's share-link reader.
            if !playlist.tracks.is_empty() {
                actions.push(("playlist-share", "desktop-copy-link"));
            }
            actions.push(("playlist-delete", "common-delete"));
            actions.extend(download);
            actions
        }
        _ => Vec::new(),
    }
}

#[derive(Clone)]
enum Target {
    Artist(String),
    Album(String),
    Playlist(u64),
}

impl Target {
    fn from_page(page: &Page) -> Option<Self> {
        match page {
            Page::Artist(artist) => Some(Self::Artist(artist.id.clone())),
            Page::Album(album) => Some(Self::Album(album.id.clone())),
            Page::Playlist(id) => Some(Self::Playlist(*id)),
            _ => None,
        }
    }

    fn matches(&self, page: &Page) -> bool {
        match (self, page) {
            (Self::Artist(id), Page::Artist(artist)) => id == &artist.id,
            (Self::Album(id), Page::Album(album)) => id == &album.id,
            (Self::Playlist(id), Page::Playlist(current)) => id == current,
            _ => false,
        }
    }
}

pub(super) fn trigger(state: &State, cx: &Context<SurcoApp>) -> Option<impl IntoElement> {
    let rows = actions(state);
    if rows.is_empty() {
        return None;
    }
    let expected = Target::from_page(&state.page)?;
    let owner = cx.weak_entity();
    Some(Button::new("detail-options")
        .ghost()
        .small()
        .rounded_full()
        .size(px(36.))
        .p_0()
        .icon(Icon::empty().path("surco/more.svg").size(px(20.)).text_color(rgb(TEXT_SECONDARY)))
        .tooltip(text("common-options"))
        .dropdown_menu(move |menu, _, _| {
            rows.iter().copied().fold(menu, |menu, action @ (id, label)| {
                let owner = owner.clone();
                let expected = expected.clone();
                menu.item(PopupMenuItem::new(text(label)).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |app, cx| {
                        let state = &app.bridge.state;
                        // Invalidate a popup row if the page or the meaning of its toggle changed.
                        if expected.matches(&state.page) && actions(state).contains(&action) {
                            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                        }
                    });
                }))
            })
        }))
}

#[cfg(test)]
mod tests {
    use surco_core::{Album, Artist, Track};
    use surco_engine::{
        backend::{Command, PictureFor},
        state::{Confirm, Page, State},
        UiAction,
    };

    use super::actions;

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    fn track() -> Track {
        Track {
            id: "song".into(), title: "Song".into(), artist: "Artist".into(),
            artist_id: None, album: None, album_id: None, artwork_url: None, duration_ms: 0,
        }
    }

    #[test]
    fn artist_offers_follow_and_unfollow_but_not_album_or_playlist_actions() {
        let mut state = State::default();
        state.page = Page::Artist(Artist {
            id: "artist".into(), name: "Artist".into(), subscribers: None, artwork_url: None,
            albums: vec![], singles: vec![], songs: vec![track()],
        });
        let menu = actions(&state);
        assert_eq!(menu, [("keep", "common-follow")]);
        assert_eq!(click(&mut state, menu[0].0), vec![Command::ArtistPageAbout("artist".into())]);
        assert!(state.keeps_page());
        let menu = actions(&state);
        assert_eq!(menu, [("keep", "native-unfollow")]);
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(!state.keeps_page());
    }

    #[test]
    fn album_menu_uses_library_and_offline_state_without_offering_an_empty_download() {
        let mut state = State::default();
        let mut album = Album {
            id: "album".into(), title: "Album".into(), artist: "Artist".into(), artist_id: None,
            year: String::new(), artwork_url: None, tracks: vec![],
        };
        state.page = Page::Album(album.clone());
        let menu = actions(&state);
        assert_eq!(menu, [("keep", "native-save-to-library")]);
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(state.keeps_page());
        album.tracks.push(track());
        state.page = Page::Album(album);
        let menu = actions(&state);
        assert_eq!(menu, [("keep", "native-remove-from-library"), ("page-download", "desktop-download-offline")]);
        assert_eq!(click(&mut state, menu[1].0), vec![Command::Save(track())]);
        state.saved.push(track());
        let menu = actions(&state);
        assert_eq!(menu[1], ("page-download", "desktop-remove-download"));
        assert_eq!(click(&mut state, menu[1].0), vec![Command::Unsave("song".into())]);
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(!state.keeps_page());
    }

    #[test]
    fn playlist_menu_is_only_for_real_playlists_and_reuses_picker_copy_and_confirmation() {
        let mut state = State::default();
        state.page = Page::Liked;
        assert!(actions(&state).is_empty());
        state.page = Page::Playlist(99);
        assert!(actions(&state).is_empty());
        click(&mut state, "playlist-new");
        click(&mut state, "playlist-create");
        let Page::Playlist(id) = state.page else { panic!("expected new playlist") };
        assert_eq!(actions(&state), [("playlist-picture", "desktop-choose-photo"), ("playlist-delete", "common-delete")]);
        state.page = Page::Song(track());
        assert!(click(&mut state, &format!("do:add-{id}:page-track:0")).is_empty());
        state.page = Page::Playlist(id);
        let menu = actions(&state);
        assert_eq!(menu, [("playlist-picture", "desktop-choose-photo"), ("playlist-share", "desktop-copy-link"), ("playlist-delete", "common-delete"), ("page-download", "desktop-download-offline")]);
        assert_eq!(click(&mut state, menu[0].0), vec![Command::PickPicture(PictureFor::Playlist(id))]);
        assert!(click(&mut state, menu[1].0).is_empty());
        assert!(state.copy.as_deref().is_some_and(|link| link.starts_with("surco://lista/")));
        assert_eq!(state.list_copied, Some(id));
        assert!(click(&mut state, menu[2].0).is_empty());
        assert_eq!(state.confirm, Some(Confirm::DeletePlaylist(id)));
        assert!(state.collection.playlist(id).is_some());
        click(&mut state, "confirm-cancel");
        assert!(state.collection.playlist(id).is_some());
    }
}
