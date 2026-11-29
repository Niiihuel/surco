//! First-run onboarding overlay: welcome, name, genres, artist picker, and LAN handoff shortcut.

use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::state::onboarding::Step;

use crate::host::SurcoApp;
use crate::theme::{BG_ELEVATED, CONTROL_RADIUS, TEXT_SECONDARY};

use super::{actions, button, column, cover, detail, input, primary_button, row, text, title, Cx};

const ONBOARDING_GENRES: &[(&str, &str)] = &[
    ("Rock", "rock"),
    ("Pop", "pop"),
    ("Electronic", "electronic"),
    ("Hip-Hop", "hip hop"),
    ("Indie", "indie"),
    ("Jazz", "jazz"),
    ("Latin", "latin"),
    ("Classical", "classical"),
    ("Metal", "metal"),
    ("Soul & R&B", "soul"),
];

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(ob) = app.bridge.state.onboarding.clone() else {
        return div();
    };

    match ob.step {
        Step::Welcome => column()
            .child(title(text("common-onboarding-welcome")))
            .child(detail("Account-free music player. Set up your profile and music taste, or transfer an existing library over LAN."))
            .child(
                actions()
                    .child(button("onboarding-bring", text("desktop-handoff"), cx))
                    .child(primary_button("onboarding-fresh", "Get started", cx)),
            ),
        Step::Bring => column()
            .child(title(text("desktop-handoff")))
            .child(detail("Bring your playlists, likes, and settings from another device running Surco."))
            .child(
                actions()
                    .child(button("onboarding-back", text("common-back"), cx))
                    .child(primary_button("account-handoff", "Open LAN transfer", cx)),
            ),
        Step::Name => column()
            .child(title("What should we call you?"))
            .child(detail("Stored only on this device."))
            .child(input(app, "onboarding-name", &ob.name, "desktop-profile-name", window, cx))
            .child(
                actions()
                    .child(button("onboarding-back", text("common-back"), cx))
                    .child(button("onboarding-skip", "Skip", cx))
                    .child(primary_button("onboarding-next", "Continue", cx)),
            ),
        Step::Genres => {
            let mut grid = row();
            for (label, slug) in ONBOARDING_GENRES {
                let picked = ob.genres.iter().any(|g| g.eq_ignore_ascii_case(slug));
                grid = grid.child(
                    button(format!("onboarding-genre:{slug}"), *label, cx).selected(picked),
                );
            }
            column()
                .child(title("Pick a few genres"))
                .child(detail("Helps seed your Home recommendations."))
                .child(grid)
                .child(
                    actions()
                        .when(!ob.taste_only, |d| d.child(button("onboarding-back", text("common-back"), cx)))
                        .child(button("onboarding-skip", "Skip", cx))
                        .child(primary_button("onboarding-next", "Continue", cx)),
                )
        }
        Step::Artists => {
            let search = input(app, "onboarding-search", &ob.query, "native-search-placeholder", window, cx);
            let artists = if ob.query.trim().is_empty() { ob.pool } else { ob.found };
            let mut grid = row();
            for artist in artists.into_iter().take(18) {
                let picked = ob.picked.iter().any(|p| p.id == artist.id);
                let art = app.cover(artist.artwork_url.as_deref());
                grid = grid.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(CONTROL_RADIUS))
                        .bg(rgb(BG_ELEVATED))
                        .child(div().rounded_full().overflow_hidden().child(cover(art, px(28.))))
                        .child(button(format!("onboarding-artist:{}", artist.id), artist.name, cx).selected(picked)),
                );
            }
            column()
                .child(title("Follow artists you like"))
                .child(detail(format!("{} selected", ob.picked.len())))
                .child(search)
                .when(ob.loading, |d| d.child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child("Searching artists…")))
                .child(grid)
                .child(
                    actions()
                        .child(button("onboarding-back", text("common-back"), cx))
                        .child(button("onboarding-skip", "Skip", cx))
                        .child(primary_button("onboarding-done", "Finish", cx)),
                )
        }
        Step::Done => column()
            .child(title("All set"))
            .child(detail("Your Surco library is ready."))
            .child(actions().child(primary_button("onboarding-done", "Start listening", cx))),
    }
}
