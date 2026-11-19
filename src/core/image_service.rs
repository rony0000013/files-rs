//! Image processing service for lossless JPEG rotation.

use crate::core::path_util::FilesPath;
use anyhow::{anyhow, Result};
use std::path::Path;

/// Rotation direction for image rotation operations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationDirection {
    Right, // 90 degrees clockwise
    Left,  // 90 degrees counter-clockwise
}

impl std::fmt::Display for RotationDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RotationDirection::Right => write!(f, "Right"),
            RotationDirection::Left => write!(f, "Left"),
        }
    }
}

/// Result of an image rotation operation
#[derive(Debug, Clone, PartialEq)]
pub struct RotationResult {
    pub original_path: FilesPath,
    pub rotated_path: FilesPath,
    pub degrees: i32,
}

/// Image processing service for rotation and other operations
#[derive(Default)]
pub struct ImageService;

impl ImageService {
    pub fn new() -> Self {
        Self
    }

    /// Rotate an image by 90 degrees (lossless for JPEG)
    pub fn rotate_image(
        &self,
        path: &FilesPath,
        direction: RotationDirection,
    ) -> Result<RotationResult> {
        if !Self::is_supported_image(path.as_path()) {
            return Err(anyhow!("Unsupported image format"));
        }

        let degrees = match direction {
            RotationDirection::Right => 90,
            RotationDirection::Left => -90,
        };

        Self::do_rotate(path, direction)?;

        Ok(RotationResult {
            original_path: path.clone(),
            rotated_path: path.clone(),
            degrees,
        })
    }

    /// Auto-rotate image based on EXIF orientation
    pub fn auto_rotate_by_exif(&self, path: &FilesPath) -> Result<Option<RotationResult>> {
        if !Self::is_jpeg(path.as_path()) {
            return Ok(None);
        }

        match Self::get_exif_orientation(path.as_path())? {
            Some(1) | None => Ok(None),
            Some(3) => {
                Self::do_rotate_degrees(path, 180)?;
                Ok(Some(RotationResult {
                    original_path: path.clone(),
                    rotated_path: path.clone(),
                    degrees: 180,
                }))
            }
            Some(6) => self.rotate_image(path, RotationDirection::Right).map(Some),
            Some(8) => self.rotate_image(path, RotationDirection::Left).map(Some),
            _ => Ok(None),
        }
    }

    /// Check if an image is a JPEG
    pub fn is_jpeg(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
            .unwrap_or(false)
    }

