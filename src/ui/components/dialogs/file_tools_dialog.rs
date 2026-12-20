//! Compact Fluent/Mica parameter popover for Filee-style local file tools.

use crate::core::file_tools::FileToolAction;
use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputState, TextInputStyle,
};
use crate::ui::constants::{ThemePalette, UiConstants};
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct FileToolsDialogState {
    pub paths: Vec<PathBuf>,
    pub action: FileToolAction,
    pub text_param: TextInputState,
    pub resize_percent: Option<u32>,
    pub target_kb: u32,
    pub gif_fps: u32,
    pub gif_width: u32,
    pub archive_format: String,
}

impl FileToolsDialogState {
    pub fn new(paths: Vec<PathBuf>, action: FileToolAction) -> Self {
        let initial_text = match &action {
            FileToolAction::PdfSplit { range } => range.clone(),
            FileToolAction::CompressImageTargetKb { target_kb } => target_kb.to_string(),
            FileToolAction::ResizeImage { width: Some(w), .. } => w.to_string(),
            _ => String::new(),
        };
        let text_param = TextInputState::new(initial_text);
        Self {
            paths,
            action,
            text_param,
            resize_percent: Some(50),
            target_kb: 500,
            gif_fps: 12,
            gif_width: 480,
            archive_format: "zip".to_string(),
        }
    }

    pub fn title(&self) -> &'static str {
        match &self.action {
            FileToolAction::ResizeImage { .. } => "Resize Image(s)",
            FileToolAction::CompressImageTargetKb { .. } => "Compress to Target Size",
            FileToolAction::PdfSplit { .. } => "Split / Extract PDF Pages",
            FileToolAction::PdfMerge => "Merge PDFs",
            FileToolAction::VideoToGif { .. } => "Convert Video to GIF",
            FileToolAction::RepackArchive { .. } => "Repack Archive",
            _ => "File Tool",
        }
    }

    pub fn resolved_action(&self) -> FileToolAction {
        match &self.action {
            FileToolAction::ResizeImage { .. } => {
                if let Some(pct) = self.resize_percent {
                    FileToolAction::ResizeImage {
                        width: None,
                        height: None,
                        percent: Some(pct),
                    }
                } else {
                    let w = self.text_param.text.trim().parse::<u32>().ok().unwrap_or(1280);
                    FileToolAction::ResizeImage {
                        width: Some(w.clamp(16, 16384)),
                        height: None,
                        percent: None,
                    }
                }
            }
            FileToolAction::CompressImageTargetKb { .. } => {
                let kb = self
                    .text_param
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .unwrap_or(self.target_kb);
                FileToolAction::CompressImageTargetKb {
                    target_kb: kb.clamp(10, 50_000),
                }
            }
            FileToolAction::PdfSplit { .. } => FileToolAction::PdfSplit {
                range: if self.text_param.text.trim().is_empty() {
                    "1".to_string()
                } else {
                    self.text_param.text.trim().to_string()
                },
            },
            FileToolAction::VideoToGif { .. } => FileToolAction::VideoToGif {
                fps: self.gif_fps,
                width: self.gif_width,
            },
            FileToolAction::RepackArchive { .. } => FileToolAction::RepackArchive {
                target_format: self.archive_format.clone(),
            },
            other => other.clone(),
        }
    }
}

fn pill_btn(
    id: impl Into<SharedString>,
    label: String,
    selected: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let palette = ThemePalette::current();
    div()
        .id(id.into())
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if selected {
            rgba(UiConstants::ACCENT_RGBA)
        } else {
            rgba(0xFFFFFF12u32)
        })
        .border(px(1.0))
        .border_color(if selected {
            rgb(0x60CDFF)
        } else {
            rgba(palette.card_stroke_rgba)
        })
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(if selected {
            FontWeight(600.0)
        } else {
            FontWeight(400.0)
        })
        .text_color(if selected {
            rgb(0xFFFFFF)
        } else {
            rgba(palette.text_primary_rgba)
        })
        .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
            cx.stop_propagation();
            on_click(ev, win, cx);
        })
        .child(label)
}

