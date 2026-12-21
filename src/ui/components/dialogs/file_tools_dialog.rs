//! Fine-grained Fluent dark-glass **File Tools Studio** modal for:
//! - **PDF Studio**: Compress (Light / Balanced / Aggressive / Target KB / Strip Metadata),
//!   Convert (PNG / JPG / TXT / MD / HTML), Split page range, Rotate, and Merge (reorderable).
//! - **Image Studio**: Format conversion, Quality preset, Target KB cap, Resize %, Custom width,
//!   Rotate / Flip, Strip EXIF/Metadata, and Lossless PNG optimization.
//! - **Media Studio** (FFmpeg): Format conversion (MP4/MKV/WebM/MOV/GIF/MP3/FLAC/WAV),
//!   CRF quality, Max resolution cap, Audio bitrate, Strip Audio, GIF FPS/width.
//! - **Archive Studio**: Repack format (ZIP/TAR.GZ/TAR.ZST) & compression level (Fast/Balanced/Max).

use crate::core::file_tools::{
    classify_paths, ArchiveCompressLevel, FileToolAction, FileToolCategory, ImageTargetFormat,
    PdfCompressLevel,
};
use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputState, TextInputStyle,
};
use crate::ui::constants::UiConstants;
use crate::ui::views::helpers::format_size;
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioTab {
    Compress,
    Convert,
    Resize,
    Transform,
    Split,
    Merge,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileToolsDialogState {
    pub paths: Vec<PathBuf>,
    pub action: FileToolAction,
    pub category: FileToolCategory,
    pub studio_tab: StudioTab,
    pub total_input_bytes: u64,
    pub text_param: TextInputState,
    // Image fine-grained controls
    pub image_format: Option<ImageTargetFormat>,
    pub image_quality: u8,
    pub target_kb: Option<u32>,
    pub resize_percent: Option<u32>,
    pub rotate_degrees: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub strip_metadata: bool,
    pub lossless_png_opt: bool,
    // PDF fine-grained controls
    pub pdf_level: PdfCompressLevel,
    pub pdf_convert_fmt: String,
    pub pdf_rotate_degrees: u16,
    // Media fine-grained controls
    pub media_format: String,
    pub media_crf: u8,
    pub media_max_height: Option<u32>,
    pub media_audio_kbps: u32,
    pub media_strip_audio: bool,
    pub gif_fps: u32,
    pub gif_width: u32,
    // Archive fine-grained controls
    pub archive_format: String,
    pub archive_level: ArchiveCompressLevel,
}

impl FileToolsDialogState {
    pub fn new(paths: Vec<PathBuf>, action: FileToolAction) -> Self {
        let total_input_bytes: u64 = paths
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let category = classify_paths(&paths).unwrap_or(FileToolCategory::Image);

        let studio_tab = match &action {
            FileToolAction::PdfMerge => StudioTab::Merge,
            FileToolAction::PdfSplit { .. } => StudioTab::Split,
            FileToolAction::PdfRotate { .. }
            | FileToolAction::RotateImage { .. }
            | FileToolAction::FlipImage { .. } => StudioTab::Transform,
            FileToolAction::ResizeImage { .. } => StudioTab::Resize,
            FileToolAction::PdfToPng
            | FileToolAction::PdfToJpg
            | FileToolAction::PdfToText
            | FileToolAction::PdfToMarkdown
            | FileToolAction::PdfToHtml
            | FileToolAction::ConvertImage { .. }
            | FileToolAction::ConvertMedia { .. }
            | FileToolAction::VideoToGif { .. }
            | FileToolAction::RepackArchive { .. } => StudioTab::Convert,
            _ => StudioTab::Compress,
        };

        let initial_text = match &action {
            FileToolAction::PdfSplit { range } => range.clone(),
            FileToolAction::CompressImageTargetKb { target_kb } => target_kb.to_string(),
            FileToolAction::ResizeImage { width: Some(w), .. } => w.to_string(),
            _ => String::new(),
        };

        let media_format = match &action {
            FileToolAction::VideoToGif { .. } => "gif".to_string(),
            FileToolAction::ConvertMedia { target_ext } => target_ext.clone(),
            FileToolAction::ExtractAudio { format } => format.clone(),
            _ if category == FileToolCategory::Audio => "mp3".to_string(),
            _ => "mp4".to_string(),
        };

        Self {
            paths,
            action,
            category,
            studio_tab,
            total_input_bytes,
            text_param: TextInputState::new(initial_text),
            image_format: None,
            image_quality: 82,
            target_kb: None,
            resize_percent: None,
            rotate_degrees: 0,
            flip_h: false,
            flip_v: false,
            strip_metadata: true,
            lossless_png_opt: false,
            pdf_level: PdfCompressLevel::Balanced,
            pdf_convert_fmt: "png".to_string(),
            pdf_rotate_degrees: 90,
            media_format,
            media_crf: 24,
            media_max_height: None,
            media_audio_kbps: 192,
            media_strip_audio: false,
            gif_fps: 12,
            gif_width: 480,
            archive_format: "zip".to_string(),
            archive_level: ArchiveCompressLevel::Balanced,
        }
    }

    pub fn title(&self) -> &'static str {
        match self.category {
            FileToolCategory::Pdf => "PDF Studio",
            FileToolCategory::Image => "Image Studio",
            FileToolCategory::Video | FileToolCategory::Audio => "Media Studio",
            FileToolCategory::Archive => "Archive Studio",
            FileToolCategory::Mixed => "File Tools Studio",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self.category {
            FileToolCategory::Pdf => "\u{EA90}",
            FileToolCategory::Image => "\u{EB9F}",
            FileToolCategory::Video => "\u{E714}",
            FileToolCategory::Audio => "\u{E8D6}",
            FileToolCategory::Archive => "\u{F012}",
            FileToolCategory::Mixed => "\u{E90F}",
        }
    }

    pub fn resolved_action(&self) -> FileToolAction {
        match self.category {
            FileToolCategory::Pdf => match self.studio_tab {
                StudioTab::Compress => {
                    let parsed_kb = self
                        .text_param
                        .text
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|&v| v >= 10);
                    FileToolAction::PdfCompress {
                        level: self.pdf_level,
                        strip_metadata: self.strip_metadata,
                        target_kb: parsed_kb.or(self.target_kb),
                    }
                }
                StudioTab::Convert => match self.pdf_convert_fmt.as_str() {
                    "jpg" => FileToolAction::PdfToJpg,
                    "txt" => FileToolAction::PdfToText,
                    "md" => FileToolAction::PdfToMarkdown,
                    "html" => FileToolAction::PdfToHtml,
                    _ => FileToolAction::PdfToPng,
                },
                StudioTab::Split => FileToolAction::PdfSplit {
                    range: if self.text_param.text.trim().is_empty() {
                        "1".to_string()
                    } else {
                        self.text_param.text.trim().to_string()
                    },
                },
                StudioTab::Transform => FileToolAction::PdfRotate {
                    degrees: self.pdf_rotate_degrees,
                },
                StudioTab::Merge => FileToolAction::PdfMerge,
                StudioTab::Resize => FileToolAction::PdfCompress {
                    level: self.pdf_level,
                    strip_metadata: self.strip_metadata,
                    target_kb: self.target_kb,
                },
            },
            FileToolCategory::Image => {
                let custom_w = self
                    .text_param
                    .text
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|&w| w >= 16);
                let target_kb = if self.studio_tab == StudioTab::Compress {
                    self.target_kb
                } else {
                    None
                };
                FileToolAction::ImagePipeline {
                    target_format: self.image_format,
                    quality: self.image_quality,
                    target_kb,
                    resize_percent: self.resize_percent,
                    max_width: if self.resize_percent.is_none() {
                        custom_w
                    } else {
                        None
                    },
                    rotate_degrees: self.rotate_degrees,
                    flip_h: self.flip_h,
                    flip_v: self.flip_v,
                    strip_metadata: self.strip_metadata,
                    lossless_png_opt: self.lossless_png_opt,
                }
            }
            FileToolCategory::Video | FileToolCategory::Audio => FileToolAction::MediaPipeline {
                target_ext: self.media_format.clone(),
                crf: self.media_crf,
                max_height: self.media_max_height,
                audio_bitrate_kbps: self.media_audio_kbps,
                strip_audio: self.media_strip_audio,
                gif_fps: self.gif_fps,
                gif_width: self.gif_width,
            },
            FileToolCategory::Archive => FileToolAction::ArchivePipeline {
                target_format: self.archive_format.clone(),
                level: self.archive_level,
            },
            FileToolCategory::Mixed => self.action.clone(),
        }
    }
}

