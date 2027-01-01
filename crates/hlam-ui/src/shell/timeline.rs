//! Timeline: transport controls, scrubbing, loop toggle, speed control, events and the
//! pause-on-click preference.

use hlam_app::{AssetDocument, AssetId};
use rune::tok::{Theme, radius, type_};
use rune::{El, Phase, Tx, el, row, text, text_input};

use super::ShellState;

/// Number of frames advanced by the skip-back / skip-forward buttons.
const SKIP_FRAMES: i32 = 6;

#[derive(Clone, Copy)]
enum Transport {
    SkipBack,
    Prev,
    Next,
    SkipForward,
}

fn apply_transport(s: &mut ShellState, id: AssetId, action: Transport) {
    s.app.set_active(Some(id));
    if let Some(asset) = s.app.asset_mut(id) {
        match action {
            Transport::SkipBack => asset.step_frame(-SKIP_FRAMES),
            Transport::Prev => asset.step_frame(-1),
            Transport::Next => asset.step_frame(1),
            Transport::SkipForward => asset.step_frame(SKIP_FRAMES),
        }
    }
    s.bump_frame();
}

fn small_chip(t: &Theme, key: &'static str, label: impl Into<String>, checked: bool) -> El {
    let label = label.into();
    let accent = rune::tok::accent(0, false);
    el().key(key)
        .role("button")
        .label(label.clone())
        .checked(checked)
        .focusable(true)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(6.0)
        .fill(if checked {
            accent.alpha(0.22)
        } else {
            t.control_track
        })
        .hover(t.hover)
        .child(text(label).color(if checked { accent } else { t.text }))
}

/// Monochrome text-glyph button (no emoji presentation): the glyph uses the theme text color.
fn icon_button(t: &Theme, key: &'static str, glyph: &str, label: &str) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(26.0, 24.0)
        .center()
        .radius(6.0)
        .fill(t.control_track)
        .hover(t.hover)
        .child(text(glyph.to_string()).color(t.text))
}

