//! Dock layout rendering (T5.6): splits, tab groups, hide buttons and payload drag & drop.

use hlam_dock::{Axis, LayoutNode, PanelId};
use rune::tok::{self, radius, type_};
use rune::{Color, DragPayload, El, PointerEvent, Tx, col, el, row, text};

use super::{ShellState, panel_slug};

/// Payload carried when dragging a dock tab into another tab group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockDrag(pub PanelId);

pub fn render_dock(s: &ShellState, t: &tok::Theme, dark: bool) -> El {
    col()
        .key("dock")
        .role("tablist")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .padding(2.0)
        .gap(2.0)
        .items_stretch()
        .child(render_node(s, &s.dock.root, "root", t, dark))
}

fn render_node(s: &ShellState, node: &LayoutNode, path: &str, t: &tok::Theme, dark: bool) -> El {
    match node {
        LayoutNode::Split { axis, ratio, a, b } => {
            let ratio = ratio.clamp(0.1, 0.9);
            let left = render_node(s, a, &format!("{path}a"), t, dark)
                .grow(ratio)
                .flex_basis(0.0)
                .min_w(0.0)
                .min_h(0.0);
            let right = render_node(s, b, &format!("{path}b"), t, dark)
                .grow(1.0 - ratio)
                .flex_basis(0.0)
                .min_w(0.0)
                .min_h(0.0);
            let container = match axis {
                Axis::Horizontal => row(),
                Axis::Vertical => col(),
            };
            container
                .key(format!("dock-split-{path}"))
                .w_full()
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .gap(2.0)
                .items_stretch()
                .child(left)
                .child(right)
        }
        LayoutNode::Panel(panel) => {
            let slug = panel_slug(*panel);
            render_group(s, &[*panel], 0, &slug, t, dark)
        }
        LayoutNode::Tabs(tabs) => {
            let slug = tabs
                .panels
                .first()
                .map(|p| panel_slug(*p))
                .unwrap_or_else(|| "empty".to_string());
            render_group(s, &tabs.panels, tabs.active, &slug, t, dark)
        }
    }
}

fn render_group(
    s: &ShellState,
    panels: &[PanelId],
    active_index: usize,
    slug: &str,
    t: &tok::Theme,
    dark: bool,
) -> El {
    if panels.is_empty() {
        return col()
            .key(format!("dock-group-{slug}"))
            .w_full()
            .h_full()
            .items_center()
            .justify_center()
            .fill(t.card)
            .child(text("No panels visible").color(t.text_secondary));
    }
    let active_index = active_index.min(panels.len() - 1);
    let target = panels[active_index];
    let active_name = panel_slug(target);
    let accent = tok::accent(0, dark);

    let mut strip = row()
        .key(format!("dock-tabs-{slug}"))
        .role("tablist")
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(1.0)
        .px(2.0)
        .py(2.0)
        .fill(t.control_track);

    for (index, panel) in panels.iter().copied().enumerate() {
        let selected = index == active_index;
        let panel_slug = panel_slug(panel);
        let tab = el()
            .key(format!("dock-tab-{panel_slug}"))
            .role("tab")
            .label(panel.name())
            .checked(selected)
            .focusable(true)
            .h(22.0)
            .px(4.0)
            .center_y()
            .radius(radius::SM)
            .fill(if selected {
                accent.alpha(0.22)
            } else {
                Color::TRANSPARENT
            })
            .hover(t.hover)
            .on_press(move |st: &mut ShellState| {
                if st.dock.focus(panel) {
                    st.status = format!("Focused panel {}", panel.name());
                    st.refresh_menus();
                }
            })
            .drag_payload(DockDrag(panel))
            .child(
                text(panel.name().to_string())
                    .font(type_::LABEL)
                    .color(if selected { accent } else { t.text }),
            );
        strip = strip.child(tab);
    }
    // One compact hide button for the active panel (the legacy tab bar has no per-tab close
    // buttons; other panels are toggled from View > Panels).
    strip = strip.child(
        el().key(format!("dock-hide-{active_name}"))
            .role("button")
            .label(format!("Hide {}", target.name()))
            .focusable(true)
            .size(18.0, 18.0)
            .center()
            .radius(radius::SM)
            .hover(t.hover)
            .on_press(move |st: &mut ShellState| st.hide_panel(target))
            .child(text("×").color(t.text_secondary)),
    );

    let content = col()
        .key(format!("dock-content-{active_name}"))
        .w_full()
        .grow(1.0)
        .flex_basis(0.0)
        .min_h(0.0)
        .items_stretch()
        .fill(t.card)
        .child(super::panels::render_panel(s, target, t));

    let group = col()
        .key(format!("dock-group-{slug}"))
        .role("group")
        .label(format!("{} panel group", target.name()))
        .w_full()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .radius(radius::SM)
        .items_stretch()
        .child(strip)
        .child(content);
    let _ = active_name;
    group
        .accepts_payload(|_: &ShellState, payload: &DragPayload| payload.is::<DockDrag>())
        .on_payload_drop(
            move |st: &mut ShellState, payload: &DragPayload, _pt: PointerEvent, _tx: &mut Tx| {
                let Some(drag) = payload.downcast_ref::<DockDrag>() else {
                    return;
                };
                let panel = drag.0;
                let mut moved = false;
                if panel != target {
                    moved = st.dock.tab_into(panel, target);
                }
                if moved {
                    st.dock.focus(panel);
                    st.status = format!("Moved panel {} into {}", panel.name(), target.name());
                    st.refresh_menus();
                } else {
                    st.status = format!("Panel {} stays", panel.name());
                }
            },
        )
}
