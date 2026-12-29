//! Timeline (T5.8 minimal + T6.9 full): play/pause, scrub, events, zoom, tick rate and the
//! pause-on-click preference.

use hlam_app::{AssetDocument, AssetId};
use rune::tok::Theme;
use rune::{El, Phase, Tx, el, row, text};

use super::ShellState;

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
            let playing = s
                .app
                .asset(id)
                .map(|a| a.entity.play_sequence)
                .unwrap_or(false);
            s.status = format!("Animation {}", if playing { "playing" } else { "paused" });
        })
        .child(
            text(if playing { "Pause" } else { "Play" })
                .key("timeline-play-label")
                .color(t.text),
        );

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
            let shown = asset.entity.frame;
            s.status = format!("Scrub frame {shown:.2}");
            s.app.frame_key = s.app.frame_key.wrapping_add(1);
        })
        .child(
            el().key("timeline-fill")
                .h_full()
                .w_frac(frac)
                .radius(10.0)
                .fill(rune::tok::accent(0, false)),
        );

    let end = el()
        .key("timeline-end")
        .size(12.0, 24.0)
        .center()
        .child(text("⏭").color(t.text_secondary));

    let zoom_label = format!("Zoom {:.1}x", s.timeline_zoom);
    let tick_label = format!("{} Hz", s.app.settings.tick_rate);
    let pause_on_click = s.app.settings.pause_animations_on_timeline_click;

    row()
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
        .child(play)
        .child(track)
        .child(end)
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
            small_chip(t, "timeline-zoom-out", "−", false)
                .on_press(|st: &mut ShellState| st.adjust_timeline_zoom(-0.5)),
        )
        .child(text(zoom_label).key("timeline-zoom").color(t.text))
        .child(
            small_chip(t, "timeline-zoom-in", "+", false)
                .on_press(|st: &mut ShellState| st.adjust_timeline_zoom(0.5)),
        )
        .child(
            small_chip(t, "timeline-tick-down", "Tick −", false)
                .on_press(|st: &mut ShellState| st.adjust_tick_rate(-15)),
        )
        .child(text(tick_label).key("timeline-tickrate").color(t.text))
        .child(
            small_chip(t, "timeline-tick-up", "Tick +", false)
                .on_press(|st: &mut ShellState| st.adjust_tick_rate(15)),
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
}
