//! Windows Native OCR service using `Windows.Media.Ocr.OcrEngine`.
//! Intended to be invoked on a background thread.

use std::path::Path;

#[cfg(windows)]
pub fn recognize_image_text(path: &Path) -> anyhow::Result<String> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::core::HSTRING;

    if !path.is_file() {
        anyhow::bail!("Image file not found: {}", path.display());
    }
    let abs = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let hpath = HSTRING::from(abs.to_string_lossy().as_ref());

    let file = StorageFile::GetFileFromPathAsync(&hpath)?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let bitmap = decoder.GetSoftwareBitmapAsync()?.join()?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let text = result.Text()?.to_string_lossy();
    Ok(text.trim().to_string())
}

#[cfg(not(windows))]
pub fn recognize_image_text(_path: &Path) -> anyhow::Result<String> {
    anyhow::bail!("OCR is only supported on Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ocr_missing_file_returns_err() {
        let res = recognize_image_text(Path::new("Z:\\nonexistent_ocr_image_12345.png"));
        assert!(res.is_err());
    }
}
