use super::*;
use surco_engine::state::{equalizer_preset, EQUALIZER_DB, EQUALIZER_PRESETS};

// The engine's ten ISO octave centres, in the order accepted by equalizer:<index>.
pub(super) const BAND_HZ: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

pub(super) fn gain_fraction(db: f32) -> f32 {
    (db.clamp(-EQUALIZER_DB, EQUALIZER_DB) / EQUALIZER_DB + 1.0) / 2.0
}

pub(super) fn render(state: &State, cx: &mut Cx<'_>) -> Div {
    let preset = equalizer_preset(state.equalizer);
    let mut presets = row();
    for (id, label, _) in EQUALIZER_PRESETS {
        presets = presets.child(
            button(format!("equalizer-preset:{id}"), label.text(), cx)
                .selected(preset.is_some_and(|(selected, _)| selected == id)),
        );
    }
    let mut bands = section(text("desktop-equalizer-gain")).child(band(
        "equalizer:preamp",
        text("desktop-equalizer-preamp"),
        state.equalizer.preamp_db,
        cx,
    ));
    for (index, (hz, value)) in BAND_HZ
        .into_iter()
        .zip(state.equalizer.bands_db)
        .enumerate()
    {
        bands = bands.child(band(
            &format!("equalizer:{index}"),
            format!("{hz} Hz"),
            value,
            cx,
        ));
    }
    column()
        .child(title(text("common-equalizer")))
        .child(detail(preset.map_or_else(
            || text("desktop-equalizer-custom"),
            |(_, name)| name,
        )))
        .child(presets)
        .child(bands)
        .child(actions().child(button(
            "equalizer-reset",
            text("desktop-equalizer-reset"),
            cx,
        )))
}

fn band(id: &str, label: impl Into<SharedString>, db: f32, cx: &mut Cx<'_>) -> Div {
    row()
        .child(div().w(px(88.)).child(label.into()))
        .child(
            div()
                .min_w(px(64.))
                .flex_1()
                .child(meter(gain_fraction(db))),
        )
        .child(
            row()
                .child(slider_step(
                    id,
                    "down",
                    "−",
                    gain_fraction(db - 1.0),
                    db <= -EQUALIZER_DB,
                    cx,
                ))
                .child(div().w(px(80.)).text_center().child(format!("{db:+.0} dB")))
                .child(slider_step(
                    id,
                    "up",
                    "+",
                    gain_fraction(db + 1.0),
                    db >= EQUALIZER_DB,
                    cx,
                )),
        )
}
