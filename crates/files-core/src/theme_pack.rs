//! Declarative Theme Packs (`theme.toml`) with zero-dependency TOML parsing/export.
//!
//! Supports user theme packs loaded from `~/.config/files-rs/themes/*.toml`
//! (or `%APPDATA%\files-rs\themes\*.toml`) plus 8 built-in presets.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Row density preset for declarative theme packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowDensity {
    Compact,
    #[default]
    Standard,
    Relaxed,
}

impl RowDensity {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "compact" => Self::Compact,
            "relaxed" => Self::Relaxed,
            _ => Self::Standard,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Relaxed => "relaxed",
        }
    }

    pub fn row_height_px(&self) -> f32 {
        match self {
            Self::Compact => 26.0,
            Self::Standard => 32.0,
            Self::Relaxed => 38.0,
        }
    }
}

/// A declarative theme pack loaded from or exported to `theme.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemePack {
    pub name: String,
    pub is_dark: bool,
    pub accent_hex: String,
    pub bg_main_hex: String,
    pub bg_sidebar_hex: String,
    pub bg_card_hex: String,
    pub text_primary_hex: String,
    pub text_secondary_hex: String,
    pub border_hex: String,
    pub corner_radius: f32,
    pub row_density: RowDensity,
}

impl Default for ThemePack {
    fn default() -> Self {
        builtin_theme_packs()
            .into_iter()
            .next()
            .expect("builtin_theme_packs is non-empty")
    }
}

/// Parse a `#RRGGBB` or `RRGGBB` hex color string into `0xRRGGBB`.
pub fn parse_hex_rgb(hex: &str) -> Option<u32> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 || !clean.is_ascii() {
        return None;
    }
    u32::from_str_radix(clean, 16).ok()
}

/// Serialize a [`ThemePack`] to clean, human-readable `theme.toml`.
pub fn export_theme_pack_toml(pack: &ThemePack) -> String {
    format!(
        r#"# files-rs declarative theme pack
name = "{name}"
is_dark = {is_dark}
accent_hex = "{accent_hex}"
bg_main_hex = "{bg_main_hex}"
bg_sidebar_hex = "{bg_sidebar_hex}"
bg_card_hex = "{bg_card_hex}"
text_primary_hex = "{text_primary_hex}"
text_secondary_hex = "{text_secondary_hex}"
border_hex = "{border_hex}"
corner_radius = {corner_radius:.1}
row_density = "{row_density}"
"#,
        name = pack.name.replace('"', "\\\""),
        is_dark = pack.is_dark,
        accent_hex = pack.accent_hex,
        bg_main_hex = pack.bg_main_hex,
        bg_sidebar_hex = pack.bg_sidebar_hex,
        bg_card_hex = pack.bg_card_hex,
        text_primary_hex = pack.text_primary_hex,
        text_secondary_hex = pack.text_secondary_hex,
        border_hex = pack.border_hex,
        corner_radius = pack.corner_radius,
        row_density = pack.row_density.as_str(),
    )
}

/// Parse a `theme.toml` string into a [`ThemePack`], filling missing keys from Fluent 11 defaults.
pub fn parse_theme_pack_toml(input: &str) -> Result<ThemePack, String> {
    let mut pack = ThemePack::default();
    let mut saw_name = false;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = strip_toml_comment_and_quotes(v.trim());
        match key {
            "name" => {
                if !val.is_empty() {
                    pack.name = val;
                    saw_name = true;
                }
            }
            "is_dark" => {
                pack.is_dark = match val.to_ascii_lowercase().as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("invalid boolean for is_dark: {val}")),
                };
            }
            "accent_hex" => pack.accent_hex = val,
            "bg_main_hex" => pack.bg_main_hex = val,
            "bg_sidebar_hex" => pack.bg_sidebar_hex = val,
            "bg_card_hex" => pack.bg_card_hex = val,
            "text_primary_hex" => pack.text_primary_hex = val,
            "text_secondary_hex" => pack.text_secondary_hex = val,
            "border_hex" => pack.border_hex = val,
            "corner_radius" => {
                pack.corner_radius = val
                    .parse::<f32>()
                    .map_err(|_| format!("invalid float for corner_radius: {val}"))?
                    .clamp(0.0, 24.0);
            }
            "row_density" => pack.row_density = RowDensity::from_str_lossy(&val),
            _ => {}
        }
    }

    if !saw_name {
        return Err("theme.toml is missing required `name` field".to_string());
    }
    Ok(pack)
}

fn strip_toml_comment_and_quotes(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            rest[..end].replace("\\\"", "\"")
        } else {
            rest.to_string()
        }
    } else if let Some(rest) = raw.strip_prefix('\'') {
        rest.split('\'').next().unwrap_or("").to_string()
    } else {
        raw.split('#').next().unwrap_or("").trim().to_string()
    }
}

