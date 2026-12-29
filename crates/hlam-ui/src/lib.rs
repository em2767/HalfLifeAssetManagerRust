//! HLAM UI layer (Rune). Only this crate (and the `hlam` binary) knows Rune.
//!
//! Rune shell: main window, menus, asset tabs, controls bar, dockable panels, timeline and
//! the StudioModel viewport compositor. The viewport spike stays compiled under `cfg(test)`
//! for its original tests.

#![forbid(unsafe_code)]

#[cfg(test)]
mod cube;
mod shell;

/// Runs the HLAM Rune application.
pub fn run() {
    shell::run();
}

#[cfg(test)]
mod spike {
    use rune::tok::{self, type_};
    use rune::{App, AppSpec, Cx, Drag, El, Phase, Tx, WheelEvent, col, el, text};

    pub(crate) struct State {
        pub(crate) clicks: u32,
        /// Manual yaw offset added to the compositor's automatic spin (drag on the viewport).
        pub(crate) spin: f32,
        /// Viewport zoom, sent to the compositor through `effect_data`.
        pub(crate) zoom: f32,
    }

    impl Default for State {
        fn default() -> Self {
            Self {
                clicks: 0,
                spin: 0.0,
                zoom: 1.0,
            }
        }
    }

    pub(crate) fn view(s: &State, _: &mut Cx<State>) -> El {
        let t = tok::theme(true);
        let title = text("Half-Life Asset Manager")
            .font(type_::TITLE)
            .color(t.text);
        let subtitle = text("Rust + Rune viewport spike").color(t.text);
        let slot = el()
            .key("viewport")
            .size(crate::cube::WIDTH, crate::cube::HEIGHT)
            .hit()
            .on_drag(|s: &mut State, d: &mut Drag, _tx: &mut Tx| match d.phase {
                Phase::Down => d.data = s.spin,
                Phase::Move | Phase::Up => s.spin = d.data + d.dx * 0.01,
            })
            .on_wheel(|s: &mut State, e: WheelEvent, _tx: &mut Tx| {
                s.zoom = (s.zoom * (1.0 - e.dy * 0.002)).clamp(0.4, 2.5);
                true
            })
            .child(
                rune::effect(crate::cube::SLOT)
                    .key("viewport-slot")
                    .size(crate::cube::WIDTH, crate::cube::HEIGHT)
                    .radius(12.0)
                    .fill(t.control_off)
                    .effect_data([s.zoom, 0.0, 0.0, 0.0]),
            );
        let ping_label = if s.clicks == 0 { "Ping" } else { "Pinged" };
        let ping = el()
            .key("ping")
            .role("button")
            .label("Ping")
            .focusable(true)
            .size(140.0, 36.0)
            .radius(8.0)
            .fill(tok::accent(0, true))
            .center()
            .on_press(|s: &mut State| s.clicks += 1)
            .child(text(ping_label).color(t.bg));
        col()
            .w_full()
            .h_full()
            .center()
            .gap(16.0)
            .fill(t.bg)
            .child(title)
            .child(subtitle)
            .child(slot)
            .child(ping)
    }

    #[allow(dead_code)]
    pub(crate) fn _spike_app() -> App<State> {
        App::new(AppSpec::<State>::new(
            "Half-Life Asset Manager",
            (800.0, 480.0),
            State::default,
            view,
        ))
        .compositor(crate::cube::Cube::default())
    }
}

#[cfg(test)]
use rune::WheelEvent;
#[cfg(test)]
use spike::{State, view};

#[cfg(test)]
mod tests {
    use super::*;
    use rune::compose::{Compositor, Frame};
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use rune::{Env, Runtime};

    #[test]
    fn bootstrap_window_renders_and_ping_counts_a_tap() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State::default(), view, (800.0, 480.0), env);
        rt.frame(0.0);
        assert!(
            rt.presented("viewport-slot").is_some(),
            "viewport placeholder is part of the painted tree"
        );
        let (x, y) = rt.find("ping").expect("ping button exists");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.clicks, 1, "a tap runs the queued press handler");
    }

    #[test]
    fn drag_wheel_and_resize_reach_the_viewport_slot() {
        let mut rt = Runtime::new(
            State::default(),
            view,
            (800.0, 480.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let (x, y) = rt.find("viewport-slot").expect("viewport slot exists");
        let zoom = rt.state.zoom;
        rt.pointer_move(x, y);
        rt.wheel_event(WheelEvent::new(0.0, -40.0).at(x, y));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.state.zoom > zoom,
            "wheel up zooms in: {} -> {}",
            zoom,
            rt.state.zoom
        );
        rt.pointer_down(x, y);
        rt.pointer_move(x + 40.0, y);
        rt.pointer_up(x + 40.0, y);
        rt.frame(1.0 / 60.0);
        assert!(
            (rt.state.spin - 0.4).abs() < 0.02,
            "drag right 40 pt adds 0.4 rad of spin, got {}",
            rt.state.spin
        );
        let before = rt.presented("viewport-slot").expect("slot painted").0;
        rt.set_viewport((1100.0, 640.0), 1.5);
        rt.frame(1.0 / 60.0);
        let after = rt.presented("viewport-slot").expect("slot painted").0;
        assert_ne!(before, after, "layout follows viewport size/DPI changes");
        assert_eq!(rt.viewport(), (1100.0, 640.0));
    }

    #[test]
    fn cube_compositor_draws_in_the_slot_and_moves() {
        let features = {
            let probe = cube::Cube::default();
            Compositor::<State>::features(&probe)
        };
        let Ok(gpu) = Gpu::try_with_features(Gpu::instance(), None, features) else {
            return;
        };
        let (w, h) = (800u32, 480u32);
        let mut rt = Runtime::new(
            State::default(),
            view,
            (w as f32, h as f32),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        let mut ui = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);
        let mut cube = cube::Cube::default();
        let mut frame = |dt: f64| -> Vec<u8> {
            rt.frame(dt);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let mut f = Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                encoder: &mut encoder,
                target: &off.view,
                format: OFFSCREEN_FORMAT,
                size: (off.width, off.height),
                dt,
                update_ms: 0.0,
                rt: &mut rt,
                ui: &mut ui,
            };
            cube.render(&mut f);
            off.copy(&mut encoder);
            ui.submit(&gpu.queue, encoder);
            off.read(&gpu.device)
        };
        let first = frame(0.0);
        let second = frame(0.5);
        let rect = rt.presented("viewport-slot").expect("slot is laid out").0;
        let (cx, cy) = (
            (rect[0] + rect[2] / 2.0) as u32,
            (rect[1] + rect[3] / 2.0) as u32,
        );
        let idx = ((cy * w + cx) * 4) as usize;
        assert_ne!(
            &first[idx..idx + 4],
            &first[..4],
            "the cube covers the slot center instead of showing the background"
        );
        let mut changed = false;
        for y in rect[1] as u32..(rect[1] + rect[3]) as u32 {
            for x in rect[0] as u32..(rect[0] + rect[2]) as u32 {
                let i = ((y * w + x) * 4) as usize;
                if first[i..i + 4] != second[i..i + 4] {
                    changed = true;
                    break;
                }
            }
            if changed {
                break;
            }
        }
        assert!(changed, "the cube rotates between frames");
    }
}