pub fn render_timeline(s: &ShellState, id: AssetId, asset: &AssetDocument, t: &Theme) -> El {
    let sequence = asset
        .editable
        .sequences
        .get(usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX));
    let num_frames = sequence.map(|seq| seq.num_frames).unwrap_or(0);
    let span = (num_frames.max(1) - 1) as f32;
    let frame = asset.entity.frame.clamp(0.0, span.max(0.0));
    let frac = if span > 0.0 {
        (frame / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let playing = asset.entity.play_sequence;
    let looping = asset.entity.looping;
    let seq_label = sequence
        .map(|seq| format!("{} ({})", seq.label, seq.num_frames))
        .unwrap_or_else(|| "No sequence".to_string());
    let events_text = sequence
        .map(|seq| {
            let frames: Vec<String> = seq
                .events
                .iter()
                .map(|event| event.frame.to_string())
                .collect();
            format!("Events: {} @ {}", seq.events.len(), frames.join(", "))
        })
        .unwrap_or_else(|| "Events: 0".to_string());

    let skip_back = icon_button(t, "timeline-skip-back", "◀◀", "Skip back 6 frames").on_press(
        move |s: &mut ShellState, _: &mut Tx| {
            apply_transport(s, id, Transport::SkipBack);
        },
    );
    let prev = icon_button(t, "timeline-prev", "◀", "Previous frame").on_press(
        move |s: &mut ShellState, _: &mut Tx| {
            apply_transport(s, id, Transport::Prev);
        },
    );
    let play = el()
        .key("timeline-play")
        .role("button")
        .label(if playing {
            "Pause animation"
        } else {
            "Play animation"
        })
        .checked(playing)
        .focusable(true)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(6.0)
        .fill(t.control_track)
        .hover(t.hover)
        .on_press(move |s: &mut ShellState, _: &mut Tx| {
            s.app.set_active(Some(id));
            s.app.toggle_play();
            s.bump_frame();
        })
        .child(
            text(if playing { "Pause" } else { "Play" })
                .key("timeline-play-label")
                .color(t.text),
        );
    let next = icon_button(t, "timeline-next", "▶", "Next frame").on_press(
        move |s: &mut ShellState, _: &mut Tx| {
            apply_transport(s, id, Transport::Next);
        },
    );
    let skip_forward = icon_button(t, "timeline-skip-forward", "▶▶", "Skip forward 6 frames")
        .on_press(move |s: &mut ShellState, _: &mut Tx| {
            apply_transport(s, id, Transport::SkipForward);
        });
    let loop_toggle = small_chip(
        t,
        "timeline-loop",
        format!("Loop: {}", if looping { "On" } else { "Off" }),
        looping,
    )
    .on_press(move |s: &mut ShellState, _: &mut Tx| {
        s.app.set_active(Some(id));
        if let Some(asset) = s.app.asset_mut(id) {
            asset.entity.looping = !asset.entity.looping;
        }
        s.bump_frame();
    });

    let track = el()
        .key("timeline-track")
        .role("slider")
        .label("Timeline frame")
        .grow(1.0)
        .min_w(120.0)
        .h(20.0)
        .radius(10.0)
        .fill(t.control_track)
        .hit()
        .on_drag(move |s: &mut ShellState, d: &mut rune::Drag, _: &mut Tx| {
            let pause = s.app.settings.pause_animations_on_timeline_click;
            let Some(asset) = s.app.asset_mut(id) else {
                return;
            };
            let Some(seq) = asset
                .editable
                .sequences
                .get(usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX))
            else {
                return;
            };
            let span = (seq.num_frames.max(1) - 1) as f32;
            if d.w <= 0.0 {
                return;
            }
            let frac = (d.x / d.w).clamp(0.0, 1.0);
            if d.phase == Phase::Down && pause {
                asset.entity.play_sequence = false;
            }
            asset.entity.frame = frac * span;
            s.app.frame_key = s.app.frame_key.wrapping_add(1);
        })
        .child(
            el().key("timeline-fill")
                .h_full()
                .w_frac(frac)
                .radius(10.0)
                .fill(rune::tok::accent(0, false)),
        );

    let speed_min = hlam_app::MIN_FRAME_RATE;
    let speed_max = hlam_app::MAX_FRAME_RATE;
    let speed = asset.entity.frame_rate.clamp(speed_min, speed_max);
    let speed_frac = ((speed - speed_min) / (speed_max - speed_min)).clamp(0.0, 1.0);
    let accent = rune::tok::accent(0, false);
    let speed_slider = el()
        .key("timeline-speed")
        .role("slider")
        .label("Playback speed")
        .w(96.0)
        .min_w(60.0)
        .h(18.0)
        .radius(9.0)
        .fill(t.control_track)
        .hit()
        .on_drag(move |s: &mut ShellState, d: &mut rune::Drag, _: &mut Tx| {
            if d.w <= 0.0 {
                return;
            }
            let frac = (d.x / d.w).clamp(0.0, 1.0);
            s.app.set_active(Some(id));
            s.set_frame_rate(speed_min + frac * (speed_max - speed_min));
        })
        .child(
            el().key("timeline-speed-fill")
                .h_full()
                .w_frac(speed_frac)
                .radius(9.0)
                .fill(accent),
        );
    let speed_down = small_chip(t, "timeline-speed-down", "-", false).on_press(
        move |s: &mut ShellState, _: &mut Tx| {
            let current = s.app.asset(id).map(|a| a.entity.frame_rate).unwrap_or(1.0);
            s.app.set_active(Some(id));
            s.set_frame_rate(current - 0.05);
        },
    );
    let speed_up = small_chip(t, "timeline-speed-up", "+", false).on_press(
        move |s: &mut ShellState, _: &mut Tx| {
            let current = s.app.asset(id).map(|a| a.entity.frame_rate).unwrap_or(1.0);
            s.app.set_active(Some(id));
            s.set_frame_rate(current + 0.05);
        },
    );
    let speed_input = match s.fields.get("timeline_speed") {
        Some(edit) => text_input(edit, type_::BODY)
            .key("input-timeline_speed")
            .label("Playback speed")
            .placeholder("1.00", t.text_secondary)
            .single_line()
            .select_all_on_focus(true)
            .align_y(rune::Align::Center)
            .color(t.text)
            .w(52.0)
            .h(22.0)
            .px(5.0)
            .radius(radius::SM)
            .fill(t.control_track)
            .border(1.0, t.card_border)
            .on_edit(|st: &mut ShellState| {
                st.fields.entry("timeline_speed".to_string()).or_default()
            })
            .on_submit(|st: &mut ShellState, _: &mut Tx| st.apply_field("timeline_speed")),
        None => text(format!("{speed:.2}")).color(t.text),
    };

    let pause_on_click = s.app.settings.pause_animations_on_timeline_click;
    let mut timeline = row()
        .key("timeline")
        .role("toolbar")
        .label("Timeline")
        .w_full()
        .min_h(44.0)
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(skip_back)
        .child(prev)
        .child(play)
        .child(next)
        .child(skip_forward)
        .child(loop_toggle)
        .child(track)
        .child(
            text(format!("Frame {frame:.1} / {span:.0}"))
                .key("timeline-frame")
                .color(t.text),
        )
        .child(
            text(seq_label)
                .key("timeline-sequence")
                .color(t.text_secondary),
        )
        .child(
            text(if playing { "Playing" } else { "Paused" })
                .key("timeline-state")
                .color(t.text_secondary),
        )
        .child(
            small_chip(
                t,
                "timeline-pause-on-click",
                format!(
                    "Pause on click: {}",
                    if pause_on_click { "On" } else { "Off" }
                ),
                pause_on_click,
            )
            .on_press(|st: &mut ShellState| st.toggle_pause_on_timeline_click()),
        )
        .child(
            text(events_text)
                .key("timeline-events")
                .color(t.text_secondary),
        )
        .child(text("Speed").color(t.text_secondary))
        .child(speed_slider)
        .child(speed_down)
        .child(speed_input)
        .child(speed_up);
    if let Some(error) = s.field_errors.get("timeline_speed") {
        timeline = timeline.child(
            text(error.clone())
                .key("timeline-speed-error")
                .color(rune::Color::srgb_u8(237, 92, 92)),
        );
    }
    timeline
}
