//! Filee-style cursor-centered Radial "Donut" Dial for local file tools.
//!
//! Triggered via `Ctrl+Drag` (Win/Linux) / `Alt+Drag` (macOS) or `Ctrl+Shift+T`
//! depending on `config.experimental.file_tools_trigger_mode`.

use crate::core::file_tools::ToolMenuEntry;
use crate::ui::constants::{ThemePalette, UiConstants};
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct RadialDialState {
    pub center: Point<Pixels>,
    pub paths: Vec<PathBuf>,
    pub actions: Vec<ToolMenuEntry>,
    pub hovered_index: Option<usize>,
}

impl RadialDialState {
    pub fn new(center: Point<Pixels>, paths: Vec<PathBuf>, actions: Vec<ToolMenuEntry>) -> Self {
        Self {
            center,
            paths,
            actions,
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
    let palette = ThemePalette::current();
    let radius = 112.0f32;
    let margin = 175.0f32;
    let cx_px = f32::from(dial.center.x).clamp(margin, (win_w - margin).max(margin));
    let cy_px = f32::from(dial.center.y).clamp(margin, (win_h - margin).max(margin));

    let v_dismiss = view.clone();
    let v_center_dismiss = view.clone();

    let count = dial.actions.len().max(1);
    let hub_label = dial
        .hovered_index
        .and_then(|i| dial.actions.get(i))
        .map(|a| a.label.clone())
        .unwrap_or_else(|| {
            if dial.paths.len() == 1 {
                "1 file".to_string()
            } else {
                format!("{} files", dial.paths.len())
            }
        });

    let mut layer = div()
        .id("filee-radial-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000044u32))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            v_dismiss.update(cx, |this, cx| {
                this.state.radial_dial = None;
                cx.notify();
            });
        })
        // Translucent outer ring visual
        .child(
            div()
                .absolute()
                .left(px(cx_px - (radius + 36.0)))
                .top(px(cy_px - (radius + 36.0)))
                .w(px((radius + 36.0) * 2.0))
                .h(px((radius + 36.0) * 2.0))
                .rounded(px(radius + 36.0))
                .bg(rgba(0x10141A88u32))
                .border(px(1.5))
                .border_color(rgba(palette.card_stroke_rgba))
                .shadow_lg(),
        )
        // Center "donut hole" hub
        .child(
            div()
                .id("filee-radial-hub")
                .absolute()
                .left(px(cx_px - 52.0))
                .top(px(cy_px - 52.0))
                .w(px(104.0))
                .h(px(104.0))
                .rounded(px(52.0))
                .bg(rgba(palette.bg_mica_root_rgba))
                .border(px(1.5))
                .border_color(rgba(0x60CDFF66u32))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(8.0))
                .gap(px(2.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    v_center_dismiss.update(cx, |this, cx| {
                        this.state.radial_dial = None;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_family(UiConstants::FONT_ICONS)
                        .text_color(rgb(0x60CDFF))
                        .child("\u{E90F}"),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgba(palette.text_primary_rgba))
                        .text_center()
                        .child(hub_label),
                )
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(rgba(palette.text_muted_rgba))
                        .child("Esc to close"),
                ),
        );

    for (idx, entry) in dial.actions.iter().enumerate() {
        let angle = -std::f32::consts::FRAC_PI_2
            + (idx as f32 / count as f32) * std::f32::consts::TAU;
        let pill_w = 96.0f32;
        let pill_h = 34.0f32;
        let px_left = cx_px + angle.cos() * radius - pill_w * 0.5;
        let py_top = cy_px + angle.sin() * radius - pill_h * 0.5;

        let paths = dial.paths.clone();
        let action = entry.action.clone();
        let needs_dialog = entry.needs_dialog;
        let v_click = view.clone();
        let is_hovered = dial.hovered_index == Some(idx);

        layer = layer.child(
            div()
                .id(SharedString::from(format!("radial-slice-{idx}")))
                .absolute()
                .left(px(px_left))
                .top(px(py_top))
                .w(px(pill_w))
                .h(px(pill_h))
                .px(px(8.0))
                .rounded(px(17.0))
                .bg(if is_hovered {
                    rgba(UiConstants::ACCENT_RGBA)
                } else {
                    rgba(palette.bg_card_rgba)
                })
                .border(px(1.0))
                .border_color(if is_hovered {
                    rgb(0x60CDFF)
                } else {
                    rgba(palette.card_stroke_rgba)
                })
                .shadow_md()
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x0078D4EEu32)).border_color(rgb(0x60CDFF)))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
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
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_family(UiConstants::FONT_ICONS)
                        .text_color(rgba(palette.text_primary_rgba))
                        .child(entry.icon),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgba(palette.text_primary_rgba))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(entry.short_label.clone()),
                ),
        );
    }

    layer
}
