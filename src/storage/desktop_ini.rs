use std::fs;
use std::path::Path;

/// Lightweight parser for folder customization in `desktop.ini` (UTF-8 / UTF-16LE).
#[derive(Debug, Default, Clone)]
pub struct DesktopIni {
    pub background_image: Option<String>,
    pub background_opacity: Option<f32>,
}

impl DesktopIni {
    pub fn load(dir_path: &Path) -> Option<Self> {
        let ini_path = dir_path.join("desktop.ini");
        let bytes = fs::read(ini_path).ok()?;
        let text = if bytes.starts_with(&[0xFF, 0xFE]) {
            let u16s: Vec<u16> = bytes[2..]
                .as_chunks::<2>().0.iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&u16s)
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };

        let mut parsed = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("BackgroundImage") && !val.is_empty() {
                    parsed.background_image = Some(val.to_string());
                } else if key.eq_ignore_ascii_case("BackgroundOpacity")
                    && let Ok(op) = val.parse::<f32>() {
                        parsed.background_opacity = Some(op.clamp(0.0, 1.0));
                    }
            }
        }
        if parsed.background_image.is_some() || parsed.background_opacity.is_some() {
            Some(parsed)
        } else {
            None
        }
    }
}
