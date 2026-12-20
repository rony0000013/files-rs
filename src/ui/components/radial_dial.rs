//! Filee-style 2-level hierarchical Radial "Donut" Dial for local file tools.
//!
//! Styled to match `files-rs` Fluent dark glass aesthetic:
//! frosted outer ring, hairline borders, rounded action capsules with `›` chevron
//! on submenu nodes (`Convert ›`, `Rotate ›`, `Transform ›`), and a center hub
//! that acts as `← Back` in Level 2 or closes from Level 1.

use crate::core::file_tools::{RadialNode, ToolMenuEntry};
use crate::ui::constants::UiConstants;
use gpui::*;
use std::path::PathBuf;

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
}

pub fn render_radial_dial(
    dial: &RadialDialState,
    win_w: f32,
    win_h: f32,
    view: Entity<crate::app::AppWindow>,
) -> impl IntoElement {
    let in_submenu = dial.active_submenu.is_some();
    let ring_r = if in_submenu { 156.0f32 } else { 152.0f32 };
    let node_r = 112.0f32;
    let margin = ring_r + 28.0;
    let cx_px = f32::from(dial.center.x).clamp(margin, (win_w - margin).max(margin));
    let cy_px = f32::from(dial.center.y).clamp(margin, (win_h - margin).max(margin));

    let v_dismiss = view.clone();
    let v_hub = view.clone();

    let (hub_icon, hub_title, hub_hint) = if let Some((ref title, _)) = dial.active_submenu {
        ("\u{E72B}", title.clone(), "Click to go back")
    } else if let Some(idx) = dial.hovered_index {
        let lbl = dial
            .root_nodes
            .get(idx)
            .map(|n| match n {
                RadialNode::Action(e) => e.label.clone(),
                RadialNode::Submenu { label, .. } => label.clone(),
            })
            .unwrap_or_default();
        ("\u{E90F}", lbl, "Esc to close")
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

    let mut layer = div()
        .id("filee-radial-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000055u32))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            v_dismiss.update(cx, |this, cx| {
                this.state.radial_dial = None;
                cx.notify();
            });
        })
        // Frosted Fluent glass donut track
        .child(
            div()
                .absolute()
                .left(px(cx_px - ring_r))
                .top(px(cy_px - ring_r))
                .w(px(ring_r * 2.0))
                .h(px(ring_r * 2.0))
                .rounded(px(ring_r))
                .bg(rgba(0x16161AE8u32))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF1Cu32))
                .shadow_lg(),
        )
        // Subtle inner guide ring
        .child(
            div()
                .absolute()
                .left(px(cx_px - (node_r + 1.0)))
                .top(px(cy_px - (node_r + 1.0)))
                .w(px((node_r + 1.0) * 2.0))
                .h(px((node_r + 1.0) * 2.0))
                .rounded(px(node_r + 1.0))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF0Cu32)),
        )
        // Center Fluent Hub (Back in Level 2, Close in Level 1)
        .child(
            div()
                .id("filee-radial-hub")
                .absolute()
                .left(px(cx_px - 52.0))
                .top(px(cy_px - 52.0))
                .w(px(104.0))
                .h(px(104.0))
                .rounded(px(52.0))
                .bg(rgba(0x1F1F24F8u32))
                .border(px(1.5))
                .border_color(if in_submenu {
                    rgba(0x60CDFF99u32)
                } else {
                    rgba(0xFFFFFF22u32)
                })
                .hover(|s| s.bg(rgba(0x282830F8u32)).border_color(rgb(0x60CDFF)))
                .shadow_md()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(10.0))
                .gap(px(3.0))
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
                        .text_size(px(10.5))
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
                        .text_size(px(9.0))
                        .text_color(rgba(0xFFFFFF66u32))
                        .child(hub_hint),
                ),
        );

    let render_card = |id: String,
                       angle: f32,
                       icon: &'static str,
                       short_label: String,
                       has_chevron: bool,
                       on_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>| {
        let card_w = if has_chevron { 108.0f32 } else { 92.0f32 };
        let card_h = 38.0f32;
        let left = cx_px + angle.cos() * node_r - card_w * 0.5;
        let top = cy_px + angle.sin() * node_r - card_h * 0.5;

        div()
            .id(SharedString::from(id))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(card_w))
            .h(px(card_h))
            .px(px(10.0))
            .rounded(px(10.0))
            .bg(rgba(0x28282FF5u32))
            .border(px(1.0))
            .border_color(rgba(0xFFFFFF20u32))
            .shadow_md()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0x0078D4F0u32)).border_color(rgb(0x60CDFF)))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(4.0))
            .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
                cx.stop_propagation();
                on_click(ev, win, cx);
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_family(UiConstants::FONT_ICONS)
                            .text_color(if has_chevron {
                                rgb(0x60CDFF)
                            } else {
                                rgb(0xF3F3F5)
                            })
                            .child(icon),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0xF3F3F5))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(short_label),
                    ),
            )
            .children(if has_chevron {
                Some(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(0xFFFFFF99u32))
                        .child("›"),
                )
            } else {
                None
            })
    };

    if let Some((_, ref children)) = dial.active_submenu {
        let n = children.len().max(1);
        for (idx, entry) in children.iter().enumerate() {
            let angle = -std::f32::consts::FRAC_PI_2
                + (idx as f32 / n as f32) * std::f32::consts::TAU;
            let paths = dial.paths.clone();
            let action = entry.action.clone();
            let needs_dialog = entry.needs_dialog;
            let v_click = view.clone();
            layer = layer.child(render_card(
                format!("radial-sub-{idx}"),
                angle,
                entry.icon,
                entry.short_label.clone(),
                false,
                Box::new(move |_, _, cx| {
                    let p = paths.clone();
                    let a = action.clone();
                    v_click.update(cx, |this, cx| {
                        this.state.radial_dial = None;
                        if needs_dialog {
                            this.open_file_tools_dialog(p, a, cx);
                        } else {
                            this.run_file_tool_action(p, a, cx);
                        }
                    });
                }),
            ));
        }
    } else {
        let n = dial.root_nodes.len().max(1);
        for (idx, node) in dial.root_nodes.iter().enumerate() {
            let angle = -std::f32::consts::FRAC_PI_2
                + (idx as f32 / n as f32) * std::f32::consts::TAU;
            match node {
                RadialNode::Action(entry) => {
                    let paths = dial.paths.clone();
                    let action = entry.action.clone();
                    let needs_dialog = entry.needs_dialog;
                    let v_click = view.clone();
                    layer = layer.child(render_card(
                        format!("radial-root-{idx}"),
                        angle,
                        entry.icon,
                        entry.short_label.clone(),
                        false,
                        Box::new(move |_, _, cx| {
                            let p = paths.clone();
                            let a = action.clone();
                            v_click.update(cx, |this, cx| {
                                this.state.radial_dial = None;
                                if needs_dialog {
                                    this.open_file_tools_dialog(p, a, cx);
                                } else {
                                    this.run_file_tool_action(p, a, cx);
                                }
                            });
                        }),
                    ));
                }
                RadialNode::Submenu {
                    short_label,
                    icon,
                    children,
                    label,
                } => {
                    let sub_title = label.clone();
                    let sub_children = children.clone();
                    let v_click = view.clone();
                    layer = layer.child(render_card(
                        format!("radial-root-sub-{idx}"),
                        angle,
                        icon,
                        short_label.clone(),
                        true,
                        Box::new(move |_, _, cx| {
                            let t = sub_title.clone();
                            let c = sub_children.clone();
                            v_click.update(cx, |this, cx| {
                                this.radial_dial_enter_submenu(t, c, cx);
                            });
                        }),
                    ));
                }
            }
        }
    }

    layer
}
