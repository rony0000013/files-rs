//! Built-in format converter for images, SVGs, and ZIP archives.

use crate::core::transfer::unique_dest;
use anyhow::Context;
use image::ImageFormat;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvertTarget {
    Png,
    Jpeg,
    Webp,
    Bmp,
    Gif,
    Tiff,
    Ico,
    Zip,
}

impl ConvertTarget {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Gif => "gif",
            Self::Tiff => "tiff",
            Self::Ico => "ico",
            Self::Zip => "zip",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Png => "PNG Image",
            Self::Jpeg => "JPEG Image",
            Self::Webp => "WebP Image",
            Self::Bmp => "BMP Image",
            Self::Gif => "GIF Image",
            Self::Tiff => "TIFF Image",
            Self::Ico => "Windows Icon (.ico)",
            Self::Zip => "ZIP Archive",
        }
    }

    fn image_format(&self) -> Option<ImageFormat> {
        match self {
            Self::Png => Some(ImageFormat::Png),
            Self::Jpeg => Some(ImageFormat::Jpeg),
            Self::Webp => Some(ImageFormat::WebP),
            Self::Bmp => Some(ImageFormat::Bmp),
            Self::Gif => Some(ImageFormat::Gif),
            Self::Tiff => Some(ImageFormat::Tiff),
            Self::Ico => Some(ImageFormat::Ico),
            Self::Zip => None,
        }
    }
}

const IMAGE_TARGETS: &[ConvertTarget] = &[
    ConvertTarget::Png,
    ConvertTarget::Jpeg,
    ConvertTarget::Webp,
    ConvertTarget::Bmp,
    ConvertTarget::Gif,
    ConvertTarget::Tiff,
    ConvertTarget::Ico,
];

pub fn available_targets_for(path: &Path) -> Vec<ConvertTarget> {
    if path.is_dir() {
        return vec![ConvertTarget::Zip];
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let is_image = matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "gif"
            | "tiff"
            | "tif"
            | "ico"
            | "tga"
            | "pnm"
            | "svg"
    );
    if is_image {
        IMAGE_TARGETS
            .iter()
            .copied()
            .filter(|t| {
                let target_ext = t.extension();
                !(ext == target_ext || (ext == "jpeg" && target_ext == "jpg") || (ext == "tif" && target_ext == "tiff"))
            })
            .collect()
    } else {
        Vec::new()
    }
}

pub fn convert_file(src: &Path, target: ConvertTarget) -> anyhow::Result<PathBuf> {
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("converted");
    let out = unique_dest(parent.join(format!("{stem}.{}", target.extension())));

    if target == ConvertTarget::Zip {
        write_zip(src, &out)?;
        return Ok(out);
    }

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let dyn_img = if ext == "svg" {
        rasterize_svg(src)?
    } else {
        image::open(src).with_context(|| format!("open image {}", src.display()))?
    };

    let fmt = target
        .image_format()
        .ok_or_else(|| anyhow::anyhow!("unsupported target"))?;

    match target {
        ConvertTarget::Jpeg => {
            dyn_img
                .to_rgb8()
                .save_with_format(&out, fmt)
                .with_context(|| format!("save jpeg {}", out.display()))?;
        }
        ConvertTarget::Ico => {
            let resized = if dyn_img.width() > 256 || dyn_img.height() > 256 {
                dyn_img.thumbnail(256, 256)
            } else {
                dyn_img
            };
            resized
                .to_rgba8()
                .save_with_format(&out, fmt)
                .with_context(|| format!("save ico {}", out.display()))?;
        }
        _ => {
            dyn_img
                .save_with_format(&out, fmt)
                .with_context(|| format!("save {}", out.display()))?;
        }
    }

    Ok(out)
}

fn rasterize_svg(src: &Path) -> anyhow::Result<image::DynamicImage> {
    let data = std::fs::read(src)?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())
        .map_err(|e| anyhow::anyhow!("svg parse: {e}"))?;
    let sz = tree.size();
    let w = (sz.width().round() as u32).clamp(1, 2048);
    let h = (sz.height().round() as u32).clamp(1, 2048);
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(w, h).ok_or_else(|| anyhow::anyhow!("pixmap alloc"))?;
    let sx = w as f32 / sz.width().max(1.0);
    let sy = h as f32 / sz.height().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );
    let rgba = image::RgbaImage::from_raw(w, h, pixmap.take())
        .ok_or_else(|| anyhow::anyhow!("rgba buffer"))?;
    Ok(image::DynamicImage::ImageRgba8(rgba))
}

fn write_zip(src: &Path, dst: &Path) -> anyhow::Result<()> {
    let file = std::fs::File::create(dst)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    if src.is_file() {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        zip.start_file(name, options)?;
        let mut f = std::fs::File::open(src)?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            zip.write_all(&buf[..n])?;
        }
    } else if src.is_dir() {
        let base = src.parent().unwrap_or(src);
        for entry in walkdir::WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            let rel = p.strip_prefix(base).unwrap_or(p);
            let name = rel.to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                let _ = zip.add_directory(format!("{name}/"), options);
            } else if p.is_file() {
                zip.start_file(name, options)?;
                let mut f = std::fs::File::open(p)?;
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    zip.write_all(&buf[..n])?;
                }
            }
        }
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_available_targets_for_image_and_svg() {
        let png_targets = available_targets_for(Path::new("photo.png"));
        assert!(!png_targets.contains(&ConvertTarget::Png));
        assert!(png_targets.contains(&ConvertTarget::Jpeg));
        assert!(png_targets.contains(&ConvertTarget::Webp));

        let svg_targets = available_targets_for(Path::new("icon.svg"));
        assert!(svg_targets.contains(&ConvertTarget::Png));
        assert!(svg_targets.contains(&ConvertTarget::Ico));
    }

    #[test]
    fn test_convert_png_to_jpeg_and_bmp() {
        let dir = TempDir::new().unwrap();
        let src = dir.path().join("sample.png");
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        img.save(&src).unwrap();

        let jpg_out = convert_file(&src, ConvertTarget::Jpeg).unwrap();
        assert!(jpg_out.is_file());
        assert_eq!(jpg_out.extension().and_then(|e| e.to_str()), Some("jpg"));

        let bmp_out = convert_file(&src, ConvertTarget::Bmp).unwrap();
        assert!(bmp_out.is_file());
        assert_eq!(bmp_out.extension().and_then(|e| e.to_str()), Some("bmp"));
    }
}