fn pill_btn(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    selected: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px(px(11.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if selected {
            rgba(UiConstants::ACCENT_RGBA)
        } else {
            rgba(0xFFFFFF0Eu32)
        })
        .border(px(1.0))
        .border_color(if selected {
            rgb(0x60CDFF)
        } else {
            rgba(0xFFFFFF16u32)
        })
        .hover(|s| {
            if selected {
                s
            } else {
                s.bg(rgba(0xFFFFFF1Au32))
            }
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
            rgb(0xE8E8EC)
        })
        .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
            cx.stop_propagation();
            on_click(ev, win, cx);
        })
        .child(label.into())
}

fn section_card(title: &'static str, content: impl IntoElement) -> Div {
    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(rgba(0xFFFFFF07u32))
        .border(px(1.0))
        .border_color(rgba(0xFFFFFF12u32))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight(600.0))
                .text_color(rgba(0xFFFFFF88u32))
                .child(title),
        )
        .child(content)
}

fn toggle_chip(
    id: impl Into<SharedString>,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active {
            rgba(0x107C1038u32)
        } else {
            rgba(0xFFFFFF0Au32)
        })
        .border(px(1.0))
        .border_color(if active {
            rgba(0x6CCB5F88u32)
        } else {
            rgba(0xFFFFFF16u32)
        })
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .text_size(px(11.5))
        .text_color(if active {
            rgb(0x6CCB5F)
        } else {
            rgb(0xD8D8DE)
        })
        .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
            cx.stop_propagation();
            on_click(ev, win, cx);
        })
        .child(if active { "✓" } else { "○" })
        .child(label)
}

