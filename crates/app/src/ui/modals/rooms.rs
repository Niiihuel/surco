use surco_engine::room::{Phase, Said};

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let mut view = column()
        .child(title(text("common-together")))
        .child(detail(text("common-together-detail")));
    if let Some(error) = &app.bridge.state.room_error {
        view = view.child(section(text("common-together-failed")).child(detail(error.clone())));
    }
    let Some(room) = app.bridge.state.room.clone() else {
        let code = app.bridge.state.room_code.clone();
        return view
            .child(
                section(text("common-together-host"))
                    .child(detail(text("common-together-host-detail")))
                    .child(row().child(primary_button(
                        "room-host",
                        text("common-together-host-go"),
                        cx,
                    ))),
            )
            .child(
                section(text("common-together-join"))
                    .child(detail(text("common-together-join-detail")))
                    .child(input(app, "room-code", &code, "common-code", window, cx))
                    .child(
                        row().child(
                            primary_button("room-join", text("common-together-join-go"), cx)
                                .disabled(code.is_empty()),
                        ),
                    ),
            );
    };
    let status = match room.phase {
        Phase::Connecting => text("common-together-connecting").into(),
        Phase::Waiting => text("common-together-waiting").into(),
        Phase::Live if room.hosting => localized!("common-together-hosting", relays = room.relays),
        Phase::Live => localized!("common-together-live", relays = room.relays),
        Phase::LostHost => text("common-together-lost").into(),
        Phase::Ended => text("common-together-ended").into(),
    };
    view = view.child(
        section(status).child(
            row()
                .child(title(room.code.clone()))
                .child(button("room-copy", text("common-together-copy"), cx))
                .child(button("room-invite", text("common-together-invite"), cx))
                .child(button("room-leave", text("common-together-leave"), cx)),
        ),
    );
    if let Some(track) = app.bridge.state.current().cloned() {
        let image = app.cover(track.artwork_url.as_deref());
        view = view.child(
            section(text("desktop-now-playing")).child(
                row()
                    .child(cover(image, px(56.0)))
                    .child(column().child(track.title).child(detail(track.artist))),
            ),
        );
    }
    let mut members = section(text("common-together-members"));
    for member in room.members {
        members = members.child(row().child(member.name).when(member.host, |row| {
            row.child(detail(text("common-together-host-tag")))
        }));
    }
    view = view.child(members);
    if room.hosting {
        view = view.child(
            section(text("common-together-open"))
                .child(detail(text("common-together-open-detail")))
                .child(
                    row().child(
                        button(
                            "room-open",
                            text(if room.open { "common-on" } else { "common-off" }),
                            cx,
                        )
                        .selected(room.open),
                    ),
                ),
        );
    } else {
        view = view.child(detail(text(if room.open {
            "common-together-guest-open"
        } else {
            "common-together-guest-suggest"
        })));
    }
    let chat = app.bridge.state.room_chat.clone();
    let mut lines = div()
        .id("room-chat-lines")
        .max_h(px(220.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_2();
    if room.chat.is_empty() {
        lines = lines.child(detail(text("common-together-chat-empty")));
    }
    for line in room.chat {
        let name = if line.mine {
            text("common-together-you")
        } else {
            &line.name
        };
        lines = lines.child(detail(match line.said {
            Said::Joined => localized!("common-together-joined", name = name),
            Said::Suggested => {
                localized!("common-together-suggested", name = name, title = line.text)
            }
            Said::Chat | Said::Reacted => format!("{name}: {}", line.text),
        }));
    }
    view.child(
        section(text("common-together-chat"))
            .child(lines)
            .child(input(
                app,
                "room-chat",
                &chat,
                "common-together-chat-placeholder",
                window,
                cx,
            ))
            .child(
                actions().child(
                    primary_button("room-send", text("common-together-send"), cx)
                        .disabled(chat.trim().is_empty()),
                ),
            ),
    )
}

pub(super) fn invite(state: &State, cx: &mut Cx<'_>) -> Div {
    column()
        .child(title(text("common-together-invite-title")))
        .child(detail(text("common-together-invite-detail")))
        .children(state.room.as_ref().map(|room| title(room.code.clone())))
        .child(
            actions()
                .child(button("room-invite-close", text("common-close"), cx))
                .child(primary_button(
                    "room-copy",
                    text("common-together-copy"),
                    cx,
                )),
        )
}
