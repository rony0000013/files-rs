//! Filee-style 2-level hierarchical Radial "Donut" Dial with true equal-area
//! annular pie-wedge sectors painted via GPUI `PathBuilder` + polar hit-testing.
//!
//! Every option IS a seamless wedge of the Fluent dark-glass donut ring —
//! zero floating rectangular cards. Clicking a submenu wedge (`Convert ›`,
//! `Rotate ›`, `Transform ›`) transitions into its Level 2 format ring;
//! clicking the center hub goes `← Back` in Level 2 or closes from Level 1.

use crate::core::file_tools::{RadialNode, ToolMenuEntry};
use crate::ui::constants::UiConstants;
use gpui::*;
use std::path::PathBuf;

pub const R_IN: f32 = 56.0;
pub const R_OUT: f32 = 152.0;
pub const R_HOVER_POP: f32 = 7.0;
const GAP_RAD: f32 = 0.030;
const ARC_STEPS: usize = 24;

#[derive(Debug, Clone)]
pub struct RadialDialState {
    pub center: Point<Pixels>,
    pub paths: Vec<PathBuf>,
    pub root_nodes: Vec<RadialNode>,
    pub active_submenu: Option<(String, Vec<ToolMenuEntry>)>,
    pub hovered_index: Option<usize>,
}

impl RadialDialState {
    pub fn new(center: Point<Pixels>, paths: Vec<PathBuf>, root_nodes: Vec<RadialNode>) -> Self {
        Self {
            center,
            paths,
            root_nodes,
            active_submenu: None,
            hovered_index: None,
        }
    }

    pub fn active_count(&self) -> usize {
        match &self.active_submenu {
            Some((_, children)) => children.len(),
            None => self.root_nodes.len(),
        }
    }
}

/// Polar hit-test mapping cursor offset `(dx, dy)` relative to dial center
/// to an equal-area annular wedge index in `0..count`.
/// Wedge `0` is centered straight up (`-PI/2`).
pub fn hit_test_wedge(dx: f32, dy: f32, count: usize, r_in: f32, r_out: f32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let dist = dx.hypot(dy);
    if dist < r_in || dist > r_out {
        return None;
    }
    let tau = std::f32::consts::TAU;
    let span = tau / count as f32;
    let start = -std::f32::consts::FRAC_PI_2 - span * 0.5;
    let angle = dy.atan2(dx);
    let rel = (angle - start).rem_euclid(tau);
    Some(((rel / span).floor() as usize) % count)
}