fn studio_input(
    placeholder: &'static str,
    state: &TextInputState,
    view: Entity<crate::app::AppWindow>,
) -> AnyElement {
    render_text_input(
        "ft-text-param",
        state,
        placeholder,
        true,
        false,
        TextInputMode::SingleLine,
        TextInputStyle::dialog(),
        view,
        std::rc::Rc::new(|app| {
            if let Some(crate::ui::components::dialogs::DialogType::FileTools { ref mut state }) =
                app.state.active_dialog
            {
                Some(&mut state.text_param)
            } else {
                None
            }
        }),
        None,
    )
}

impl crate::ui::components::dialogs::DialogsView {
    pub fn build_file_tools_dialog(
        state: &FileToolsDialogState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_bg = view.clone();
        let v_close = view.clone();
        let v_cancel = view.clone();
        let v_run = view.clone();

        // Category-specific tabs
        let tabs: Vec<(StudioTab, &'static str)> = match state.category {
            FileToolCategory::Pdf => {
                let mut t = vec![
                    (StudioTab::Compress, "Compress"),
                    (StudioTab::Convert, "Convert"),
                    (StudioTab::Split, "Split"),
                    (StudioTab::Transform, "Rotate"),
                ];
                if state.paths.len() >= 2 {
                    t.push((StudioTab::Merge, "Merge"));
                }
                t
            }
            FileToolCategory::Image => vec![
                (StudioTab::Compress, "Compress & Format"),
                (StudioTab::Resize, "Resize"),
                (StudioTab::Transform, "Transform"),
            ],
            FileToolCategory::Video | FileToolCategory::Audio => vec![
                (StudioTab::Compress, "Compress & Encode"),
                (StudioTab::Convert, "Format"),
            ],
            FileToolCategory::Archive => vec![(StudioTab::Compress, "Repack & Compress")],
            FileToolCategory::Mixed => Vec::new(),
        };

        let mut tab_bar = div()
            .w_full()
            .p(px(3.0))
            .rounded(px(8.0))
            .bg(rgba(0xFFFFFF0Au32))
            .border(px(1.0))
            .border_color(rgba(0xFFFFFF12u32))
            .flex()
            .flex_row()
            .gap(px(3.0));
        for (tab, label) in tabs {
            let sel = state.studio_tab == tab;
            let v_t = view.clone();
            tab_bar = tab_bar.child(
                div()
                    .id(SharedString::from(format!("ft-tab-{label}")))
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(if sel {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0x00000000u32)
                    })
                    .hover(|s| if sel { s } else { s.bg(rgba(0xFFFFFF10u32)) })
                    .cursor_pointer()
                    .text_center()
                    .text_size(px(11.5))
                    .font_weight(if sel {
                        FontWeight(600.0)
                    } else {
                        FontWeight(400.0)
                    })
                    .text_color(if sel {
                        rgb(0xFFFFFF)
                    } else {
                        rgba(0xFFFFFFB0u32)
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        v_t.update(cx, |this, cx| {
                            this.update_file_tools_dialog(|s| s.studio_tab = tab, cx);
                        });
                    })
                    .child(label),
            );
        }