impl crate::ui::components::dialogs::DialogsView {
    pub fn build_file_tools_dialog(
        state: &FileToolsDialogState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let palette = ThemePalette::current();
        let v_bg = view.clone();
        let v_close = view.clone();
        let v_run = view.clone();
        let v_cancel = view.clone();

        let mut body = div().flex().flex_col().gap(px(12.0)).w_full();

        body = body.child(
            div()
                .text_size(px(11.5))
                .text_color(rgba(palette.text_secondary_rgba))
                .child(format!(
                    "{} file(s) selected · Runs locally with zero uploads",
                    state.paths.len()
                )),
        );

        match &state.action {
            FileToolAction::ResizeImage { .. } => {
                let mut pct_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                for pct in [25u32, 50, 75] {
                    let v = view.clone();
                    let sel = state.resize_percent == Some(pct);
                    pct_row = pct_row.child(pill_btn(
                        format!("ft-resize-pct-{pct}"),
                        format!("{pct}%"),
                        sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| {
                                    s.resize_percent = Some(pct);
                                }, cx);
                            });
                        },
                    ));
                }
                for w_px in [1920u32, 1280, 800] {
                    let v = view.clone();
                    let sel = state.resize_percent.is_none()
                        && state.text_param.text.trim() == w_px.to_string();
                    pct_row = pct_row.child(pill_btn(
                        format!("ft-resize-w-{w_px}"),
                        format!("{w_px}px"),
                        sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| {
                                    s.resize_percent = None;
                                    s.text_param.text = w_px.to_string();
                                }, cx);
                            });
                        },
                    ));
                }
                body = body.child(pct_row).child(render_text_input(
                    "ft-text-param",
                    &state.text_param,
                    "Custom width px",
                    true,
                    false,
                    TextInputMode::SingleLine,
                    TextInputStyle::dialog(),
                    view.clone(),
                    std::rc::Rc::new(|app| {
                        if let Some(crate::ui::components::dialogs::DialogType::FileTools {
                            ref mut state,
                        }) = app.state.active_dialog
                        {
                            Some(&mut state.text_param)
                        } else {
                            None
                        }
                    }),
                    None,
                ));
            }
            FileToolAction::CompressImageTargetKb { .. } => {
                let mut row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                for kb in [100u32, 250, 500, 1024, 2048] {
                    let label = if kb >= 1024 {
                        format!("{} MB", kb / 1024)
                    } else {
                        format!("{kb} KB")
                    };
                    let sel = state.target_kb == kb;
                    let v = view.clone();
                    row = row.child(pill_btn(
                        format!("ft-kb-{kb}"),
                        label,
                        sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| {
                                    s.target_kb = kb;
                                    s.text_param.text = kb.to_string();
                                }, cx);
                            });
                        },
                    ));
                }
                body = body.child(row).child(render_text_input(
                    "ft-text-param",
                    &state.text_param,
                    "Target KB (e.g. 500)",
                    true,
                    false,
                    TextInputMode::SingleLine,
                    TextInputStyle::dialog(),
                    view.clone(),
                    std::rc::Rc::new(|app| {
                        if let Some(crate::ui::components::dialogs::DialogType::FileTools {
                            ref mut state,
                        }) = app.state.active_dialog
                        {
                            Some(&mut state.text_param)
                        } else {
                            None
                        }
                    }),
                    None,
                ));
            }
            FileToolAction::PdfSplit { .. } => {
                body = body
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .child("Enter 1-based page numbers or ranges (e.g. 1-3, 5, 8-10):"),
                    )
                    .child(render_text_input(
                        "ft-text-param",
                        &state.text_param,
                        "e.g. 1-3, 5, 8-10",
                        true,
                        false,
                        TextInputMode::SingleLine,
                        TextInputStyle::dialog(),
                        view.clone(),
                        std::rc::Rc::new(|app| {
                            if let Some(crate::ui::components::dialogs::DialogType::FileTools {
                                ref mut state,
                            }) = app.state.active_dialog
                            {
                                Some(&mut state.text_param)
                            } else {
                                None
                            }
                        }),
                        None,
                    ));
            }
            FileToolAction::PdfMerge => {
                let mut list = div()
                    .id("ft-merge-list")
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .max_h(px(240.0))
                    .overflow_y_scroll();
                let len = state.paths.len();
                for (idx, p) in state.paths.iter().enumerate() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let v_up = view.clone();
                    let v_down = view.clone();
                    list = list.child(
                        div()
                            .w_full()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(rgba(0xFFFFFF0Au32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(11.5))
                                    .text_color(rgba(palette.text_primary_rgba))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(format!("{}. {}", idx + 1, name)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ft-merge-up-{idx}")))
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFFFFF12u32))
                                            .opacity(if idx > 0 { 1.0 } else { 0.35 })
                                            .cursor_pointer()
                                            .text_size(px(11.0))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                cx.stop_propagation();
                                                if idx > 0 {
                                                    v_up.update(cx, |this, cx| {
                                                        this.update_file_tools_dialog(|s| {
                                                            s.paths.swap(idx, idx - 1);
                                                        }, cx);
                                                    });
                                                }
                                            })
                                            .child("↑"),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ft-merge-dn-{idx}")))
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFFFFF12u32))
                                            .opacity(if idx + 1 < len { 1.0 } else { 0.35 })
                                            .cursor_pointer()
                                            .text_size(px(11.0))
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                cx.stop_propagation();
                                                if idx + 1 < len {
                                                    v_down.update(cx, |this, cx| {
                                                        this.update_file_tools_dialog(|s| {
                                                            s.paths.swap(idx, idx + 1);
                                                        }, cx);
                                                    });
                                                }
                                            })
                                            .child("↓"),
                                    ),
                            ),
                    );
                }
                body = body.child(list);
            }
            FileToolAction::VideoToGif { .. } => {
                let mut fps_row = div().flex().flex_row().gap(px(6.0));
                for fps in [10u32, 12, 15, 24] {
                    let v = view.clone();
                    let sel = state.gif_fps == fps;
                    fps_row = fps_row.child(pill_btn(
                        format!("ft-gif-fps-{fps}"),
                        format!("{fps} FPS"),
                        sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.gif_fps = fps, cx);
                            });
                        },
                    ));
                }
                let mut w_row = div().flex().flex_row().gap(px(6.0));
                for w in [320u32, 480, 640, 800] {
                    let v = view.clone();
                    let sel = state.gif_width == w;
                    w_row = w_row.child(pill_btn(
                        format!("ft-gif-w-{w}"),
                        format!("{w}px"),
                        sel,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.gif_width = w, cx);
                            });
                        },
                    ));
                }
                body = body
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .child("Frame rate"),
                    )
                    .child(fps_row)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .child("Output width"),
                    )
                    .child(w_row);
            }
            FileToolAction::RepackArchive { .. } => {
                let mut fmt_row = div().flex().flex_row().gap(px(6.0));
                for fmt in ["zip", "tar.gz", "tar.zst"] {
                    let v = view.clone();
                    let f_owned = fmt.to_string();
                    let sel = state.archive_format == fmt;
                    fmt_row = fmt_row.child(pill_btn(
                        format!("ft-arc-{fmt}"),
                        fmt.to_uppercase(),
                        sel,
                        move |_, _, cx| {
                            let f = f_owned.clone();
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.archive_format = f, cx);
                            });
                        },
                    ));
                }
                body = body
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .child("Target archive format"),
                    )
                    .child(fmt_row);
            }
            _ => {}
        }

        let paths_run = state.paths.clone();
        let action_run = state.resolved_action();

        div()
            .w_full()
            .h_full()
            .bg(rgba(0x00000066u32))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                v_bg.update(cx, |this, cx| {
                    this.state.active_dialog = None;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(460.0))
                    .rounded(px(12.0))
                    .bg(rgba(palette.bg_mica_root_rgba))
                    .border(px(1.0))
                    .border_color(rgba(palette.card_stroke_rgba))
                    .shadow_lg()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgba(palette.text_primary_rgba))
                                    .child(state.title()),
                            )
                            .child(
                                div()
                                    .id("ft-close")
                                    .px(px(6.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xFFFFFF16u32)))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(12.0))
                                    .text_color(rgba(palette.text_secondary_rgba))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_close.update(cx, |this, cx| {
                                            this.state.active_dialog = None;
                                            cx.notify();
                                        });
                                    })
                                    .child("\u{E711}"),
                            ),
                    )
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(
                                div()
                                    .id("ft-cancel")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(0xFFFFFF12u32))
                                    .border(px(1.0))
                                    .border_color(rgba(palette.card_stroke_rgba))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(rgba(palette.text_primary_rgba))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_cancel.update(cx, |this, cx| {
                                            this.state.active_dialog = None;
                                            cx.notify();
                                        });
                                    })
                                    .child("Cancel"),
                            )
                            .child(
                                div()
                                    .id("ft-run")
                                    .px(px(18.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(UiConstants::ACCENT_RGBA))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        let p = paths_run.clone();
                                        let a = action_run.clone();
                                        v_run.update(cx, |this, cx| {
                                            this.state.active_dialog = None;
                                            this.run_file_tool_action(p, a, cx);
                                        });
                                    })
                                    .child("Run"),
                            ),
                    ),
            )
    }
}