/// The 8 built-in declarative theme packs.
pub fn builtin_theme_packs() -> Vec<ThemePack> {
    vec![
        ThemePack {
            name: "Fluent 11".to_string(),
            is_dark: true,
            accent_hex: "#60CDFF".to_string(),
            bg_main_hex: "#191919".to_string(),
            bg_sidebar_hex: "#202020".to_string(),
            bg_card_hex: "#262626".to_string(),
            text_primary_hex: "#FFFFFF".to_string(),
            text_secondary_hex: "#A0A0A0".to_string(),
            border_hex: "#FFFFFF".to_string(),
            corner_radius: 8.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "Mica Alt".to_string(),
            is_dark: true,
            accent_hex: "#60CDFF".to_string(),
            bg_main_hex: "#16181D".to_string(),
            bg_sidebar_hex: "#1C1F26".to_string(),
            bg_card_hex: "#242832".to_string(),
            text_primary_hex: "#F5F7FA".to_string(),
            text_secondary_hex: "#9AA4B2".to_string(),
            border_hex: "#323846".to_string(),
            corner_radius: 8.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "OLED Pure Black".to_string(),
            is_dark: true,
            accent_hex: "#4CC2FF".to_string(),
            bg_main_hex: "#000000".to_string(),
            bg_sidebar_hex: "#050505".to_string(),
            bg_card_hex: "#0F0F0F".to_string(),
            text_primary_hex: "#FFFFFF".to_string(),
            text_secondary_hex: "#9E9E9E".to_string(),
            border_hex: "#222222".to_string(),
            corner_radius: 6.0,
            row_density: RowDensity::Compact,
        },
        ThemePack {
            name: "Nord".to_string(),
            is_dark: true,
            accent_hex: "#88C0D0".to_string(),
            bg_main_hex: "#2E3440".to_string(),
            bg_sidebar_hex: "#272C36".to_string(),
            bg_card_hex: "#3B4252".to_string(),
            text_primary_hex: "#ECEFF4".to_string(),
            text_secondary_hex: "#D8DEE9".to_string(),
            border_hex: "#4C566A".to_string(),
            corner_radius: 8.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "Catppuccin Mocha".to_string(),
            is_dark: true,
            accent_hex: "#CBA6F7".to_string(),
            bg_main_hex: "#1E1E2E".to_string(),
            bg_sidebar_hex: "#181825".to_string(),
            bg_card_hex: "#313244".to_string(),
            text_primary_hex: "#CDD6F4".to_string(),
            text_secondary_hex: "#A6ADC8".to_string(),
            border_hex: "#45475A".to_string(),
            corner_radius: 10.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "Tokyo Night".to_string(),
            is_dark: true,
            accent_hex: "#7AA2F7".to_string(),
            bg_main_hex: "#1A1B26".to_string(),
            bg_sidebar_hex: "#16161E".to_string(),
            bg_card_hex: "#24283B".to_string(),
            text_primary_hex: "#C0CAF5".to_string(),
            text_secondary_hex: "#9AA5CE".to_string(),
            border_hex: "#414868".to_string(),
            corner_radius: 8.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "Solarized".to_string(),
            is_dark: true,
            accent_hex: "#268BD2".to_string(),
            bg_main_hex: "#002B36".to_string(),
            bg_sidebar_hex: "#073642".to_string(),
            bg_card_hex: "#0B3C49".to_string(),
            text_primary_hex: "#FDF6E3".to_string(),
            text_secondary_hex: "#93A1A1".to_string(),
            border_hex: "#586E75".to_string(),
            corner_radius: 6.0,
            row_density: RowDensity::Standard,
        },
        ThemePack {
            name: "Aero Glass".to_string(),
            is_dark: false,
            accent_hex: "#0078D4".to_string(),
            bg_main_hex: "#E8F1FA".to_string(),
            bg_sidebar_hex: "#D9E8F6".to_string(),
            bg_card_hex: "#F4F8FD".to_string(),
            text_primary_hex: "#102030".to_string(),
            text_secondary_hex: "#4A6075".to_string(),
            border_hex: "#B5CEE6".to_string(),
            corner_radius: 10.0,
            row_density: RowDensity::Relaxed,
        },
    ]
}

/// Find a built-in theme pack by name (case-insensitive).
pub fn find_builtin_theme_pack(name: &str) -> Option<ThemePack> {
    builtin_theme_packs()
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// Load all valid `*.toml` user theme packs from `dir`. Missing directories return an empty Vec.
pub fn load_user_theme_packs(dir: &Path) -> Vec<ThemePack> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut packs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(pack) = parse_theme_pack_toml(&text)
        {
            packs.push(pack);
        }
    }
    packs.sort_by(|a, b| a.name.cmp(&b.name));
    packs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_theme_packs_contains_all_eight() {
        let packs = builtin_theme_packs();
        assert_eq!(packs.len(), 8);
        for name in [
            "Fluent 11",
            "Mica Alt",
            "OLED Pure Black",
            "Nord",
            "Catppuccin Mocha",
            "Tokyo Night",
            "Solarized",
            "Aero Glass",
        ] {
            let p = find_builtin_theme_pack(name).expect(name);
            assert!(parse_hex_rgb(&p.accent_hex).is_some(), "bad accent in {name}");
            assert!(parse_hex_rgb(&p.bg_main_hex).is_some(), "bad bg in {name}");
        }
    }

    #[test]
    fn test_theme_pack_toml_roundtrip() {
        let nord = find_builtin_theme_pack("Nord").unwrap();
        let toml = export_theme_pack_toml(&nord);
        let parsed = parse_theme_pack_toml(&toml).unwrap();
        assert_eq!(parsed, nord);
    }

    #[test]
    fn test_parse_missing_name_errors() {
        assert!(parse_theme_pack_toml("is_dark = true\naccent_hex = \"#FFFFFF\"").is_err());
    }
}
