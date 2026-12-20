//! `yazi`-style declarative preview adapter registry.
//!
//! Routes any file path to its active preview adapter across three tiers:
//! 1. `BuiltInRust` — pure-Rust zero-dependency decoders & parsers (instant, cross-platform).
//! 2. `OptionalManagedTool` — user-installed optional engines (FFmpeg, PDFium).
//! 3. `OsShellFallback` — native OS thumbnail / shell preview handler fallback.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewTier {
    BuiltInRust,
    OptionalManagedTool,
    OsShellFallback,
}

impl PreviewTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltInRust => "Built-in",
            Self::OptionalManagedTool => "Optional Tool",
            Self::OsShellFallback => "OS Shell",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewCategory {
    Image,
    Vector,
    Pdf,
    Office,
    Video,
    Audio,
    Code,
    Text,
    Markdown,
    Table,
    Archive,
    Database,
    Font,
    Email,
    Torrent,
    Model3d,
    Binary,
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewRoute {
    pub adapter_name: &'static str,
    pub tier: PreviewTier,
    pub category: PreviewCategory,
    pub detail: &'static str,
}

/// Resolve the active preview adapter route for `path`.
/// Zero blocking I/O on files; checks only cached optional-component binary presence.
pub fn resolve_preview_route(path: &Path) -> PreviewRoute {
    if path.is_dir() {
        return PreviewRoute {
            adapter_name: "dust-folder",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Folder,
            detail: "Folder contents & size breakdown",
        };
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        file_name.as_str(),
        "dockerfile"
            | "makefile"
            | "cmakelists.txt"
            | "justfile"
            | "vagrantfile"
            | "procfile"
            | "gemfile"
            | "rakefile"
    ) {
        return PreviewRoute {
            adapter_name: "syntax-rust",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Code,
            detail: "Progressive syntax-highlighted text",
        };
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        // JPEG XL
        "jxl" => PreviewRoute {
            adapter_name: "jxl-oxide",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Image,
            detail: "Pure-Rust JPEG XL decoder",
        },
        // Camera RAW (embedded JPEG extraction)
        "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" | "pef" | "srw" => {
            PreviewRoute {
                adapter_name: "raw-jpeg",
                tier: PreviewTier::BuiltInRust,
                category: PreviewCategory::Image,
                detail: "Embedded JPEG preview extractor",
            }
        }
        // Standard raster images
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico" | "cur" | "tiff" | "tif"
        | "tga" | "dds" | "pnm" | "pbm" | "pgm" | "ppm" | "hdr" => PreviewRoute {
            adapter_name: "image-rs",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Image,
            detail: "Bounded <=1024px raster decoder + EXIF",
        },
        // OS-decoded / proprietary rasters
        "heic" | "heif" => PreviewRoute {
            adapter_name: "os-wic",
            tier: PreviewTier::OsShellFallback,
            category: PreviewCategory::Image,
            detail: "Windows WIC / OS thumbnail decoder",
        },
        "avif" | "psd" | "ai" | "eps" => PreviewRoute {
            adapter_name: "shell-thumb",
            tier: PreviewTier::OsShellFallback,
            category: PreviewCategory::Image,
            detail: "OS shell thumbnail fallback",
        },
        // Vector
        "svg" | "svgz" => PreviewRoute {
            adapter_name: "resvg",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Vector,
            detail: "Pure-Rust SVG rasterizer",
        },
        // PDF (reflects optional managed PDFium vs built-in pdf-render)
        "pdf" => {
            if crate::core::optional_components::resolve_pdfium_library().is_some() {
                PreviewRoute {
                    adapter_name: "pdfium",
                    tier: PreviewTier::OptionalManagedTool,
                    category: PreviewCategory::Pdf,
                    detail: "Optional PDFium high-fidelity engine",
                }
            } else {
                PreviewRoute {
                    adapter_name: "pdf-render",
                    tier: PreviewTier::BuiltInRust,
                    category: PreviewCategory::Pdf,
                    detail: "Built-in pure-Rust PDF renderer",
                }
            }
        }
        // Office & EPUB
        "docx" | "xlsx" | "pptx" | "xlsm" | "xls" | "odt" | "ods" | "odp" | "epub" => {
            PreviewRoute {
                adapter_name: "betteroffice",
                tier: PreviewTier::BuiltInRust,
                category: PreviewCategory::Office,
                detail: "Pure-Rust Office/EPUB preview",
            }
        }
        // Video (reflects optional managed FFmpeg vs native MF/header)
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp"
        | "flv" | "vob" | "ogv" | "m2ts" => {
            if crate::core::optional_components::resolve_ffmpeg_binary().is_some() {
                PreviewRoute {
                    adapter_name: "ffmpeg",
                    tier: PreviewTier::OptionalManagedTool,
                    category: PreviewCategory::Video,
                    detail: "FFmpeg-assisted video engine",
                }
            } else {
                PreviewRoute {
                    adapter_name: "media-native",
                    tier: PreviewTier::BuiltInRust,
                    category: PreviewCategory::Video,
                    detail: "Native container metadata & playback",
                }
            }
        }
        // Audio
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "ape" | "alac"
        | "aiff" => PreviewRoute {
            adapter_name: "id3-audio",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Audio,
            detail: "Audio tags & embedded cover art",
        },
        // Archives
        "zip" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "rar" | "jar" | "apk"
        | "whl" | "nupkg" | "vsix" => PreviewRoute {
            adapter_name: "archive-fs",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Archive,
            detail: "Virtual archive contents inspector",
        },
        // Email / Torrent / 3D
        "eml" => PreviewRoute {
            adapter_name: "eml-parser",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Email,
            detail: "RFC 822 header & body parser",
        },
        "torrent" => PreviewRoute {
            adapter_name: "bencode",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Torrent,
            detail: "BitTorrent bencode metadata parser",
        },
        "obj" | "stl" | "gltf" | "glb" => PreviewRoute {
            adapter_name: "mesh-stats",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Model3d,
            detail: "3D geometry & scene summary",
        },
        // SQLite / Fonts / Markdown / Tables
        "sqlite" | "sqlite3" | "db" => PreviewRoute {
            adapter_name: "sqlite-ro",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Database,
            detail: "Read-only SQLite schema inspector",
        },
        "ttf" | "otf" | "woff" | "woff2" => PreviewRoute {
            adapter_name: "font-card",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Font,
            detail: "Typography specimen preview",
        },
        "md" | "markdown" => PreviewRoute {
            adapter_name: "markdown",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Markdown,
            detail: "Rich Markdown renderer",
        },
        "csv" | "tsv" => PreviewRoute {
            adapter_name: "csv-grid",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Table,
            detail: "Scrollable tabular preview",
        },
        // Code & configs
        "rs" | "py" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "c" | "h" | "cpp" | "cc"
        | "hpp" | "cs" | "go" | "java" | "kt" | "swift" | "rb" | "php" | "scala" | "r" | "lua"
        | "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" | "sql" | "json" | "jsonc"
        | "yaml" | "yml" | "toml" | "xml" | "ini" | "cfg" | "conf" | "env" | "css" | "scss"
        | "html" | "htm" | "vue" | "svelte" | "astro" | "zig" | "nim" | "dart" | "nix" | "tf"
        | "hcl" | "prisma" | "gleam" | "odin" | "sv" | "vhd" | "vhdl" | "csproj" | "sln"
        | "pem" | "crt" | "cer" | "diff" | "patch" | "just" | "mk" | "bazel" | "bzl" => {
            PreviewRoute {
                adapter_name: "syntax-rust",
                tier: PreviewTier::BuiltInRust,
                category: PreviewCategory::Code,
                detail: "Progressive syntax-highlighted text",
            }
        }
        // Known binaries
        "exe" | "dll" | "sys" | "msi" | "cpl" | "scr" | "com" | "ocx" => PreviewRoute {
            adapter_name: "shell-icon",
            tier: PreviewTier::OsShellFallback,
            category: PreviewCategory::Binary,
            detail: "Executable icon & shell metadata",
        },
        "so" | "dylib" | "wasm" | "bin" | "iso" | "img" | "class" | "pyc" | "pyd" | "o"
        | "lib" | "a" | "pak" | "dat" => PreviewRoute {
            adapter_name: "hex-inspect",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Binary,
            detail: "Binary header & hex inspector",
        },
        _ => PreviewRoute {
            adapter_name: "auto-text",
            tier: PreviewTier::BuiltInRust,
            category: PreviewCategory::Text,
            detail: "Progressive text / hex auto-detect",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_preview_route_new_formats() {
        assert_eq!(resolve_preview_route(Path::new("a.jxl")).adapter_name, "jxl-oxide");
        assert_eq!(resolve_preview_route(Path::new("a.cr3")).adapter_name, "raw-jpeg");
        assert_eq!(resolve_preview_route(Path::new("a.eml")).adapter_name, "eml-parser");
        assert_eq!(resolve_preview_route(Path::new("a.torrent")).adapter_name, "bencode");
        assert_eq!(resolve_preview_route(Path::new("a.obj")).adapter_name, "mesh-stats");
        assert_eq!(resolve_preview_route(Path::new("a.svg")).adapter_name, "resvg");
        assert_eq!(resolve_preview_route(Path::new("main.rs")).adapter_name, "syntax-rust");
        assert_eq!(resolve_preview_route(Path::new("Dockerfile")).adapter_name, "syntax-rust");
        assert_eq!(resolve_preview_route(Path::new("unknown.xyz")).adapter_name, "auto-text");
        let pdf = resolve_preview_route(Path::new("doc.pdf"));
        assert!(pdf.adapter_name == "pdf-render" || pdf.adapter_name == "pdfium");
        let vid = resolve_preview_route(Path::new("clip.mp4"));
        assert!(vid.adapter_name == "media-native" || vid.adapter_name == "ffmpeg");
    }
}
