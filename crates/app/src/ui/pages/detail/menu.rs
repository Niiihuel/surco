use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Placement, Sizable,
    },
    prelude::*,
    *,
};
use surco_engine::{
    state::{Page, State},
    UiAction,
};

use crate::{
    host::SurcoApp,
    icons::glyph,
    theme::TEXT_SECONDARY,
    ui::{menu, sidebar, text},
};

type Action = (&'static str, &'static str);

fn actions(state: &State) -> Vec<Action> {
    let download = state.page_downloaded().map(|downloaded| {
        (
            "page-download",
            if downloaded {
                "desktop-remove-download"
            } else {
                "desktop-download-offline"
            },
        )
    });
    match &state.page {
        Page::Artist(_) => {
            let mut actions = vec![(
                "keep",
                if state.keeps_page() {
                    "native-unfollow"
                } else {
                    "common-follow"
                },
            )];
            if state.artist_radio().is_some() {
                actions.push(("artist-radio", "desktop-artist-radio"));
            }
            actions.push(("artist-copy-link", "desktop-copy-artist-link"));
            actions
        }
        Page::Album(_) => {
            let mut actions = vec![(
                "keep",
                if state.keeps_page() {
                    "native-remove-from-library"
                } else {
                    "native-save-to-library"
                },
            )];
            actions.extend(download);
            actions
        }
        Page::Profile => [
            Some(("profile-edit", "desktop-profile-edit-menu")),
            state.mobile.then_some(("replay", "desktop-replay")),
            Some(("account-handoff", "desktop-handoff")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        _ => Vec::new(),
    }
}

fn action_icon((id, label): Action) -> &'static str {
    match (id, label) {
        ("keep", "common-follow") => "icons/user-plus.svg",
        ("keep", "native-unfollow") => "icons/user-minus.svg",
        ("keep", "native-remove-from-library") => "surco/added-circle.svg",
        ("keep", _) => "surco/add-circle.svg",
        ("artist-radio", _) => "surco/listen.svg",
        ("artist-copy-link" | "playlist-share", _) => "icons/copy.svg",
        ("profile-edit", _) => "surco/pencil.svg",
        ("replay", _) => "surco/replay.svg",
        ("account-handoff", _) => "surco/handoff.svg",
        ("page-download", "desktop-remove-download") => "surco/downloaded.svg",
        _ => "surco/download-circle.svg",
    }
}

#[derive(Clone)]
enum Target {
    Artist(String),
    Album(String),
    Playlist(u64),
    Profile,
}

impl Target {
    fn from_page(page: &Page) -> Option<Self> {
        match page {
            Page::Artist(artist) => Some(Self::Artist(artist.id.clone())),
            Page::Album(album) => Some(Self::Album(album.id.clone())),
            Page::Playlist(id) => Some(Self::Playlist(*id)),
            Page::Profile => Some(Self::Profile),
            _ => None,
        }
    }

    fn matches(&self, page: &Page) -> bool {
        match (self, page) {
            (Self::Artist(id), Page::Artist(artist)) => id == &artist.id,
            (Self::Album(id), Page::Album(album)) => id == &album.id,
            (Self::Playlist(id), Page::Playlist(current)) => id == current,
            (Self::Profile, Page::Profile) => true,
            _ => false,
        }
    }
}

pub(super) fn trigger(state: &State, cx: &Context<SurcoApp>) -> Option<impl IntoElement> {
    let expected = Target::from_page(&state.page)?;
    let artist = matches!(expected, Target::Artist(_));
    let profile = matches!(expected, Target::Profile);
    let playlist = matches!(expected, Target::Playlist(_));
    let mut rows: Vec<menu::Item> = match state.page {
        // A playlist's options are the library's, as its row in the library has them.
        Page::Playlist(id) => sidebar::playlist_menu(state, id),
        _ => actions(state)
            .into_iter()
            .map(|action @ (id, label)| {
                let expected = expected.clone();
                menu::Item::new(text(label), move |app, cx| {
                    let state = &app.bridge.state;
                    // Invalidate a popup row if the page or the meaning of its toggle changed.
                    if expected.matches(&state.page) && actions(state).contains(&action) {
                        app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                    }
                })
                .icon(action_icon(action))
            })
            .collect(),
    };
    // A phone's menu sheet takes a leading heading as its bold title.
    if profile && crate::ui::mobile_layout() {
        rows.insert(0, menu::Item::heading(state.profile.shown().to_owned()));
    }
    if rows.is_empty() {
        return None;
    }
    let button = Button::new("detail-options")
        .ghost()
        .small()
        .rounded_full()
        .size(px(if crate::ui::mobile_layout() {
            crate::ui::mobile::TOUCH_TARGET
        } else if artist {
            44.
        } else if profile || playlist {
            32.
        } else {
            36.
        }))
        .p_0()
        .child(glyph(
            "more",
            if artist { 26. } else { 20. },
            TEXT_SECONDARY,
        ))
        .accessibility_label(text("common-options"));
    Some(menu::dropdown(
        "detail-options",
        button,
        224.,
        rows,
        Some((text("common-options"), Placement::Top)),
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource;
    use surco_core::{Album, Artist, Track};
    use surco_engine::{
        backend::Command,
        state::{Page, State},
        UiAction,
    };

    use super::{action_icon, actions, sidebar};

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    fn track() -> Track {
        Track {
            id: "song".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 0,
            explicit: false,
        }
    }

    #[test]
    fn artist_options_follow_share_and_open_the_matching_radio() {
        let mut state = State::default();
        state.page = Page::Artist(Artist {
            id: "artist".into(),
            name: "Artist".into(),
            subscribers: None,
            artwork_url: None,
            albums: vec![],
            singles: vec![],
            songs: vec![track()],
            videos: Vec::new(),
            related: Vec::new(),
        });
        let menu = actions(&state);
        assert_eq!(
            menu,
            [
                ("keep", "common-follow"),
                ("artist-copy-link", "desktop-copy-artist-link")
            ]
        );
        assert_eq!(
            click(&mut state, menu[0].0),
            vec![Command::ArtistPageAbout("artist".into())]
        );
        assert!(click(&mut state, menu[1].0).is_empty());
        assert_eq!(
            state.copy.as_deref(),
            Some("https://music.youtube.com/browse/artist")
        );
        assert!(state.keeps_page());
        let menu = actions(&state);
        assert_eq!(menu[0], ("keep", "native-unfollow"));
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(!state.keeps_page());

        let seed = track();
        state.because.push((seed.clone(), vec![seed.clone()]));
        assert!(!actions(&state).iter().any(|(id, _)| *id == "artist-radio"));
        let seed = Track {
            artist_id: Some("artist".into()),
            ..seed
        };
        let related = Track {
            id: "related".into(),
            ..track()
        };
        state.because.push((seed.clone(), vec![related.clone()]));
        assert_eq!(actions(&state)[1], ("artist-radio", "desktop-artist-radio"));
        assert!(click(&mut state, "artist-radio").is_empty());
        assert!(matches!(&state.page, Page::Mix(mix) if mix.tracks == [seed, related]));
    }

    #[test]
    fn detail_option_glyphs_resolve_in_the_desktop_asset_bundle() {
        for action in [
            ("keep", "common-follow"),
            ("keep", "native-unfollow"),
            ("artist-radio", "desktop-artist-radio"),
            ("artist-copy-link", "desktop-copy-artist-link"),
        ] {
            let path = action_icon(action);
            assert!(
                crate::icons::SurcoAssets.load(path).unwrap().is_some(),
                "missing {path}"
            );
        }
    }

    #[test]
    fn album_menu_uses_library_and_offline_state_without_offering_an_empty_download() {
        let mut state = State::default();
        let mut album = Album {
            id: "album".into(),
            title: "Album".into(),
            artist: "Artist".into(),
            artist_id: None,
            year: String::new(),
            artwork_url: None,
            tracks: vec![],
        };
        state.page = Page::Album(album.clone());
        let menu = actions(&state);
        assert_eq!(menu, [("keep", "native-save-to-library")]);
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(state.keeps_page());
        album.tracks.push(track());
        state.page = Page::Album(album);
        let menu = actions(&state);
        assert_eq!(
            menu,
            [
                ("keep", "native-remove-from-library"),
                ("page-download", "desktop-download-offline")
            ]
        );
        assert_eq!(click(&mut state, menu[1].0), vec![Command::Save(track())]);
        state.saved.push(track());
        let menu = actions(&state);
        assert_eq!(menu[1], ("page-download", "desktop-remove-download"));
        assert_eq!(
            click(&mut state, menu[1].0),
            vec![Command::Unsave("song".into())]
        );
        assert!(click(&mut state, menu[0].0).is_empty());
        assert!(!state.keeps_page());
    }

    #[test]
    fn playlist_page_options_are_the_library_menu_of_real_playlists() {
        let mut state = State::default();
        state.page = Page::Liked;
        assert!(actions(&state).is_empty());
        state.page = Page::Playlist(99);
        assert!(actions(&state).is_empty());
        assert!(sidebar::playlist_menu(&state, 99).is_empty());
        click(&mut state, "create:playlist");
        let Page::Playlist(id) = state.page else {
            panic!("expected new playlist")
        };
        assert!(!sidebar::playlist_menu(&state, id).is_empty());
        assert!(click(&mut state, &format!("pl-delete:{id}")).is_empty());
        assert_eq!(state.confirm_delete, Some(id));
        assert!(click(&mut state, "pl-delete-cancel").is_empty());
        assert!(state.collection.playlist(id).is_some());
    }

    #[test]
    fn profile_menu_offers_edit_replay_and_handoff() {
        let mut state = State::default();
        state.page = Page::Profile;
        state.mobile = true;
        assert_eq!(
            actions(&state),
            [
                ("profile-edit", "desktop-profile-edit-menu"),
                ("replay", "desktop-replay"),
                ("account-handoff", "desktop-handoff")
            ]
        );
        state.mobile = false;
        assert!(!actions(&state).contains(&("replay", "desktop-replay")));
        assert!(click(&mut state, "profile-edit").is_empty());
        assert_eq!(state.profile_draft.as_deref(), Some(""));
    }
}