        let mut body = div().flex().flex_col().gap(px(10.0)).w_full();

        match state.category {
            FileToolCategory::Pdf => match state.studio_tab {
                StudioTab::Compress => {
                    let mut lvl_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for (lvl, label) in [
                        (PdfCompressLevel::Light, "Light (2400px · Q82)"),
                        (PdfCompressLevel::Balanced, "Balanced (1600px · Q68)"),
                        (PdfCompressLevel::Aggressive, "Aggressive (1100px · Q50)"),
                    ] {
                        let v = view.clone();
                        lvl_row = lvl_row.child(pill_btn(
                            format!("ft-pdf-lvl-{label}"),
                            label,
                            state.pdf_level == lvl,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.pdf_level = lvl, cx);
                                });
                            },
                        ));
                    }
                    let mut kb_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for kb in [None, Some(250u32), Some(500), Some(1024), Some(2048)] {
                        let lbl = match kb {
                            None => "Auto".to_string(),
                            Some(k) if k >= 1024 => format!("≤ {} MB", k / 1024),
                            Some(k) => format!("≤ {k} KB"),
                        };
                        let v = view.clone();
                        kb_row = kb_row.child(pill_btn(
                            format!("ft-pdf-kb-{lbl}"),
                            lbl,
                            state.target_kb == kb,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(
                                        |s| {
                                            s.target_kb = kb;
                                            s.text_param.text =
                                                kb.map(|n| n.to_string()).unwrap_or_default();
                                        },
                                        cx,
                                    );
                                });
                            },
                        ));
                    }
                    let v_meta = view.clone();
                    body = body
                        .child(section_card("COMPRESSION PRESET", lvl_row))
                        .child(section_card(
                            "TARGET SIZE CAP (OPTIONAL)",
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(kb_row)
                                .child(studio_input(
                                    "Custom target KB (optional)",
                                    &state.text_param,
                                    view.clone(),
                                )),
                        ))
                        .child(section_card(
                            "OPTIONS",
                            div().flex().flex_row().flex_wrap().gap(px(6.0)).child(
                                toggle_chip(
                                    "ft-pdf-strip-meta",
                                    "Strip metadata (/Info & XMP)",
                                    state.strip_metadata,
                                    move |_, _, cx| {
                                        v_meta.update(cx, |this, cx| {
                                            this.update_file_tools_dialog(
                                                |s| s.strip_metadata = !s.strip_metadata,
                                                cx,
                                            );
                                        });
                                    },
                                ),
                            ),
                        ));
                }
                StudioTab::Convert => {
                    let mut fmt_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for (code, label) in [
                        ("png", "PNG Images"),
                        ("jpg", "JPG Images"),
                        ("txt", "Plain Text (.txt)"),
                        ("md", "Markdown (.md)"),
                        ("html", "HTML (.html)"),
                    ] {
                        let v = view.clone();
                        let c = code.to_string();
                        fmt_row = fmt_row.child(pill_btn(
                            format!("ft-pdf-fmt-{code}"),
                            label,
                            state.pdf_convert_fmt == code,
                            move |_, _, cx| {
                                let cc = c.clone();
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.pdf_convert_fmt = cc, cx);
                                });
                            },
                        ));
                    }
                    body = body.child(section_card("EXPORT FORMAT", fmt_row));
                }
                StudioTab::Split => {
                    body = body.child(section_card(
                        "PAGE RANGE TO EXTRACT",
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(0xFFFFFF99u32))
                                    .child("Use 1-based ranges such as 1-3, 5, 8-10."),
                            )
                            .child(studio_input("e.g. 1-3, 5", &state.text_param, view.clone())),
                    ));
                }
                StudioTab::Transform => {
                    let mut rot_row = div().flex().flex_row().gap(px(6.0));
                    for deg in [90u16, 180, 270] {
                        let v = view.clone();
                        rot_row = rot_row.child(pill_btn(
                            format!("ft-pdf-rot-{deg}"),
                            format!("{deg}° CW"),
                            state.pdf_rotate_degrees == deg,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.pdf_rotate_degrees = deg, cx);
                                });
                            },
                        ));
                    }
                    body = body.child(section_card("ROTATE ALL PAGES", rot_row));
                }
                StudioTab::Merge => {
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
                        let v_dn = view.clone();
                        list = list.child(
                            div()
                                .w_full()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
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
                                        .text_color(rgb(0xF0F0F3))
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
                                                .id(SharedString::from(format!("ft-mup-{idx}")))
                                                .px(px(7.0))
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
                                                            this.update_file_tools_dialog(
                                                                |s| s.paths.swap(idx, idx - 1),
                                                                cx,
                                                            );
                                                        });
                                                    }
                                                })
                                                .child("↑"),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("ft-mdn-{idx}")))
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(rgba(0xFFFFFF12u32))
                                                .opacity(if idx + 1 < len { 1.0 } else { 0.35 })
                                                .cursor_pointer()
                                                .text_size(px(11.0))
                                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    if idx + 1 < len {
                                                        v_dn.update(cx, |this, cx| {
                                                            this.update_file_tools_dialog(
                                                                |s| s.paths.swap(idx, idx + 1),
                                                                cx,
                                                            );
                                                        });
                                                    }
                                                })
                                                .child("↓"),
                                        ),
                                ),
                        );
                    }
                    body = body.child(section_card("MERGE ORDER", list));
                }
                StudioTab::Resize => {}
            },
            FileToolCategory::Image => match state.studio_tab {
                StudioTab::Compress | StudioTab::Convert => {
                    let mut fmt_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    let v_keep = view.clone();
                    fmt_row = fmt_row.child(pill_btn(
                        "ft-img-fmt-keep",
                        "Keep",
                        state.image_format.is_none(),
                        move |_, _, cx| {
                            v_keep.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.image_format = None, cx);
                            });
                        },
                    ));
                    for fmt in [
                        ImageTargetFormat::Jpg,
                        ImageTargetFormat::Png,
                        ImageTargetFormat::Webp,
                        ImageTargetFormat::Bmp,
                        ImageTargetFormat::Ico,
                        ImageTargetFormat::Tiff,
                    ] {
                        let v = view.clone();
                        fmt_row = fmt_row.child(pill_btn(
                            format!("ft-img-fmt-{}", fmt.ext()),
                            fmt.label(),
                            state.image_format == Some(fmt),
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(
                                        |s| s.image_format = Some(fmt),
                                        cx,
                                    );
                                });
                            },
                        ));
                    }

                    let mut q_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for q in [95u8, 85, 72, 55, 40] {
                        let v = view.clone();
                        q_row = q_row.child(pill_btn(
                            format!("ft-img-q-{q}"),
                            format!("Q{q}"),
                            state.image_quality == q && state.target_kb.is_none(),
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(
                                        |s| {
                                            s.image_quality = q;
                                            s.target_kb = None;
                                        },
                                        cx,
                                    );
                                });
                            },
                        ));
                    }

                    let mut kb_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for kb in [None, Some(100u32), Some(250), Some(500), Some(1024)] {
                        let lbl = match kb {
                            None => "Off".to_string(),
                            Some(k) if k >= 1024 => format!("≤ {} MB", k / 1024),
                            Some(k) => format!("≤ {k} KB"),
                        };
                        let v = view.clone();
                        kb_row = kb_row.child(pill_btn(
                            format!("ft-img-kb-{lbl}"),
                            lbl,
                            state.target_kb == kb,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.target_kb = kb, cx);
                                });
                            },
                        ));
                    }

                    let v_exif = view.clone();
                    let v_opt = view.clone();
                    body = body
                        .child(section_card("OUTPUT FORMAT", fmt_row))
                        .child(section_card("JPEG QUALITY", q_row))
                        .child(section_card("TARGET FILE SIZE (AUTO-COMPRESS TO JPG)", kb_row))
                        .child(section_card(
                            "OPTIONS",
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(toggle_chip(
                                    "ft-img-strip-exif",
                                    "Strip EXIF / GPS / XMP",
                                    state.strip_metadata,
                                    move |_, _, cx| {
                                        v_exif.update(cx, |this, cx| {
                                            this.update_file_tools_dialog(
                                                |s| s.strip_metadata = !s.strip_metadata,
                                                cx,
                                            );
                                        });
                                    },
                                ))
                                .child(toggle_chip(
                                    "ft-img-png-opt",
                                    "Best lossless PNG compression",
                                    state.lossless_png_opt,
                                    move |_, _, cx| {
                                        v_opt.update(cx, |this, cx| {
                                            this.update_file_tools_dialog(
                                                |s| s.lossless_png_opt = !s.lossless_png_opt,
                                                cx,
                                            );
                                        });
                                    },
                                )),
                        ));
                }
                StudioTab::Resize => {
                    let mut pct_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for pct in [None, Some(75u32), Some(50), Some(25)] {
                        let lbl = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "Original".to_string());
                        let v = view.clone();
                        pct_row = pct_row.child(pill_btn(
                            format!("ft-img-pct-{lbl}"),
                            lbl,
                            state.resize_percent == pct,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(
                                        |s| {
                                            s.resize_percent = pct;
                                            if pct.is_some() {
                                                s.text_param.text.clear();
                                            }
                                        },
                                        cx,
                                    );
                                });
                            },
                        ));
                    }
                    let mut w_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for w in [1920u32, 1280, 1024, 800] {
                        let v = view.clone();
                        let sel = state.resize_percent.is_none()
                            && state.text_param.text.trim() == w.to_string();
                        w_row = w_row.child(pill_btn(
                            format!("ft-img-w-{w}"),
                            format!("Max {w}px"),
                            sel,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(
                                        |s| {
                                            s.resize_percent = None;
                                            s.text_param.text = w.to_string();
                                        },
                                        cx,
                                    );
                                });
                            },
                        ));
                    }
                    body = body
                        .child(section_card("SCALE BY PERCENT", pct_row))
                        .child(section_card(
                            "OR LIMIT MAX WIDTH (PRESERVES ASPECT)",
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(w_row)
                                .child(studio_input(
                                    "Custom max width px",
                                    &state.text_param,
                                    view.clone(),
                                )),
                        ));
                }
                StudioTab::Transform | StudioTab::Split | StudioTab::Merge => {
                    let mut rot_row = div().flex().flex_row().gap(px(6.0));
                    for deg in [0u16, 90, 180, 270] {
                        let v = view.clone();
                        rot_row = rot_row.child(pill_btn(
                            format!("ft-img-rot-{deg}"),
                            if deg == 0 {
                                "0°".to_string()
                            } else {
                                format!("{deg}° CW")
                            },
                            state.rotate_degrees == deg,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.rotate_degrees = deg, cx);
                                });
                            },
                        ));
                    }
                    let v_fh = view.clone();
                    let v_fv = view.clone();
                    body = body
                        .child(section_card("ROTATE", rot_row))
                        .child(section_card(
                            "FLIP",
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(toggle_chip(
                                    "ft-img-fliph",
                                    "Flip Horizontal",
                                    state.flip_h,
                                    move |_, _, cx| {
                                        v_fh.update(cx, |this, cx| {
                                            this.update_file_tools_dialog(
                                                |s| s.flip_h = !s.flip_h,
                                                cx,
                                            );
                                        });
                                    },
                                ))
                                .child(toggle_chip(
                                    "ft-img-flipv",
                                    "Flip Vertical",
                                    state.flip_v,
                                    move |_, _, cx| {
                                        v_fv.update(cx, |this, cx| {
                                            this.update_file_tools_dialog(
                                                |s| s.flip_v = !s.flip_v,
                                                cx,
                                            );
                                        });
                                    },
                                )),
                        ));
                }
            },
            FileToolCategory::Video | FileToolCategory::Audio => {
                let mut fmt_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                let fmts = if state.category == FileToolCategory::Audio {
                    vec!["mp3", "flac", "wav", "m4a", "ogg"]
                } else {
                    vec!["mp4", "mkv", "webm", "mov", "gif", "mp3", "wav"]
                };
                for fmt in fmts {
                    let v = view.clone();
                    let f = fmt.to_string();
                    fmt_row = fmt_row.child(pill_btn(
                        format!("ft-media-fmt-{fmt}"),
                        fmt.to_uppercase(),
                        state.media_format == fmt,
                        move |_, _, cx| {
                            let ff = f.clone();
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.media_format = ff, cx);
                            });
                        },
                    ));
                }
                body = body.child(section_card("OUTPUT FORMAT", fmt_row));

                if state.media_format == "gif" {
                    let mut fps_row = div().flex().flex_row().gap(px(6.0));
                    for fps in [10u32, 12, 15, 24] {
                        let v = view.clone();
                        fps_row = fps_row.child(pill_btn(
                            format!("ft-gif-fps-{fps}"),
                            format!("{fps} FPS"),
                            state.gif_fps == fps,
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
                        w_row = w_row.child(pill_btn(
                            format!("ft-gif-w-{w}"),
                            format!("{w}px"),
                            state.gif_width == w,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.gif_width = w, cx);
                                });
                            },
                        ));
                    }
                    body = body
                        .child(section_card("GIF FRAME RATE", fps_row))
                        .child(section_card("GIF WIDTH", w_row));
                } else {
                    let mut crf_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for (crf, lbl) in [
                        (18u8, "High (CRF 18)"),
                        (24, "Balanced (CRF 24)"),
                        (30, "Small (CRF 30)"),
                        (36, "Tiny (CRF 36)"),
                    ] {
                        let v = view.clone();
                        crf_row = crf_row.child(pill_btn(
                            format!("ft-crf-{crf}"),
                            lbl,
                            state.media_crf == crf,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.media_crf = crf, cx);
                                });
                            },
                        ));
                    }
                    let mut res_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
                    for mh in [None, Some(1080u32), Some(720), Some(480)] {
                        let lbl = mh.map(|h| format!("≤ {h}p")).unwrap_or_else(|| "Original".to_string());
                        let v = view.clone();
                        res_row = res_row.child(pill_btn(
                            format!("ft-res-{lbl}"),
                            lbl,
                            state.media_max_height == mh,
                            move |_, _, cx| {
                                v.update(cx, |this, cx| {
                                    this.update_file_tools_dialog(|s| s.media_max_height = mh, cx);
                                });
                            },
                        ));
                    }
                    let v_mute = view.clone();
                    body = body
                        .child(section_card("VIDEO QUALITY (FFMPEG)", crf_row))
                        .child(section_card("MAX RESOLUTION", res_row))
                        .child(section_card(
                            "AUDIO",
                            toggle_chip(
                                "ft-media-mute",
                                "Strip audio track (-an)",
                                state.media_strip_audio,
                                move |_, _, cx| {
                                    v_mute.update(cx, |this, cx| {
                                        this.update_file_tools_dialog(
                                            |s| s.media_strip_audio = !s.media_strip_audio,
                                            cx,
                                        );
                                    });
                                },
                            ),
                        ));
                }
            }
            FileToolCategory::Archive => {
                let mut fmt_row = div().flex().flex_row().gap(px(6.0));
                for fmt in ["zip", "tar.gz", "tar.zst"] {
                    let v = view.clone();
                    let f = fmt.to_string();
                    fmt_row = fmt_row.child(pill_btn(
                        format!("ft-arc-{fmt}"),
                        fmt.to_uppercase(),
                        state.archive_format == fmt,
                        move |_, _, cx| {
                            let ff = f.clone();
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.archive_format = ff, cx);
                            });
                        },
                    ));
                }
                let mut lvl_row = div().flex().flex_row().gap(px(6.0));
                for (lvl, lbl) in [
                    (ArchiveCompressLevel::Fast, "Fast"),
                    (ArchiveCompressLevel::Balanced, "Balanced"),
                    (ArchiveCompressLevel::Maximum, "Maximum"),
                ] {
                    let v = view.clone();
                    lvl_row = lvl_row.child(pill_btn(
                        format!("ft-arc-lvl-{lbl}"),
                        lbl,
                        state.archive_level == lvl,
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.update_file_tools_dialog(|s| s.archive_level = lvl, cx);
                            });
                        },
                    ));
                }
                body = body
                    .child(section_card("ARCHIVE FORMAT", fmt_row))
                    .child(section_card("COMPRESSION LEVEL", lvl_row));
            }
            FileToolCategory::Mixed => {}
        }

        let paths_run = state.paths.clone();
        let action_run = state.resolved_action();
        let count_lbl = if state.paths.len() == 1 {
            "1 file".to_string()
        } else {
            format!("{} files", state.paths.len())
        };

        div()
            .w_full()
            .h_full()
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
                    .w(px(560.0))
                    .rounded(px(14.0))
                    .bg(rgba(0x16161AF5u32))
                    .border(px(1.0))
                    .border_color(rgba(0xFFFFFF18u32))
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // Header
                    .child(
                        div()
                            .w_full()
                            .px(px(18.0))
                            .py(px(14.0))
                            .border_b(px(1.0))
                            .border_color(rgba(0xFFFFFF12u32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .w(px(30.0))
                                            .h(px(30.0))
                                            .rounded(px(7.0))
                                            .bg(rgba(0x60CDFF1Fu32))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_size(px(14.0))
                                            .text_color(rgb(0x60CDFF))
                                            .child(state.icon()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgb(0xF3F3F5))
                                            .child(state.title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(10.0))
                                            .bg(rgba(0xFFFFFF10u32))
                                            .text_size(px(11.0))
                                            .text_color(rgba(0xFFFFFF99u32))
                                            .child(format!(
                                                "{count_lbl} · {}",
                                                format_size(state.total_input_bytes)
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("ft-close")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xE8112355u32)))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(11.0))
                                    .text_color(rgb(0xF0F0F3))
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
                    // Body
                    .child(
                        div()
                            .w_full()
                            .p(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(tab_bar)
                            .child(body),
                    )
                    // Footer
                    .child(
                        div()
                            .w_full()
                            .px(px(18.0))
                            .py(px(12.0))
                            .border_t(px(1.0))
                            .border_color(rgba(0xFFFFFF12u32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(0xFFFFFF80u32))
                                    .child("Runs locally · Non-destructive (creates new file)"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("ft-cancel")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(6.0))
                                            .bg(rgba(0xFFFFFF12u32))
                                            .hover(|s| s.bg(rgba(0xFFFFFF1Eu32)))
                                            .border(px(1.0))
                                            .border_color(rgba(0xFFFFFF18u32))
                                            .cursor_pointer()
                                            .text_size(px(12.0))
                                            .text_color(rgb(0xF0F0F3))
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
                                            .hover(|s| s.bg(rgb(0x1084E0)))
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
                                            .child("Apply & Save"),
                                    ),
                            ),
                    ),
            )
    }
}