    /// Check if a path points to a supported image format
    pub fn is_supported_image(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                matches!(
                    e.to_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "bmp" | "gif" | "tiff" | "webp"
                )
            })
            .unwrap_or(false)
    }

    /// Get the EXIF orientation tag value
    pub fn get_exif_orientation(path: &Path) -> Result<Option<u32>> {
        if !path.exists() {
            return Ok(None);
        }
        let Ok(exif) = rexif::parse_file(path) else {
            return Ok(None);
        };
        for entry in exif.entries {
            if entry.tag == rexif::ExifTag::Orientation
                && let Some(val) = entry.value.to_i64(0) {
                    return Ok(u32::try_from(val).ok());
                }
        }
        Ok(None)
    }

    fn do_rotate(path: &FilesPath, direction: RotationDirection) -> Result<()> {
        let degrees = match direction {
            RotationDirection::Right => 90,
            RotationDirection::Left => 270,
        };
        Self::do_rotate_degrees(path, degrees)
    }

    fn do_rotate_degrees(path: &FilesPath, degrees: i32) -> Result<()> {
        let img = image::open(path.as_path())
            .map_err(|e| anyhow!("Failed to open image {}: {}", path.as_path().display(), e))?;
        let rotated = match degrees {
            90 => img.rotate90(),
            180 => img.rotate180(),
            270 | -90 => img.rotate270(),
            _ => img,
        };
        let format = image::ImageFormat::from_path(path.as_path())
            .map_err(|e| anyhow!("Unsupported image output format: {}", e))?;
        let parent = path
            .as_path()
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file_name = path
            .as_path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("rotated");
        let temp_path = parent.join(format!(".{}.{}.rot.tmp", file_name, std::process::id()));
        rotated
            .save_with_format(&temp_path, format)
            .map_err(|e| {
                let _ = std::fs::remove_file(&temp_path);
                anyhow!("Failed to save rotated image: {}", e)
            })?;
        std::fs::rename(&temp_path, path.as_path()).map_err(|e| {
            let _ = std::fs::remove_file(&temp_path);
            anyhow!("Failed to replace rotated image: {}", e)
        })?;
        tracing::info!("Image rotation completed ({} deg)", degrees);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_rotation_direction_display() {
        assert_eq!(format!("{}", RotationDirection::Right), "Right");
        assert_eq!(format!("{}", RotationDirection::Left), "Left");
    }

    #[test]
    fn test_rotation_result_debug() {
        let result = RotationResult {
            original_path: FilesPath::new("test.jpg"),
            rotated_path: FilesPath::new("test.jpg"),
            degrees: 90,
        };
        assert!(format!("{:?}", result).contains("RotationResult"));
    }

    #[test]
    fn test_is_jpeg() {
        assert!(ImageService::is_jpeg(Path::new("photo.jpg")));
        assert!(ImageService::is_jpeg(Path::new("photo.jpeg")));
        assert!(ImageService::is_jpeg(Path::new("photo.JPG")));
        assert!(!ImageService::is_jpeg(Path::new("image.png")));
    }

    #[test]
    fn test_is_supported_image() {
        assert!(ImageService::is_supported_image(Path::new("photo.jpg")));
        assert!(ImageService::is_supported_image(Path::new("image.png")));
        assert!(ImageService::is_supported_image(Path::new("image.bmp")));
        assert!(ImageService::is_supported_image(Path::new("animation.gif")));
        assert!(!ImageService::is_supported_image(Path::new("document.pdf")));
        assert!(!ImageService::is_supported_image(Path::new("noextension")));
    }

    #[test]
    fn test_service_creation() {
        let _service = ImageService::new();
        let _default = ImageService;
    }

    #[test]
    fn test_get_exif_orientation() {
        let result = ImageService::get_exif_orientation(Path::new("test.jpg"));
        assert!(result.is_ok());
        assert!(result.unwrap().is_none());
    }

    #[test]
    fn test_rotate_unsupported_format() {
        let temp_dir = TempDir::new().unwrap();
        let image_path = temp_dir.path().join("test.pdf");
        std::fs::write(&image_path, b"pdf content").unwrap();

        let path = FilesPath::new(image_path.to_str().unwrap());
        let service = ImageService::new();
        let result = service.rotate_image(&path, RotationDirection::Right);
        assert!(result.is_err());
    }

    #[test]
    fn test_rotate_jpeg_platform_behavior() {
        let temp_dir = TempDir::new().unwrap();
        let image_path = temp_dir.path().join("test.jpg");
        let img = image::RgbImage::new(4, 2);
        img.save(&image_path).unwrap();

        let path = FilesPath::new(image_path.to_str().unwrap());
        let service = ImageService::new();
        let result = service.rotate_image(&path, RotationDirection::Right);
        assert!(result.is_ok());

        let rotated = image::open(&image_path).unwrap();
        assert_eq!((rotated.width(), rotated.height()), (2, 4));
    }

    #[test]
    fn test_auto_rotate_by_exif_returns_none_for_png() {
        let temp_dir = TempDir::new().unwrap();
        let image_path = temp_dir.path().join("test.png");
        let img = image::RgbImage::new(2, 2);
        img.save(&image_path).unwrap();

        let path = FilesPath::new(image_path.to_str().unwrap());
        let service = ImageService::new();
        let result = service.auto_rotate_by_exif(&path);
        assert!(result.is_ok());
        assert!(result.unwrap().is_none());
    }

    #[test]
    fn test_rotate_left() {
        let temp_dir = TempDir::new().unwrap();
        let image_path = temp_dir.path().join("test.png");
        let img = image::RgbImage::new(4, 2);
        img.save(&image_path).unwrap();

        let path = FilesPath::new(image_path.to_str().unwrap());
        let service = ImageService::new();
        let result = service.rotate_image(&path, RotationDirection::Left);
        assert!(result.is_ok());

        let rotated = image::open(&image_path).unwrap();
        assert_eq!((rotated.width(), rotated.height()), (2, 4));
    }
}
