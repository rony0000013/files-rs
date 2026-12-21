//! Filee-style Local File Converter & "Online Tools" Engine.
//!
//! Offline, private, cross-platform batch tools for:
//! - **Images:** Convert (`PNG`/`JPG`/`WebP`/`BMP`/`ICO`/`TIFF`), Resize, Target-Size KB compress,
//!   Optimize PNG (lossless best compression), Sanitize Copy (strip EXIF/GPS/XMP), Rotate/Flip, Images → PDF.
//! - **PDFs:** Merge (reorderable), Split / Extract page range, Rotate, PDF → PNG pages.
//! - **Video / Audio (optional FFmpeg):** Convert format, Extract Audio, Video → GIF, Compress Video.
//! - **Archives:** Repack / convert (`ZIP` ↔ `TAR.GZ` ↔ `TAR.ZST` ↔ `7Z`).

use anyhow::{anyhow, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Cached runtime trigger mode (0 = "both", 1 = "radial", 2 = "context") for lock-free render reads.
static TRIGGER_MODE: AtomicU8 = AtomicU8::new(0);

pub fn set_trigger_mode(mode: &str) {
    let val = match mode {
        "radial" => 1,
        "context" => 2,
        _ => 0,
    };
    TRIGGER_MODE.store(val, Ordering::Relaxed);
}

pub fn context_submenu_enabled() -> bool {
    matches!(TRIGGER_MODE.load(Ordering::Relaxed), 0 | 2)
}

pub fn radial_dial_enabled() -> bool {
    matches!(TRIGGER_MODE.load(Ordering::Relaxed), 0 | 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageTargetFormat {
    Png,
    Jpg,
    Webp,
    Bmp,
    Ico,
    Tiff,
}

impl ImageTargetFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Ico => "ico",
            Self::Tiff => "tiff",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpg => "JPG",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
            Self::Ico => "ICO",
            Self::Tiff => "TIFF",
        }
    }

    fn to_image_format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpg => ImageFormat::Jpeg,
            Self::Webp => ImageFormat::WebP,
            Self::Bmp => ImageFormat::Bmp,
            Self::Ico => ImageFormat::Ico,
            Self::Tiff => ImageFormat::Tiff,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCompressLevel {
    Light,
    Balanced,
    Aggressive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveCompressLevel {
    Fast,
    Balanced,
    Maximum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileToolAction {
    // Images
    ConvertImage { format: ImageTargetFormat },
    ResizeImage {
        width: Option<u32>,
        height: Option<u32>,
        percent: Option<u32>,
    },
    CompressImageTargetKb { target_kb: u32 },
    OptimizePng,
    SanitizeImageCopy,
    RotateImage { degrees: u16 },
    FlipImage { horizontal: bool },
    ImagesToPdf,
    ImagePipeline {
        target_format: Option<ImageTargetFormat>,
        quality: u8,
        target_kb: Option<u32>,
        resize_percent: Option<u32>,
        max_width: Option<u32>,
        rotate_degrees: u16,
        flip_h: bool,
        flip_v: bool,
        strip_metadata: bool,
        lossless_png_opt: bool,
    },
    // PDF
    PdfMerge,
    PdfSplit { range: String },
    PdfRotate { degrees: u16 },
    PdfCompress {
        level: PdfCompressLevel,
        strip_metadata: bool,
        target_kb: Option<u32>,
    },
    PdfToPng,
    PdfToJpg,
    PdfToText,
    PdfToMarkdown,
    PdfToHtml,
    // Video / Audio (FFmpeg)
    ConvertMedia { target_ext: String },
    ExtractAudio { format: String },
    VideoToGif { fps: u32, width: u32 },
    CompressVideo { crf: u8 },
    MediaPipeline {
        target_ext: String,
        crf: u8,
        max_height: Option<u32>,
        audio_bitrate_kbps: u32,
        strip_audio: bool,
        gif_fps: u32,
        gif_width: u32,
    },
    // Archives
    RepackArchive { target_format: String },
    ArchivePipeline {
        target_format: String,
        level: ArchiveCompressLevel,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolMenuEntry {
    pub label: String,
    pub short_label: String,
    pub icon: &'static str,
    pub action: FileToolAction,
    pub needs_dialog: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RadialNode {
    Action(ToolMenuEntry),
    Submenu {
        label: String,
        short_label: String,
        icon: &'static str,
        children: Vec<ToolMenuEntry>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileToolCategory {
    Image,
    Pdf,
    Video,
    Audio,
    Archive,
    Mixed,
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "gif"
            | "ico"
            | "tiff"
            | "tif"
            | "tga"
            | "pnm"
            | "pbm"
            | "pgm"
            | "ppm"
    )
}

pub fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "flv" | "ogv"
    )
}

pub fn is_audio_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aiff"
    )
}

pub fn is_archive_ext(ext: &str) -> bool {
    matches!(
        ext,
        "zip" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "rar"
    )
}

fn lower_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn classify_paths(paths: &[PathBuf]) -> Option<FileToolCategory> {
    if paths.is_empty() {
        return None;
    }
    let mut has_img = false;
    let mut has_pdf = false;
    let mut has_vid = false;
    let mut has_aud = false;
    let mut has_arc = false;

    for p in paths {
        if p.is_dir() {
            return None;
        }
        let ext = lower_ext(p);
        if is_image_ext(&ext) {
            has_img = true;
        } else if ext == "pdf" {
            has_pdf = true;
        } else if is_video_ext(&ext) {
            has_vid = true;
        } else if is_audio_ext(&ext) {
            has_aud = true;
        } else if is_archive_ext(&ext) {
            has_arc = true;
        }
    }

    let kinds = [has_img, has_pdf, has_vid, has_aud, has_arc]
        .iter()
        .filter(|&&b| b)
        .count();
    if kinds == 0 {
        return None;
    }
    if kinds > 1 {
        return Some(FileToolCategory::Mixed);
    }
    if has_img {
        Some(FileToolCategory::Image)
    } else if has_pdf {
        Some(FileToolCategory::Pdf)
    } else if has_vid {
        Some(FileToolCategory::Video)
    } else if has_aud {
        Some(FileToolCategory::Audio)
    } else {
        Some(FileToolCategory::Archive)
    }
}

/// Return all context-aware local tools compatible with `paths`.
pub fn compatible_actions_for_paths(paths: &[PathBuf]) -> Vec<ToolMenuEntry> {
    let Some(cat) = classify_paths(paths) else {
        return Vec::new();
    };
    let single_ext = if paths.len() == 1 {
        lower_ext(&paths[0])
    } else {
        String::new()
    };
    let mut out = Vec::new();

    match cat {
        FileToolCategory::Image => {
            out.push(ToolMenuEntry {
                label: "Compress & Edit Studio…".to_string(),
                short_label: "Studio".to_string(),
                icon: "\u{E90F}",
                action: FileToolAction::ImagePipeline {
                    target_format: None,
                    quality: 82,
                    target_kb: None,
                    resize_percent: None,
                    max_width: None,
                    rotate_degrees: 0,
                    flip_h: false,
                    flip_v: false,
                    strip_metadata: true,
                    lossless_png_opt: false,
                },
                needs_dialog: true,
            });
            for fmt in [
                ImageTargetFormat::Png,
                ImageTargetFormat::Jpg,
                ImageTargetFormat::Webp,
                ImageTargetFormat::Bmp,
                ImageTargetFormat::Ico,
                ImageTargetFormat::Tiff,
            ] {
                if paths.len() == 1
                    && (single_ext == fmt.ext()
                        || (single_ext == "jpeg" && fmt == ImageTargetFormat::Jpg))
                {
                    continue;
                }
                out.push(ToolMenuEntry {
                    label: format!("Convert to {}", fmt.label()),
                    short_label: format!("→ {}", fmt.label()),
                    icon: "\u{E8AB}",
                    action: FileToolAction::ConvertImage { format: fmt },
                    needs_dialog: false,
                });
            }
            out.push(ToolMenuEntry {
                label: "Resize Image…".to_string(),
                short_label: "Resize".to_string(),
                icon: "\u{E7A8}",
                action: FileToolAction::ResizeImage {
                    width: None,
                    height: None,
                    percent: Some(50),
                },
                needs_dialog: true,
            });
            out.push(ToolMenuEntry {
                label: "Compress to Target Size…".to_string(),
                short_label: "Compress".to_string(),
                icon: "\u{E74E}",
                action: FileToolAction::CompressImageTargetKb { target_kb: 500 },
                needs_dialog: true,
            });
            if paths.iter().any(|p| lower_ext(p) == "png") {
                out.push(ToolMenuEntry {
                    label: "Optimize PNG (Lossless)".to_string(),
                    short_label: "Optimize".to_string(),
                    icon: "\u{E945}",
                    action: FileToolAction::OptimizePng,
                    needs_dialog: false,
                });
            }
            out.push(ToolMenuEntry {
                label: "Sanitize Copy (Strip EXIF)".to_string(),
                short_label: "Strip EXIF".to_string(),
                icon: "\u{E72E}",
                action: FileToolAction::SanitizeImageCopy,
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Rotate 90° Right".to_string(),
                short_label: "Rotate 90°".to_string(),
                icon: "\u{E7AD}",
                action: FileToolAction::RotateImage { degrees: 90 },
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Flip Horizontal".to_string(),
                short_label: "Flip H".to_string(),
                icon: "\u{E8AB}",
                action: FileToolAction::FlipImage { horizontal: true },
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Convert to PDF".to_string(),
                short_label: "→ PDF".to_string(),
                icon: "\u{EA90}",
                action: FileToolAction::ImagesToPdf,
                needs_dialog: false,
            });
        }
        FileToolCategory::Pdf => {
            out.push(ToolMenuEntry {
                label: "Compress / Reduce Size…".to_string(),
                short_label: "Compress".to_string(),
                icon: "\u{E74E}",
                action: FileToolAction::PdfCompress {
                    level: PdfCompressLevel::Balanced,
                    strip_metadata: true,
                    target_kb: None,
                },
                needs_dialog: true,
            });
            if paths.len() >= 2 {
                out.push(ToolMenuEntry {
                    label: "Merge PDFs…".to_string(),
                    short_label: "Merge".to_string(),
                    icon: "\u{EA90}",
                    action: FileToolAction::PdfMerge,
                    needs_dialog: true,
                });
            }
            out.push(ToolMenuEntry {
                label: "Split / Extract Pages…".to_string(),
                short_label: "Split".to_string(),
                icon: "\u{E8C6}",
                action: FileToolAction::PdfSplit {
                    range: "1".to_string(),
                },
                needs_dialog: true,
            });
            out.push(ToolMenuEntry {
                label: "Rotate Pages 90°".to_string(),
                short_label: "Rotate 90°".to_string(),
                icon: "\u{E7AD}",
                action: FileToolAction::PdfRotate { degrees: 90 },
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Export Pages to PNG".to_string(),
                short_label: "→ PNG".to_string(),
                icon: "\u{EB9F}",
                action: FileToolAction::PdfToPng,
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Export Pages to JPG".to_string(),
                short_label: "→ JPG".to_string(),
                icon: "\u{EB9F}",
                action: FileToolAction::PdfToJpg,
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Convert to Text (.txt)".to_string(),
                short_label: "→ TXT".to_string(),
                icon: "\u{E8A5}",
                action: FileToolAction::PdfToText,
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Convert to Markdown (.md)".to_string(),
                short_label: "→ MD".to_string(),
                icon: "\u{E8A5}",
                action: FileToolAction::PdfToMarkdown,
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Convert to HTML".to_string(),
                short_label: "→ HTML".to_string(),
                icon: "\u{E943}",
                action: FileToolAction::PdfToHtml,
                needs_dialog: false,
            });
        }
        FileToolCategory::Video => {
            for ext in ["mp4", "mkv", "webm"] {
                if paths.len() == 1 && single_ext == ext {
                    continue;
                }
                out.push(ToolMenuEntry {
                    label: format!("Convert to {}", ext.to_uppercase()),
                    short_label: format!("→ {}", ext.to_uppercase()),
                    icon: "\u{E714}",
                    action: FileToolAction::ConvertMedia {
                        target_ext: ext.to_string(),
                    },
                    needs_dialog: false,
                });
            }
            out.push(ToolMenuEntry {
                label: "Extract Audio (MP3)".to_string(),
                short_label: "→ MP3".to_string(),
                icon: "\u{E8D6}",
                action: FileToolAction::ExtractAudio {
                    format: "mp3".to_string(),
                },
                needs_dialog: false,
            });
            out.push(ToolMenuEntry {
                label: "Convert to GIF…".to_string(),
                short_label: "→ GIF".to_string(),
                icon: "\u{F4A9}",
                action: FileToolAction::VideoToGif { fps: 12, width: 480 },
                needs_dialog: true,
            });
            out.push(ToolMenuEntry {
                label: "Compress Video (H.264)".to_string(),
                short_label: "Compress".to_string(),
                icon: "\u{E74E}",
                action: FileToolAction::CompressVideo { crf: 26 },
                needs_dialog: false,
            });
        }
        FileToolCategory::Audio => {
            for ext in ["mp3", "flac", "wav", "m4a", "ogg"] {
                if paths.len() == 1 && single_ext == ext {
                    continue;
                }
                out.push(ToolMenuEntry {
                    label: format!("Convert to {}", ext.to_uppercase()),
                    short_label: format!("→ {}", ext.to_uppercase()),
                    icon: "\u{E8D6}",
                    action: FileToolAction::ConvertMedia {
                        target_ext: ext.to_string(),
                    },
                    needs_dialog: false,
                });
            }
        }
        FileToolCategory::Archive => {
            out.push(ToolMenuEntry {
                label: "Repack Archive…".to_string(),
                short_label: "Repack".to_string(),
                icon: "\u{F012}",
                action: FileToolAction::RepackArchive {
                    target_format: "zip".to_string(),
                },
                needs_dialog: true,
            });
            for fmt in ["zip", "tar.gz", "tar.zst"] {
                out.push(ToolMenuEntry {
                    label: format!("Convert to {}", fmt.to_uppercase()),
                    short_label: format!("→ {}", fmt.to_uppercase()),
                    icon: "\u{F012}",
                    action: FileToolAction::RepackArchive {
                        target_format: fmt.to_string(),
                    },
                    needs_dialog: false,
                });
            }
        }
        FileToolCategory::Mixed => {
            // If all items are images + pdfs we don't mix blindly, just return empty or safe subset.
        }
    }

    out
}

/// Top up-to-8 actions for the cursor-centered Filee Radial "Donut" Dial.
pub fn radial_actions_for_paths(paths: &[PathBuf]) -> Vec<ToolMenuEntry> {
    compatible_actions_for_paths(paths).into_iter().take(8).collect()
}

/// True Filee-style 2-level hierarchical radial menu:
/// clicking a `Submenu` node (e.g. `Convert ›`, `Rotate ›`, `Transform ›`) opens its format ring.
pub fn radial_menu_for_paths(paths: &[PathBuf]) -> Vec<RadialNode> {
    let Some(cat) = classify_paths(paths) else {
        return Vec::new();
    };
    let single_ext = if paths.len() == 1 {
        lower_ext(&paths[0])
    } else {
        String::new()
    };

    match cat {
        FileToolCategory::Pdf => {
            let mut nodes = vec![
                RadialNode::Submenu {
                    label: "Convert PDF".to_string(),
                    short_label: "Convert".to_string(),
                    icon: "\u{E8AB}",
                    children: vec![
                        ToolMenuEntry {
                            label: "PDF → PNG Images".to_string(),
                            short_label: "PNG".to_string(),
                            icon: "\u{EB9F}",
                            action: FileToolAction::PdfToPng,
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "PDF → JPG Images".to_string(),
                            short_label: "JPG".to_string(),
                            icon: "\u{EB9F}",
                            action: FileToolAction::PdfToJpg,
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "PDF → Plain Text".to_string(),
                            short_label: "TXT".to_string(),
                            icon: "\u{E8A5}",
                            action: FileToolAction::PdfToText,
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "PDF → Markdown".to_string(),
                            short_label: "MD".to_string(),
                            icon: "\u{E8A5}",
                            action: FileToolAction::PdfToMarkdown,
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "PDF → HTML".to_string(),
                            short_label: "HTML".to_string(),
                            icon: "\u{E943}",
                            action: FileToolAction::PdfToHtml,
                            needs_dialog: false,
                        },
                    ],
                },
                RadialNode::Action(ToolMenuEntry {
                    label: "Compress / Reduce Size…".to_string(),
                    short_label: "Compress".to_string(),
                    icon: "\u{E74E}",
                    action: FileToolAction::PdfCompress {
                        level: PdfCompressLevel::Balanced,
                        strip_metadata: true,
                        target_kb: None,
                    },
                    needs_dialog: true,
                }),
                RadialNode::Action(ToolMenuEntry {
                    label: "Split / Extract Pages…".to_string(),
                    short_label: "Split".to_string(),
                    icon: "\u{E8C6}",
                    action: FileToolAction::PdfSplit {
                        range: "1".to_string(),
                    },
                    needs_dialog: true,
                }),
                RadialNode::Submenu {
                    label: "Rotate Pages".to_string(),
                    short_label: "Rotate".to_string(),
                    icon: "\u{E7AD}",
                    children: vec![
                        ToolMenuEntry {
                            label: "Rotate 90° CW".to_string(),
                            short_label: "90° CW".to_string(),
                            icon: "\u{E7AD}",
                            action: FileToolAction::PdfRotate { degrees: 90 },
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "Rotate 180°".to_string(),
                            short_label: "180°".to_string(),
                            icon: "\u{E7AD}",
                            action: FileToolAction::PdfRotate { degrees: 180 },
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "Rotate 270° CW".to_string(),
                            short_label: "270° CW".to_string(),
                            icon: "\u{E7AD}",
                            action: FileToolAction::PdfRotate { degrees: 270 },
                            needs_dialog: false,
                        },
                    ],
                },
            ];
            if paths.len() >= 2 {
                nodes.push(RadialNode::Action(ToolMenuEntry {
                    label: "Merge PDFs…".to_string(),
                    short_label: "Merge".to_string(),
                    icon: "\u{EA90}",
                    action: FileToolAction::PdfMerge,
                    needs_dialog: true,
                }));
            }
            nodes
        }
        FileToolCategory::Image => {
            let mut convert_children: Vec<ToolMenuEntry> = [
                ImageTargetFormat::Png,
                ImageTargetFormat::Jpg,
                ImageTargetFormat::Webp,
                ImageTargetFormat::Bmp,
                ImageTargetFormat::Ico,
                ImageTargetFormat::Tiff,
            ]
            .into_iter()
            .filter(|fmt| {
                !(paths.len() == 1
                    && (single_ext == fmt.ext()
                        || (single_ext == "jpeg" && *fmt == ImageTargetFormat::Jpg)))
            })
            .map(|fmt| ToolMenuEntry {
                label: format!("Convert to {}", fmt.label()),
                short_label: fmt.label().to_string(),
                icon: "\u{EB9F}",
                action: FileToolAction::ConvertImage { format: fmt },
                needs_dialog: false,
            })
            .collect();
            convert_children.push(ToolMenuEntry {
                label: "Convert to PDF".to_string(),
                short_label: "PDF".to_string(),
                icon: "\u{EA90}",
                action: FileToolAction::ImagesToPdf,
                needs_dialog: false,
            });
            let mut nodes = vec![
                RadialNode::Submenu {
                    label: "Convert Image".to_string(),
                    short_label: "Convert".to_string(),
                    icon: "\u{E8AB}",
                    children: convert_children,
                },
                RadialNode::Action(ToolMenuEntry {
                    label: "Resize Image…".to_string(),
                    short_label: "Resize".to_string(),
                    icon: "\u{E7A8}",
                    action: FileToolAction::ResizeImage {
                        width: None,
                        height: None,
                        percent: Some(50),
                    },
                    needs_dialog: true,
                }),
                RadialNode::Action(ToolMenuEntry {
                    label: "Compress to Target KB…".to_string(),
                    short_label: "Compress".to_string(),
                    icon: "\u{E74E}",
                    action: FileToolAction::CompressImageTargetKb { target_kb: 500 },
                    needs_dialog: true,
                }),
                RadialNode::Submenu {
                    label: "Transform Image".to_string(),
                    short_label: "Transform".to_string(),
                    icon: "\u{E7AD}",
                    children: vec![
                        ToolMenuEntry {
                            label: "Rotate 90° Right".to_string(),
                            short_label: "Rot 90°".to_string(),
                            icon: "\u{E7AD}",
                            action: FileToolAction::RotateImage { degrees: 90 },
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "Rotate 180°".to_string(),
                            short_label: "Rot 180°".to_string(),
                            icon: "\u{E7AD}",
                            action: FileToolAction::RotateImage { degrees: 180 },
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "Flip Horizontal".to_string(),
                            short_label: "Flip H".to_string(),
                            icon: "\u{E8AB}",
                            action: FileToolAction::FlipImage { horizontal: true },
                            needs_dialog: false,
                        },
                        ToolMenuEntry {
                            label: "Flip Vertical".to_string(),
                            short_label: "Flip V".to_string(),
                            icon: "\u{E8AB}",
                            action: FileToolAction::FlipImage { horizontal: false },
                            needs_dialog: false,
                        },
                    ],
                },
                RadialNode::Action(ToolMenuEntry {
                    label: "Sanitize Copy (Strip EXIF)".to_string(),
                    short_label: "Strip EXIF".to_string(),
                    icon: "\u{E72E}",
                    action: FileToolAction::SanitizeImageCopy,
                    needs_dialog: false,
                }),
            ];
            if paths.iter().any(|p| lower_ext(p) == "png") {
                nodes.push(RadialNode::Action(ToolMenuEntry {
                    label: "Optimize PNG (Lossless)".to_string(),
                    short_label: "Optimize".to_string(),
                    icon: "\u{E945}",
                    action: FileToolAction::OptimizePng,
                    needs_dialog: false,
                }));
            }
            nodes
        }
        FileToolCategory::Video => vec![
            RadialNode::Submenu {
                label: "Convert Video".to_string(),
                short_label: "Convert".to_string(),
                icon: "\u{E714}",
                children: vec![
                    ToolMenuEntry {
                        label: "Convert to MP4".to_string(),
                        short_label: "MP4".to_string(),
                        icon: "\u{E714}",
                        action: FileToolAction::ConvertMedia {
                            target_ext: "mp4".to_string(),
                        },
                        needs_dialog: false,
                    },
                    ToolMenuEntry {
                        label: "Convert to MKV".to_string(),
                        short_label: "MKV".to_string(),
                        icon: "\u{E714}",
                        action: FileToolAction::ConvertMedia {
                            target_ext: "mkv".to_string(),
                        },
                        needs_dialog: false,
                    },
                    ToolMenuEntry {
                        label: "Convert to WebM".to_string(),
                        short_label: "WebM".to_string(),
                        icon: "\u{E714}",
                        action: FileToolAction::ConvertMedia {
                            target_ext: "webm".to_string(),
                        },
                        needs_dialog: false,
                    },
                    ToolMenuEntry {
                        label: "Convert to MOV".to_string(),
                        short_label: "MOV".to_string(),
                        icon: "\u{E714}",
                        action: FileToolAction::ConvertMedia {
                            target_ext: "mov".to_string(),
                        },
                        needs_dialog: false,
                    },
                    ToolMenuEntry {
                        label: "Convert to GIF…".to_string(),
                        short_label: "GIF".to_string(),
                        icon: "\u{F4A9}",
                        action: FileToolAction::VideoToGif { fps: 12, width: 480 },
                        needs_dialog: true,
                    },
                ],
            },
            RadialNode::Submenu {
                label: "Extract Audio".to_string(),
                short_label: "Audio".to_string(),
                icon: "\u{E8D6}",
                children: ["mp3", "wav", "flac"]
                    .into_iter()
                    .map(|ext| ToolMenuEntry {
                        label: format!("Extract {}", ext.to_uppercase()),
                        short_label: ext.to_uppercase(),
                        icon: "\u{E8D6}",
                        action: FileToolAction::ExtractAudio {
                            format: ext.to_string(),
                        },
                        needs_dialog: false,
                    })
                    .collect(),
            },
            RadialNode::Action(ToolMenuEntry {
                label: "Compress Video (H.264)".to_string(),
                short_label: "Compress".to_string(),
                icon: "\u{E74E}",
                action: FileToolAction::CompressVideo { crf: 26 },
                needs_dialog: false,
            }),
        ],
        FileToolCategory::Audio => vec![RadialNode::Submenu {
            label: "Convert Audio".to_string(),
            short_label: "Convert".to_string(),
            icon: "\u{E8D6}",
            children: ["mp3", "flac", "wav", "m4a", "ogg"]
                .into_iter()
                .filter(|ext| !(paths.len() == 1 && single_ext == *ext))
                .map(|ext| ToolMenuEntry {
                    label: format!("Convert to {}", ext.to_uppercase()),
                    short_label: ext.to_uppercase(),
                    icon: "\u{E8D6}",
                    action: FileToolAction::ConvertMedia {
                        target_ext: ext.to_string(),
                    },
                    needs_dialog: false,
                })
                .collect(),
        }],
        FileToolCategory::Archive => vec![
            RadialNode::Submenu {
                label: "Convert Archive".to_string(),
                short_label: "Convert".to_string(),
                icon: "\u{F012}",
                children: ["zip", "tar.gz", "tar.zst"]
                    .into_iter()
                    .map(|fmt| ToolMenuEntry {
                        label: format!("Convert to {}", fmt.to_uppercase()),
                        short_label: fmt.to_uppercase(),
                        icon: "\u{F012}",
                        action: FileToolAction::RepackArchive {
                            target_format: fmt.to_string(),
                        },
                        needs_dialog: false,
                    })
                    .collect(),
            },
            RadialNode::Action(ToolMenuEntry {
                label: "Repack Archive…".to_string(),
                short_label: "Repack".to_string(),
                icon: "\u{F012}",
                action: FileToolAction::RepackArchive {
                    target_format: "zip".to_string(),
                },
                needs_dialog: true,
            }),
        ],
        FileToolCategory::Mixed => Vec::new(),
    }
}

/// Return a non-clobbering output path inside `dir` (appends `_1`, `_2`, ... if needed).
pub fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean_ext = ext.trim_start_matches('.');
    let first = dir.join(format!("{stem}.{clean_ext}"));
    if !first.exists() {
        return first;
    }
    for n in 1..10_000u32 {
        let candidate = dir.join(format!("{stem}_{n}.{clean_ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}_{}.{clean_ext}", uuid::Uuid::new_v4()))
}

/// Parse a 1-based page range spec like `"1-3, 5, 8-10"` into sorted unique page numbers.
pub fn parse_page_range(spec: &str, max_pages: u32) -> Result<Vec<u32>> {
    if max_pages == 0 {
        anyhow::bail!("Document has no pages");
    }
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((a, b)) = trimmed.split_once('-') {
            let start: u32 = a
                .trim()
                .parse()
                .with_context(|| format!("Invalid page number: '{a}'"))?;
            let end: u32 = b
                .trim()
                .parse()
                .with_context(|| format!("Invalid page number: '{b}'"))?;
            if start == 0 || end == 0 || start > end || end > max_pages {
                anyhow::bail!("Page range '{trimmed}' out of bounds (1..={max_pages})");
            }
            for p in start..=end {
                if !pages.contains(&p) {
                    pages.push(p);
                }
            }
        } else {
            let p: u32 = trimmed
                .parse()
                .with_context(|| format!("Invalid page number: '{trimmed}'"))?;
            if p == 0 || p > max_pages {
                anyhow::bail!("Page {p} out of bounds (1..={max_pages})");
            }
            if !pages.contains(&p) {
                pages.push(p);
            }
        }
    }
    if pages.is_empty() {
        anyhow::bail!("No valid pages specified");
    }
    Ok(pages)
}

/// Execute any `FileToolAction` on `paths` synchronously (call from a background thread).
pub fn execute_tool_action(paths: &[PathBuf], action: &FileToolAction) -> Result<Vec<PathBuf>> {
    if paths.is_empty() {
        anyhow::bail!("No files selected");
    }
    match action {
        FileToolAction::ConvertImage { format } => {
            let mut outputs = Vec::new();
            for src in paths {
                let img = image::open(src)
                    .with_context(|| format!("Failed to open image: {}", src.display()))?;
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image");
                let out = unique_output_path(dir, stem, format.ext());
                save_image_format(&img, &out, *format)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ResizeImage {
            width,
            height,
            percent,
        } => {
            let mut outputs = Vec::new();
            for src in paths {
                let img = image::open(src)?;
                let (ow, oh) = (img.width().max(1), img.height().max(1));
                let (nw, nh) = if let Some(pct) = percent {
                    let s = (*pct as f32 / 100.0).clamp(0.05, 4.0);
                    (((ow as f32 * s).round() as u32).max(1), ((oh as f32 * s).round() as u32).max(1))
                } else {
                    match (*width, *height) {
                        (Some(w), Some(h)) => (w.max(1), h.max(1)),
                        (Some(w), None) => {
                            let h = ((oh as f64 * w as f64) / ow as f64).round() as u32;
                            (w.max(1), h.max(1))
                        }
                        (None, Some(h)) => {
                            let w = ((ow as f64 * h as f64) / oh as f64).round() as u32;
                            (w.max(1), h.max(1))
                        }
                        (None, None) => (ow, oh),
                    }
                };
                let resized = img.resize_exact(nw, nh, FilterType::Lanczos3);
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let ext = lower_ext(src);
                let out_ext = if is_image_ext(&ext) && ext != "gif" {
                    ext.as_str()
                } else {
                    "png"
                };
                let out = unique_output_path(dir, &format!("{stem}_{nw}x{nh}"), out_ext);
                resized.save(&out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::CompressImageTargetKb { target_kb } => {
            let target_bytes = (*target_kb as usize).max(10) * 1024;
            let mut outputs = Vec::new();
            for src in paths {
                let mut img = image::open(src)?;
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let out = unique_output_path(dir, &format!("{stem}_compressed"), "jpg");
                let best = compress_jpeg_to_target(&mut img, target_bytes)?;
                std::fs::write(&out, best)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::OptimizePng => {
            let mut outputs = Vec::new();
            let opts = oxipng::Options::from_preset(3);
            for src in paths {
                let raw_bytes = std::fs::read(src)?;
                let optimized = oxipng::optimize_from_memory(&raw_bytes, &opts)
                    .unwrap_or_else(|_| raw_bytes.clone());
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let out = unique_output_path(dir, &format!("{stem}_opt"), "png");
                let to_write = if optimized.len() < raw_bytes.len() {
                    &optimized
                } else {
                    &raw_bytes
                };
                std::fs::write(&out, to_write)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::SanitizeImageCopy => {
            let mut outputs = Vec::new();
            for src in paths {
                let img = image::open(src)?;
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let ext = lower_ext(src);
                let target_fmt = if ext == "jpg" || ext == "jpeg" {
                    ImageTargetFormat::Jpg
                } else if ext == "webp" {
                    ImageTargetFormat::Webp
                } else {
                    ImageTargetFormat::Png
                };
                let out = unique_output_path(dir, &format!("{stem}_clean"), target_fmt.ext());
                save_image_format(&img, &out, target_fmt)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::RotateImage { degrees } => {
            let mut outputs = Vec::new();
            for src in paths {
                let img = image::open(src)?;
                let rotated = match degrees % 360 {
                    90 => img.rotate90(),
                    180 => img.rotate180(),
                    270 => img.rotate270(),
                    _ => img,
                };
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let ext = lower_ext(src);
                let out_ext = if is_image_ext(&ext) && ext != "gif" {
                    ext.as_str()
                } else {
                    "png"
                };
                let out = unique_output_path(dir, &format!("{stem}_rot{degrees}"), out_ext);
                rotated.save(&out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::FlipImage { horizontal } => {
            let mut outputs = Vec::new();
            for src in paths {
                let img = image::open(src)?;
                let flipped = if *horizontal {
                    img.fliph()
                } else {
                    img.flipv()
                };
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let ext = lower_ext(src);
                let out_ext = if is_image_ext(&ext) && ext != "gif" {
                    ext.as_str()
                } else {
                    "png"
                };
                let suffix = if *horizontal { "fliph" } else { "flipv" };
                let out = unique_output_path(dir, &format!("{stem}_{suffix}"), out_ext);
                flipped.save(&out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ImagesToPdf => {
            let first = &paths[0];
            let dir = first.parent().unwrap_or_else(|| Path::new("."));
            let stem = if paths.len() == 1 {
                first.file_stem().and_then(|s| s.to_str()).unwrap_or("images")
            } else {
                "combined_images"
            };
            let out = unique_output_path(dir, stem, "pdf");
            images_to_pdf(paths, &out)?;
            Ok(vec![out])
        }
        FileToolAction::PdfMerge => {
            let first = &paths[0];
            let dir = first.parent().unwrap_or_else(|| Path::new("."));
            let out = unique_output_path(dir, "merged", "pdf");
            pdf_merge(paths, &out)?;
            Ok(vec![out])
        }
        FileToolAction::PdfSplit { range } => {
            let mut outputs = Vec::new();
            for src in paths {
                let doc = lopdf::Document::load(src)?;
                let max_pages = doc.get_pages().len() as u32;
                let keep = parse_page_range(range, max_pages)?;
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out = unique_output_path(dir, &format!("{stem}_split"), "pdf");
                pdf_extract_pages(src, &keep, &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::PdfRotate { degrees } => {
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out = unique_output_path(dir, &format!("{stem}_rot{degrees}"), "pdf");
                pdf_rotate_all(src, *degrees, &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::PdfToPng => {
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out_dir = dir.join(format!("{stem}_pages"));
                std::fs::create_dir_all(&out_dir)?;
                let fp = crate::core::path_util::FilesPath::new(src);
                let pages = crate::storage::preview_service::render_pdf_page_range(
                    &fp, &out_dir, stem, 0, 100, 1440,
                )?;
                outputs.extend(pages);
            }
            Ok(outputs)
        }
        FileToolAction::PdfToJpg => {
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out_dir = dir.join(format!("{stem}_jpg"));
                std::fs::create_dir_all(&out_dir)?;
                let tmp_dir = std::env::temp_dir().join(format!("files_rs_pdfjpg_{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&tmp_dir)?;
                let fp = crate::core::path_util::FilesPath::new(src);
                let pngs = crate::storage::preview_service::render_pdf_page_range(
                    &fp, &tmp_dir, stem, 0, 100, 1440,
                )?;
                for (idx, png) in pngs.iter().enumerate() {
                    let img = image::open(png)?;
                    let jpg_out = out_dir.join(format!("{stem}_p{:03}.jpg", idx + 1));
                    save_image_format(&img, &jpg_out, ImageTargetFormat::Jpg)?;
                    outputs.push(jpg_out);
                }
                let _ = std::fs::remove_dir_all(&tmp_dir);
            }
            Ok(outputs)
        }
        FileToolAction::PdfToText => {
            let mut outputs = Vec::new();
            for src in paths {
                let doc = lopdf::Document::load(src)?;
                let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
                let mut text = String::new();
                for p in &pages {
                    if let Ok(t) = doc.extract_text(&[*p]) {
                        text.push_str(&t);
                        text.push_str("\n\n");
                    }
                }
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out = unique_output_path(dir, stem, "txt");
                std::fs::write(&out, text)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::PdfToMarkdown => {
            let mut outputs = Vec::new();
            for src in paths {
                let doc = lopdf::Document::load(src)?;
                let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let mut md = format!("# {stem}\n\n");
                for p in &pages {
                    md.push_str(&format!("## Page {p}\n\n"));
                    if let Ok(t) = doc.extract_text(&[*p]) {
                        md.push_str(t.trim());
                        md.push_str("\n\n");
                    }
                }
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let out = unique_output_path(dir, stem, "md");
                std::fs::write(&out, md)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::PdfToHtml => {
            let mut outputs = Vec::new();
            for src in paths {
                let doc = lopdf::Document::load(src)?;
                let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let mut html = format!(
                    "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{stem}</title></head><body><article><h1>{stem}</h1>\n"
                );
                for p in &pages {
                    html.push_str(&format!("<section><h2>Page {p}</h2><pre>"));
                    if let Ok(t) = doc.extract_text(&[*p]) {
                        let escaped = t
                            .replace('&', "&amp;")
                            .replace('<', "&lt;")
                            .replace('>', "&gt;");
                        html.push_str(&escaped);
                    }
                    html.push_str("</pre></section>\n");
                }
                html.push_str("</article></body></html>");
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let out = unique_output_path(dir, stem, "html");
                std::fs::write(&out, html)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ConvertMedia { target_ext } => {
            let ffmpeg = require_ffmpeg()?;
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("media");
                let out = unique_output_path(dir, stem, target_ext);
                run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &[], &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ExtractAudio { format } => {
            let ffmpeg = require_ffmpeg()?;
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
                let out = unique_output_path(dir, &format!("{stem}_audio"), format);
                run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &["-vn"], &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::VideoToGif { fps, width } => {
            let ffmpeg = require_ffmpeg()?;
            let mut outputs = Vec::new();
            // 2-pass adaptive palette for gifski-class color fidelity & clean dithering
            let fc = format!(
                "fps={fps},scale={width}:-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=floyd_steinberg"
            );
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
                let out = unique_output_path(dir, stem, "gif");
                run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &["-filter_complex", &fc], &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::CompressVideo { crf } => {
            let ffmpeg = require_ffmpeg()?;
            let mut outputs = Vec::new();
            let crf_str = crf.to_string();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
                let out = unique_output_path(dir, &format!("{stem}_compressed"), "mp4");
                run_ffmpeg(
                    &ffmpeg,
                    &["-y", "-i"],
                    src,
                    &["-c:v", "libx264", "-crf", &crf_str, "-preset", "medium", "-c:a", "aac"],
                    &out,
                )?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::RepackArchive { target_format } => {
            let mut outputs = Vec::new();
            for src in paths {
                let out = repack_archive_with_level(src, target_format, ArchiveCompressLevel::Balanced)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ArchivePipeline {
            target_format,
            level,
        } => {
            let mut outputs = Vec::new();
            for src in paths {
                let out = repack_archive_with_level(src, target_format, *level)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::PdfCompress {
            level,
            strip_metadata,
            target_kb,
        } => {
            let mut outputs = Vec::new();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                let out = unique_output_path(dir, &format!("{stem}_compressed"), "pdf");
                pdf_compress(src, *level, *strip_metadata, *target_kb, &out)?;
                outputs.push(out);
            }
            Ok(outputs)
        }
        FileToolAction::ImagePipeline {
            target_format,
            quality,
            target_kb,
            resize_percent,
            max_width,
            rotate_degrees,
            flip_h,
            flip_v,
            strip_metadata,
            lossless_png_opt,
        } => {
            let mut outputs = Vec::new();
            for src in paths {
                let mut img = image::open(src)
                    .with_context(|| format!("Failed to open image: {}", src.display()))?;
                if let Some(pct) = resize_percent {
                    if *pct != 100 {
                        let s = (*pct as f32 / 100.0).clamp(0.05, 4.0);
                        let nw = ((img.width() as f32 * s).round() as u32).max(1);
                        let nh = ((img.height() as f32 * s).round() as u32).max(1);
                        img = img.resize_exact(nw, nh, FilterType::Lanczos3);
                    }
                } else if let Some(mw) = max_width
                    && img.width() > *mw
                {
                    let nh = ((img.height() as f64 * *mw as f64) / img.width().max(1) as f64)
                        .round() as u32;
                    img = img.resize_exact((*mw).max(1), nh.max(1), FilterType::Lanczos3);
                }
                match rotate_degrees % 360 {
                    90 => img = img.rotate90(),
                    180 => img = img.rotate180(),
                    270 => img = img.rotate270(),
                    _ => {}
                }
                if *flip_h {
                    img = img.fliph();
                }
                if *flip_v {
                    img = img.flipv();
                }
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let src_ext = lower_ext(src);
                let fmt = target_format.unwrap_or_else(|| match src_ext.as_str() {
                    "jpg" | "jpeg" => ImageTargetFormat::Jpg,
                    "webp" => ImageTargetFormat::Webp,
                    "bmp" => ImageTargetFormat::Bmp,
                    "ico" => ImageTargetFormat::Ico,
                    "tiff" | "tif" => ImageTargetFormat::Tiff,
                    _ => ImageTargetFormat::Png,
                });
                let suffix = if *strip_metadata { "_edited" } else { "_out" };
                let out = unique_output_path(dir, &format!("{stem}{suffix}"), fmt.ext());

                if let Some(kb) = target_kb {
                    let target_bytes = (*kb as usize).max(10) * 1024;
                    let out_jpg = unique_output_path(dir, &format!("{stem}_compressed"), "jpg");
                    let best = compress_jpeg_to_target(&mut img, target_bytes)?;
                    std::fs::write(&out_jpg, best)?;
                    outputs.push(out_jpg);
                } else if fmt == ImageTargetFormat::Jpg {
                    let rgb = img.to_rgb8();
                    let mut file = std::fs::File::create(&out)?;
                    let enc = JpegEncoder::new_with_quality(&mut file, (*quality).clamp(10, 100));
                    image::ImageEncoder::write_image(
                        enc,
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        image::ExtendedColorType::Rgb8,
                    )?;
                    outputs.push(out);
                } else if fmt == ImageTargetFormat::Png && *lossless_png_opt {
                    let rgba = img.to_rgba8();
                    let mut raw_png = Vec::new();
                    {
                        let enc = PngEncoder::new_with_quality(
                            &mut raw_png,
                            CompressionType::Best,
                            PngFilterType::Adaptive,
                        );
                        image::ImageEncoder::write_image(
                            enc,
                            rgba.as_raw(),
                            rgba.width(),
                            rgba.height(),
                            image::ExtendedColorType::Rgba8,
                        )?;
                    }
                    let opts = oxipng::Options::from_preset(3);
                    let final_bytes = oxipng::optimize_from_memory(&raw_png, &opts)
                        .ok()
                        .filter(|b| b.len() < raw_png.len())
                        .unwrap_or(raw_png);
                    std::fs::write(&out, final_bytes)?;
                    outputs.push(out);
                } else {
                    save_image_format(&img, &out, fmt)?;
                    outputs.push(out);
                }
            }
            Ok(outputs)
        }
        FileToolAction::MediaPipeline {
            target_ext,
            crf,
            max_height,
            audio_bitrate_kbps,
            strip_audio,
            gif_fps,
            gif_width,
        } => {
            let ffmpeg = require_ffmpeg()?;
            let mut outputs = Vec::new();
            let ext_lower = target_ext.to_ascii_lowercase();
            for src in paths {
                let dir = src.parent().unwrap_or_else(|| Path::new("."));
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("media");
                let out = unique_output_path(dir, &format!("{stem}_out"), &ext_lower);
                if ext_lower == "gif" {
                    let fc = format!(
                        "fps={gif_fps},scale={gif_width}:-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=floyd_steinberg"
                    );
                    run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &["-filter_complex", &fc], &out)?;
                } else if is_audio_ext(&ext_lower) {
                    let br = format!("{}k", (*audio_bitrate_kbps).clamp(64, 320));
                    run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &["-vn", "-b:a", &br], &out)?;
                } else {
                    let crf_str = (*crf).clamp(16, 42).to_string();
                    let mut extra: Vec<String> = vec![
                        "-c:v".to_string(),
                        "libx264".to_string(),
                        "-crf".to_string(),
                        crf_str,
                        "-preset".to_string(),
                        "medium".to_string(),
                    ];
                    if let Some(mh) = max_height {
                        extra.push("-vf".to_string());
                        extra.push(format!("scale=-2:min({mh}\\,ih)"));
                    }
                    if *strip_audio {
                        extra.push("-an".to_string());
                    } else {
                        extra.push("-c:a".to_string());
                        extra.push("aac".to_string());
                        extra.push("-b:a".to_string());
                        extra.push(format!("{}k", (*audio_bitrate_kbps).clamp(64, 320)));
                    }
                    let refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();
                    run_ffmpeg(&ffmpeg, &["-y", "-i"], src, &refs, &out)?;
                }
                outputs.push(out);
            }
            Ok(outputs)
        }
    }
}

/// Real pure-Rust PDF size reducer: strips optional metadata, recompresses/downscales
/// embedded JPEG (`/DCTDecode`) image streams when strictly smaller, prunes unused
/// objects, and compresses content streams.
pub fn pdf_compress(
    src: &Path,
    level: PdfCompressLevel,
    strip_metadata: bool,
    target_kb: Option<u32>,
    out_path: &Path,
) -> Result<()> {
    let pass = |max_px: u32, quality: u8, dest: &Path| -> Result<u64> {
        let mut doc = Document::load(src)
            .with_context(|| format!("Failed to load PDF: {}", src.display()))?;

        if strip_metadata {
            doc.trailer.remove(b"Info");
            if let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference())
                && let Ok(cat) = doc.get_object_mut(root_id).and_then(|o| o.as_dict_mut())
            {
                cat.remove(b"Metadata");
            }
        }

        for obj in doc.objects.values_mut() {
            if let lopdf::Object::Stream(stream) = obj {
                let is_image = stream
                    .dict
                    .get(b"Subtype")
                    .and_then(|o| o.as_name())
                    .map(|n| n == b"Image")
                    .unwrap_or(false);
                let is_jpeg = stream
                    .dict
                    .get(b"Filter")
                    .and_then(|o| o.as_name())
                    .map(|n| n == b"DCTDecode")
                    .unwrap_or(false);
                if !(is_image && is_jpeg) || stream.content.len() < 4096 {
                    continue;
                }
                if let Ok(img) =
                    image::load_from_memory_with_format(&stream.content, ImageFormat::Jpeg)
                {
                    let scaled = if img.width() > max_px || img.height() > max_px {
                        img.thumbnail(max_px, max_px)
                    } else {
                        img
                    };
                    let rgb = scaled.to_rgb8();
                    let (nw, nh) = (rgb.width(), rgb.height());
                    let mut buf = Vec::new();
                    {
                        let mut cur = Cursor::new(&mut buf);
                        let enc = JpegEncoder::new_with_quality(&mut cur, quality);
                        if image::ImageEncoder::write_image(
                            enc,
                            rgb.as_raw(),
                            nw,
                            nh,
                            image::ExtendedColorType::Rgb8,
                        )
                        .is_err()
                        {
                            continue;
                        }
                    }
                    if buf.len() < stream.content.len() {
                        stream.dict.set("Width", nw as i64);
                        stream.dict.set("Height", nh as i64);
                        stream.dict.set("Length", buf.len() as i64);
                        stream.content = buf;
                    }
                }
            }
        }

        doc.prune_objects();
        doc.compress();
        doc.save(dest)?;
        Ok(std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0))
    };

    let (max_px, quality) = match level {
        PdfCompressLevel::Light => (2400, 82),
        PdfCompressLevel::Balanced => (1600, 68),
        PdfCompressLevel::Aggressive => (1100, 50),
    };
    let size1 = pass(max_px, quality, out_path)?;
    if let Some(kb) = target_kb {
        let target_bytes = (kb as u64).max(10) * 1024;
        if size1 > target_bytes {
            let tmp = std::env::temp_dir().join(format!("files_rs_pdfc_{}.pdf", uuid::Uuid::new_v4()));
            if let Ok(size2) = pass(960, 38, &tmp)
                && size2 > 0
                && size2 < size1
            {
                let _ = std::fs::copy(&tmp, out_path);
            }
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Ok(())
}

fn save_image_format(img: &DynamicImage, out: &Path, fmt: ImageTargetFormat) -> Result<()> {
    match fmt {
        ImageTargetFormat::Jpg => {
            let rgb = img.to_rgb8();
            let mut file = std::fs::File::create(out)?;
            let enc = JpegEncoder::new_with_quality(&mut file, 90);
            image::ImageEncoder::write_image(
                enc,
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )?;
            Ok(())
        }
        ImageTargetFormat::Ico => {
            let resized = if img.width() > 256 || img.height() > 256 {
                img.thumbnail(256, 256)
            } else {
                img.clone()
            };
            resized.save_with_format(out, ImageFormat::Ico)?;
            Ok(())
        }
        other => {
            img.save_with_format(out, other.to_image_format())?;
            Ok(())
        }
    }
}

fn compress_jpeg_to_target(img: &mut DynamicImage, target_bytes: usize) -> Result<Vec<u8>> {
    for _scale_pass in 0..4 {
        let rgb = img.to_rgb8();
        let (w, h) = (rgb.width(), rgb.height());
        let mut lo = 10u8;
        let mut hi = 95u8;
        let mut best: Option<Vec<u8>> = None;

        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let mut buf = Vec::new();
            {
                let mut cur = Cursor::new(&mut buf);
                let enc = JpegEncoder::new_with_quality(&mut cur, mid);
                image::ImageEncoder::write_image(
                    enc,
                    rgb.as_raw(),
                    w,
                    h,
                    image::ExtendedColorType::Rgb8,
                )?;
            }
            if buf.len() <= target_bytes {
                best = Some(buf);
                lo = mid.saturating_add(1);
                if mid == 95 {
                    break;
                }
            } else {
                if mid == 10 {
                    break;
                }
                hi = mid.saturating_sub(1);
            }
        }
        if let Some(b) = best {
            return Ok(b);
        }
        let nw = (w * 3 / 4).max(64);
        let nh = (h * 3 / 4).max(64);
        *img = img.resize_exact(nw, nh, FilterType::Lanczos3);
    }
    let rgb = img.to_rgb8();
    let mut buf = Vec::new();
    let mut cur = Cursor::new(&mut buf);
    let enc = JpegEncoder::new_with_quality(&mut cur, 15);
    image::ImageEncoder::write_image(
        enc,
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(buf)
}

fn require_ffmpeg() -> Result<PathBuf> {
    crate::core::optional_components::resolve_ffmpeg_binary().ok_or_else(|| {
        anyhow!(
            "FFmpeg is not installed. Open Settings → Advanced → FFmpeg Video Engine and click Download & Install."
        )
    })
}

fn run_ffmpeg(
    ffmpeg: &Path,
    pre: &[&str],
    input: &Path,
    extra: &[&str],
    output: &Path,
) -> Result<()> {
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(pre).arg(input).args(extra).arg(output);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().context("Failed to execute FFmpeg")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        anyhow::bail!("FFmpeg failed: {tail}");
    }
    Ok(())
}

/// Convert one or more images into a clean multi-page PDF via `lopdf`.
pub fn images_to_pdf(paths: &[PathBuf], out_path: &Path) -> Result<()> {
    use lopdf::{dictionary, Document, Object, Stream};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut page_ids = Vec::new();

    for src in paths {
        let img = image::open(src)?;
        let rgb = img.to_rgb8();
        let (w, h) = (rgb.width(), rgb.height());
        let mut jpeg_bytes = Vec::new();
        {
            let mut cur = Cursor::new(&mut jpeg_bytes);
            let enc = JpegEncoder::new_with_quality(&mut cur, 88);
            image::ImageEncoder::write_image(
                enc,
                rgb.as_raw(),
                w,
                h,
                image::ExtendedColorType::Rgb8,
            )?;
        }

        let img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg_bytes,
        );
        let img_id = doc.add_object(img_stream);

        let content_bytes = format!("q\n{w} 0 0 {h} 0 0 cm\n/Im0 Do\nQ\n").into_bytes();
        let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Im0" => img_id },
        });
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), (w as i64).into(), (h as i64).into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        page_ids.push(Object::Reference(page_id));
    }

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => page_ids,
        "Count" => paths.len() as i64,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();
    doc.save(out_path)?;
    Ok(())
}

/// Merge multiple PDF files into `out_path` using `lopdf`.
pub fn pdf_merge(paths: &[PathBuf], out_path: &Path) -> Result<()> {
    use lopdf::{dictionary, Document, Object, ObjectId};
    use std::collections::BTreeMap;

    let mut max_id = 1;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    for path in paths {
        let mut doc = Document::load(path)
            .with_context(|| format!("Failed to load PDF: {}", path.display()))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, object_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(object_id) {
                documents_pages.insert(object_id, obj.clone());
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut out_doc = Document::with_version("1.5");
    out_doc.objects = documents_objects;
    let pages_id = out_doc.new_object_id();
    let mut kids = Vec::new();
    for (page_id, mut obj) in documents_pages {
        if let Ok(dict) = obj.as_dict_mut() {
            dict.set("Parent", pages_id);
        }
        out_doc.objects.insert(page_id, obj);
        kids.push(Object::Reference(page_id));
    }
    let count = kids.len() as i64;
    out_doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
        }),
    );
    let catalog_id = out_doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    out_doc.trailer.set("Root", catalog_id);
    out_doc.compress();
    out_doc.save(out_path)?;
    Ok(())
}

/// Extract specified 1-based pages from a PDF into `out_path`.
pub fn pdf_extract_pages(src: &Path, keep_pages: &[u32], out_path: &Path) -> Result<()> {
    let mut doc = Document::load(src)?;
    let all_pages = doc.get_pages();
    let to_delete: Vec<u32> = all_pages
        .keys()
        .copied()
        .filter(|p| !keep_pages.contains(p))
        .collect();
    doc.delete_pages(&to_delete);
    doc.prune_objects();
    doc.save(out_path)?;
    Ok(())
}

use lopdf::Document;

/// Rotate every page in a PDF by `degrees` (multiple of 90).
pub fn pdf_rotate_all(src: &Path, degrees: u16, out_path: &Path) -> Result<()> {
    let mut doc = Document::load(src)?;
    let delta = (degrees % 360) as i64;
    for (_, page_id) in doc.get_pages() {
        if let Ok(dict) = doc.get_object_mut(page_id).and_then(|o| o.as_dict_mut()) {
            let cur = dict.get(b"Rotate").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
            dict.set("Rotate", (cur + delta) % 360);
        }
    }
    doc.save(out_path)?;
    Ok(())
}

fn repack_archive_with_level(
    src: &Path,
    target_format: &str,
    level: ArchiveCompressLevel,
) -> Result<PathBuf> {
    let tmp_dir = std::env::temp_dir().join(format!("files_rs_repack_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir)?;
    let res = repack_archive_in_dir(src, target_format, level, &tmp_dir);
    let _ = std::fs::remove_dir_all(&tmp_dir);
    res
}

fn repack_archive_in_dir(
    src: &Path,
    target_format: &str,
    level: ArchiveCompressLevel,
    tmp_dir: &Path,
) -> Result<PathBuf> {
    let cancel = AtomicBool::new(false);
    let opts = crate::storage::archive_service::ExtractOptions {
        archive_path: src.to_path_buf(),
        destination: tmp_dir.to_path_buf(),
        selected_entries: None,
        create_subfolder: false,
        overwrite: true,
        password: None,
        policy: Default::default(),
    };
    crate::storage::archive_service::ArchiveService::extract_archive_with_options(
        &opts,
        |_| {},
        &cancel,
    )?;

    let dir = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("archive")
        .trim_end_matches(".tar");
    let fmt = target_format.to_ascii_lowercase();
    let out = unique_output_path(dir, &format!("{stem}_repacked"), &fmt);

    match fmt.as_str() {
        "zip" => {
            let z_level: i64 = match level {
                ArchiveCompressLevel::Fast => 1,
                ArchiveCompressLevel::Balanced => 6,
                ArchiveCompressLevel::Maximum => 9,
            };
            let file = std::fs::File::create(&out)?;
            let mut zw = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(z_level));
            for entry in walkdir::WalkDir::new(tmp_dir)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                let rel = entry.path().strip_prefix(tmp_dir)?;
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let name = rel.to_string_lossy().replace('\\', "/");
                if entry.file_type().is_dir() {
                    zw.add_directory(name, options)?;
                } else {
                    zw.start_file(name, options)?;
                    let mut f = std::fs::File::open(entry.path())?;
                    std::io::copy(&mut f, &mut zw)?;
                }
            }
            zw.finish()?;
            Ok(out)
        }
        "tar.gz" | "tgz" => {
            let gz_level = match level {
                ArchiveCompressLevel::Fast => flate2::Compression::fast(),
                ArchiveCompressLevel::Balanced => flate2::Compression::default(),
                ArchiveCompressLevel::Maximum => flate2::Compression::best(),
            };
            let file = std::fs::File::create(&out)?;
            let mut gz = flate2::write::GzEncoder::new(file, gz_level);
            write_ustar_tar(tmp_dir, &mut gz)?;
            gz.finish()?;
            Ok(out)
        }
        "tar.zst" => {
            let zst_level = match level {
                ArchiveCompressLevel::Fast => 1,
                ArchiveCompressLevel::Balanced => 3,
                ArchiveCompressLevel::Maximum => 12,
            };
            let file = std::fs::File::create(&out)?;
            let mut zst = zstd::stream::Encoder::new(file, zst_level)?;
            write_ustar_tar(tmp_dir, &mut zst)?;
            zst.finish()?;
            Ok(out)
        }
        other => anyhow::bail!("Unsupported repack target format: {other}"),
    }
}

fn write_ustar_tar<W: Write>(root: &Path, writer: &mut W) -> Result<()> {
    for entry in walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(root)?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let name_bytes = rel_str.as_bytes();
        let meta = entry.metadata()?;
        let size = meta.len();

        let mut header = [0u8; 512];
        let copy_len = name_bytes.len().min(100);
        header[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        let size_oct = format!("{size:011o}\0");
        header[124..136].copy_from_slice(size_oct.as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[148..156].copy_from_slice(b"        ");
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        let chksum: u32 = header.iter().map(|&b| b as u32).sum();
        let chksum_oct = format!("{chksum:06o}\0 ");
        header[148..156].copy_from_slice(chksum_oct.as_bytes());

        writer.write_all(&header)?;
        let mut f = std::fs::File::open(entry.path())?;
        let copied = std::io::copy(&mut f, writer)?;
        let rem = (copied % 512) as usize;
        if rem != 0 {
            writer.write_all(&vec![0u8; 512 - rem])?;
        }
    }
    writer.write_all(&[0u8; 1024])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_png(path: &Path, w: u32, h: u32) {
        let mut img = image::RgbImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 7) as u8, (y * 11) as u8, ((x + y) * 3) as u8]);
        }
        img.save(path).unwrap();
    }

    #[test]
    fn test_compatible_actions_for_paths() {
        let img = vec![PathBuf::from("photo.png")];
        let actions = compatible_actions_for_paths(&img);
        assert!(actions.iter().any(|a| a.label.contains("JPG")));
        assert!(!actions.iter().any(|a| a.label == "Convert to PNG"));
        assert!(actions.iter().any(|a| a.label.contains("Optimize PNG")));

        let pdfs = vec![PathBuf::from("a.pdf"), PathBuf::from("b.pdf")];
        let pdf_actions = compatible_actions_for_paths(&pdfs);
        assert!(pdf_actions.iter().any(|a| a.label.contains("Merge PDFs")));
    }

    #[test]
    fn test_radial_menu_pdf_has_convert_submenu() {
        let pdf = vec![PathBuf::from("resume.pdf")];
        let nodes = radial_menu_for_paths(&pdf);
        let convert = nodes.iter().find_map(|n| match n {
            RadialNode::Submenu {
                short_label,
                children,
                ..
            } if short_label == "Convert" => Some(children),
            _ => None,
        });
        let children = convert.expect("PDF radial menu must have a Convert submenu");
        let labels: Vec<&str> = children.iter().map(|c| c.short_label.as_str()).collect();
        assert!(labels.contains(&"PNG"));
        assert!(labels.contains(&"JPG"));
        assert!(labels.contains(&"TXT"));
        assert!(labels.contains(&"MD"));
        assert!(labels.contains(&"HTML"));
    }

    #[test]
    fn test_pdf_to_text_markdown_html() {
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("p.png");
        make_test_png(&img_path, 32, 32);
        let pdf = execute_tool_action(
            std::slice::from_ref(&img_path),
            &FileToolAction::ImagesToPdf,
        )
        .unwrap();
        let txt = execute_tool_action(std::slice::from_ref(&pdf[0]), &FileToolAction::PdfToText).unwrap();
        assert!(txt[0].exists());
        let md = execute_tool_action(std::slice::from_ref(&pdf[0]), &FileToolAction::PdfToMarkdown).unwrap();
        assert!(std::fs::read_to_string(&md[0]).unwrap().contains("## Page 1"));
        let html = execute_tool_action(std::slice::from_ref(&pdf[0]), &FileToolAction::PdfToHtml).unwrap();
        assert!(std::fs::read_to_string(&html[0]).unwrap().contains("<article>"));
    }

    #[test]
    fn test_pdf_compress_reduces_or_preserves_size() {
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("noisy.png");
        let mut img = image::RgbImage::new(256, 256);
        for (x, y, px) in img.enumerate_pixels_mut() {
            let v = ((x.wrapping_mul(73) ^ y.wrapping_mul(151)) & 0xFF) as u8;
            *px = image::Rgb([v, v.wrapping_mul(3), 255 - v]);
        }
        img.save(&img_path).unwrap();

        let pdf = execute_tool_action(
            std::slice::from_ref(&img_path),
            &FileToolAction::ImagesToPdf,
        )
        .unwrap();
        let orig_len = std::fs::metadata(&pdf[0]).unwrap().len();
        let compressed = execute_tool_action(
            std::slice::from_ref(&pdf[0]),
            &FileToolAction::PdfCompress {
                level: PdfCompressLevel::Aggressive,
                strip_metadata: true,
                target_kb: None,
            },
        )
        .unwrap();
        let new_len = std::fs::metadata(&compressed[0]).unwrap().len();
        assert!(compressed[0].exists());
        assert_eq!(lopdf::Document::load(&compressed[0]).unwrap().get_pages().len(), 1);
        assert!(new_len <= orig_len, "expected {new_len} <= {orig_len}");
    }

    #[test]
    fn test_image_pipeline_combined() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("pipe.png");
        make_test_png(&src, 80, 40);
        let out = execute_tool_action(
            std::slice::from_ref(&src),
            &FileToolAction::ImagePipeline {
                target_format: Some(ImageTargetFormat::Jpg),
                quality: 75,
                target_kb: None,
                resize_percent: Some(50),
                max_width: None,
                rotate_degrees: 90,
                flip_h: true,
                flip_v: false,
                strip_metadata: true,
                lossless_png_opt: false,
            },
        )
        .unwrap();
        assert!(out[0].exists());
        assert_eq!(out[0].extension().and_then(|e| e.to_str()), Some("jpg"));
        assert_eq!(image::image_dimensions(&out[0]).unwrap(), (20, 40));
    }

    #[test]
    fn test_parse_page_range() {
        assert_eq!(parse_page_range("1-3, 5", 10).unwrap(), vec![1, 2, 3, 5]);
        assert_eq!(parse_page_range("2, 2, 4-5", 5).unwrap(), vec![2, 4, 5]);
        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("6", 5).is_err());
    }

    #[test]
    fn test_image_convert_resize_rotate_sanitize_and_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("sample.png");
        make_test_png(&src, 64, 48);

        let jpg = execute_tool_action(
            std::slice::from_ref(&src),
            &FileToolAction::ConvertImage {
                format: ImageTargetFormat::Jpg,
            },
        )
        .unwrap();
        assert!(jpg[0].exists());

        let resized = execute_tool_action(
            std::slice::from_ref(&src),
            &FileToolAction::ResizeImage {
                width: Some(32),
                height: None,
                percent: None,
            },
        )
        .unwrap();
        assert_eq!(image::image_dimensions(&resized[0]).unwrap(), (32, 24));

        let rotated = execute_tool_action(
            std::slice::from_ref(&src),
            &FileToolAction::RotateImage { degrees: 90 },
        )
        .unwrap();
        assert_eq!(image::image_dimensions(&rotated[0]).unwrap(), (48, 64));

        let clean =
            execute_tool_action(std::slice::from_ref(&src), &FileToolAction::SanitizeImageCopy)
                .unwrap();
        assert!(clean[0].exists());

        let opt =
            execute_tool_action(std::slice::from_ref(&src), &FileToolAction::OptimizePng).unwrap();
        assert!(opt[0].exists());

        let pdf =
            execute_tool_action(std::slice::from_ref(&src), &FileToolAction::ImagesToPdf).unwrap();
        assert!(pdf[0].exists());

        let pdf2 = execute_tool_action(&[src], &FileToolAction::ImagesToPdf).unwrap();
        let merged = execute_tool_action(&[pdf[0].clone(), pdf2[0].clone()], &FileToolAction::PdfMerge).unwrap();
        assert_eq!(lopdf::Document::load(&merged[0]).unwrap().get_pages().len(), 2);

        let split = execute_tool_action(
            &[merged[0].clone()],
            &FileToolAction::PdfSplit {
                range: "2".to_string(),
            },
        )
        .unwrap();
        assert_eq!(lopdf::Document::load(&split[0]).unwrap().get_pages().len(), 1);

        let rot_pdf = execute_tool_action(
            &[split[0].clone()],
            &FileToolAction::PdfRotate { degrees: 90 },
        )
        .unwrap();
        assert!(rot_pdf[0].exists());
    }
}