/// Build a filled annular wedge path centered at `(cx, cy)` spanning `[a0, a1]` from `r_in` to `r_out`.
fn build_wedge_fill(cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32) -> Option<Path> {
    let mut pb = PathBuilder::fill();
    // Outer arc (clockwise a0 -> a1)
    for i in 0..=ARC_STEPS {
        let t = i as f32 / ARC_STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        let pt = point(px(cx + a.cos() * r_out), px(cy + a.sin() * r_out));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    // Inner arc (reverse a1 -> a0)
    for i in (0..=ARC_STEPS).rev() {
        let t = i as f32 / ARC_STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        pb.line_to(point(px(cx + a.cos() * r_in), px(cy + a.sin() * r_in)));
    }
    pb.close();
    pb.build().ok()
}

/// Build a crisp stroked outline for an annular wedge sector.
fn build_wedge_stroke(
    cx: f32,
    cy: f32,
    r_in: f32,
    r_out: f32,
    a0: f32,
    a1: f32,
    width: f32,
) -> Option<Path> {
    let mut pb = PathBuilder::stroke(px(width));
    for i in 0..=ARC_STEPS {
        let t = i as f32 / ARC_STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        let pt = point(px(cx + a.cos() * r_out), px(cy + a.sin() * r_out));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    for i in (0..=ARC_STEPS).rev() {
        let t = i as f32 / ARC_STEPS as f32;
        let a = a0 + (a1 - a0) * t;
        pb.line_to(point(px(cx + a.cos() * r_in), px(cy + a.sin() * r_in)));
    }
    pb.close();
    pb.build().ok()
}

pub fn render_radial_dial(
    dial: &RadialDialState,
    win_w: f32,
    win_h: f32,
    view: Entity<crate::app::AppWindow>,
) -> impl IntoElement {
    let in_submenu = dial.active_submenu.is_some();
    let count = dial.active_count();
    let margin = R_OUT + R_HOVER_POP + 24.0;
    let cx_px = f32::from(dial.center.x).clamp(margin, (win_w - margin).max(margin));
    let cy_px = f32::from(dial.center.y).clamp(margin, (win_h - margin).max(margin));
    let hovered = dial.hovered_index;

    let (hub_icon, hub_title, hub_hint) = if let Some((ref title, _)) = dial.active_submenu {
        if let Some(idx) = hovered
            && let Some((_, children)) = &dial.active_submenu
            && let Some(e) = children.get(idx)
        {
            (e.icon, e.label.clone(), "Click hub for back")
        } else {
            ("\u{E72B}", title.clone(), "← Back")
        }
    } else if let Some(idx) = hovered
        && let Some(node) = dial.root_nodes.get(idx)
    {
        match node {
            RadialNode::Action(e) => (e.icon, e.label.clone(), "Click to run"),
            RadialNode::Submenu { label, icon, .. } => (*icon, label.clone(), "Click for formats"),
        }
    } else {
        let count_lbl = if dial.paths.len() == 1 {
            dial.paths[0]
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "1 file".to_string())
        } else {
            format!("{} files", dial.paths.len())
        };
        ("\u{E90F}", count_lbl, "Esc to close")
    };

    // Collect pure Copy-safe wedge label descriptors before building elements
    let labels: Vec<(&'static str, String, bool)> = match &dial.active_submenu {
        Some((_, children)) => children
            .iter()
            .map(|e| (e.icon, e.short_label.clone(), false))
            .collect(),
        None => dial
            .root_nodes
            .iter()
            .map(|n| match n {
                RadialNode::Action(e) => (e.icon, e.short_label.clone(), false),
                RadialNode::Submenu {
                    short_label, icon, ..
                } => (*icon, short_label.clone(), true),
            })
            .collect(),
    };

    let v_move = view.clone();
    let v_down = view.clone();
    let v_hub = view;

    let mut layer = div()
        .id("filee-radial-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000050u32))
        .cursor_pointer()
        .on_mouse_move(move |ev, _, cx| {
            let dx = f32::from(ev.position.x) - cx_px;
            let dy = f32::from(ev.position.y) - cy_px;
            let hit = hit_test_wedge(dx, dy, count, R_IN, R_OUT + R_HOVER_POP);
            v_move.update(cx, |this, cx| {
                this.radial_dial_set_hover(hit, cx);
            });
        })
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let dx = f32::from(ev.position.x) - cx_px;
            let dy = f32::from(ev.position.y) - cy_px;
            let dist = dx.hypot(dy);
            let hit = hit_test_wedge(dx, dy, count, R_IN, R_OUT + R_HOVER_POP);
            v_down.update(cx, |this, cx| {
                if dist < R_IN {
                    if in_submenu {
                        this.radial_dial_back(cx);
                    } else {
                        this.state.radial_dial = None;
                        cx.notify();
                    }
                } else if let Some(idx) = hit {
                    this.radial_dial_activate(idx, cx);
                } else {
                    this.state.radial_dial = None;
                    cx.notify();
                }
            });
        })
        // Painted equal-area annular pie wedges (Fluent dark glass)
        .child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    if count == 0 {
                        return;
                    }
                    let tau = std::f32::consts::TAU;
                    let span = tau / count as f32;
                    let base_start = -std::f32::consts::FRAC_PI_2 - span * 0.5;
                    let half_gap = if count > 1 { GAP_RAD * 0.5 } else { 0.0 };

                    for idx in 0..count {
                        let is_hov = hovered == Some(idx);
                        let a0 = base_start + idx as f32 * span + half_gap;
                        let a1 = base_start + (idx + 1) as f32 * span - half_gap;
                        let r_out = if is_hov { R_OUT + R_HOVER_POP } else { R_OUT };
                        let r_in = if is_hov { R_IN + 1.0 } else { R_IN + 2.0 };

                        let fill = if is_hov {
                            rgba(0x0078D4EEu32)
                        } else {
                            rgba(0x1E1E24ECu32)
                        };
                        let stroke = if is_hov {
                            rgba(0x60CDFFFFu32)
                        } else {
                            rgba(0xFFFFFF20u32)
                        };

                        if let Some(p) = build_wedge_fill(cx_px, cy_px, r_in, r_out, a0, a1) {
                            window.paint_path(p, fill);
                        }
                        if let Some(s) = build_wedge_stroke(cx_px, cy_px, r_in, r_out, a0, a1, if is_hov { 1.5 } else { 1.0 }) {
                            window.paint_path(s, stroke);
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        );

    // Borderless, transparent icon + label centered at each wedge's polar midpoint
    if count > 0 {
        let tau = std::f32::consts::TAU;
        let span = tau / count as f32;
        let base_start = -std::f32::consts::FRAC_PI_2;
        let mid_r = (R_IN + R_OUT) * 0.5;
        let label_w = 88.0f32;
        let label_h = 40.0f32;

        for (idx, (icon, short_label, has_chevron)) in labels.into_iter().enumerate() {
            let is_hov = hovered == Some(idx);
            let angle = base_start + idx as f32 * span;
            let r_lbl = if is_hov { mid_r + R_HOVER_POP * 0.45 } else { mid_r };
            let lx = cx_px + angle.cos() * r_lbl - label_w * 0.5;
            let ly = cy_px + angle.sin() * r_lbl - label_h * 0.5;

            layer = layer.child(
                div()
                    .absolute()
                    .left(px(lx))
                    .top(px(ly))
                    .w(px(label_w))
                    .h(px(label_h))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(if is_hov {
                                rgb(0xFFFFFF)
                            } else if has_chevron {
                                rgb(0x60CDFF)
                            } else {
                                rgb(0xF0F0F3)
                            })
                            .child(icon),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(if is_hov {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(0xF0F0F3)
                                    })
                                    .whitespace_nowrap()
                                    .child(short_label),
                            )
                            .children(if has_chevron {
                                Some(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(if is_hov {
                                            rgb(0xFFFFFF)
                                        } else {
                                            rgba(0xFFFFFF99u32)
                                        })
                                        .child("›"),
                                )
                            } else {
                                None
                            }),
                    ),
            );
        }
    }

    // Center Fluent dark-glass hub (Back in Level 2, Close in Level 1)
    let hub_r = R_IN - 4.0;
    layer = layer.child(
        div()
            .id("filee-radial-hub")
            .absolute()
            .left(px(cx_px - hub_r))
            .top(px(cy_px - hub_r))
            .w(px(hub_r * 2.0))
            .h(px(hub_r * 2.0))
            .rounded(px(hub_r))
            .bg(rgba(0x141418F5u32))
            .border(px(1.2))
            .border_color(if in_submenu {
                rgba(0x60CDFFAAu32)
            } else {
                rgba(0xFFFFFF22u32)
            })
            .shadow_md()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(10.0))
            .gap(px(2.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                v_hub.update(cx, |this, cx| {
                    if in_submenu {
                        this.radial_dial_back(cx);
                    } else {
                        this.state.radial_dial = None;
                        cx.notify();
                    }
                });
            })
            .child(
                div()
                    .text_size(px(13.0))
                    .font_family(UiConstants::FONT_ICONS)
                    .text_color(rgb(0x60CDFF))
                    .child(hub_icon),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(10.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgb(0xF3F3F5))
                    .text_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(hub_title),
            )
            .child(
                div()
                    .text_size(px(8.5))
                    .text_color(rgba(0xFFFFFF70u32))
                    .child(hub_hint),
            ),
    );

    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::rust_2024::test]
    fn test_hit_test_wedge_bounds_and_hole() {
        assert_eq!(hit_test_wedge(0.0, 0.0, 4, R_IN, R_OUT), None);
        assert_eq!(hit_test_wedge(30.0, 0.0, 4, R_IN, R_OUT), None);
        assert_eq!(hit_test_wedge(R_OUT + 10.0, 0.0, 4, R_IN, R_OUT), None);
        assert_eq!(hit_test_wedge(0.0, -100.0, 0, R_IN, R_OUT), None);
    }

    #[::core::prelude::rust_2024::test]
    fn test_hit_test_wedge_equal_area_sectors() {
        // N = 4: 0=top, 1=right, 2=bottom, 3=left
        assert_eq!(hit_test_wedge(0.0, -100.0, 4, R_IN, R_OUT), Some(0));
        assert_eq!(hit_test_wedge(100.0, 0.0, 4, R_IN, R_OUT), Some(1));
        assert_eq!(hit_test_wedge(0.0, 100.0, 4, R_IN, R_OUT), Some(2));
        assert_eq!(hit_test_wedge(-100.0, 0.0, 4, R_IN, R_OUT), Some(3));

        // N = 3: 0=top, 1=bottom-right, 2=bottom-left
        assert_eq!(hit_test_wedge(0.0, -100.0, 3, R_IN, R_OUT), Some(0));
        assert_eq!(hit_test_wedge(86.0, 50.0, 3, R_IN, R_OUT), Some(1));
        assert_eq!(hit_test_wedge(-86.0, 50.0, 3, R_IN, R_OUT), Some(2));

        // N = 5: 0=top, angles step by 72°
        assert_eq!(hit_test_wedge(0.0, -100.0, 5, R_IN, R_OUT), Some(0));
        let a1 = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU / 5.0;
        assert_eq!(
            hit_test_wedge(a1.cos() * 100.0, a1.sin() * 100.0, 5, R_IN, R_OUT),
            Some(1)
        );
    }
}
