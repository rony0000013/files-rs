//! UI Constants for cohesive design and easy maintenance.
//! Aligned with Files Community (WinUI 3) design specifications.

pub struct UiConstants;

impl UiConstants {
    // ─────────────────────────────────────────────────────────────────────────────
    // COLORS — Backgrounds (Layered for Windows 11 Mica / Mica Alt)
    // ─────────────────────────────────────────────────────────────────────────────

    /// Mica recipe (dark): DWM / `wallpaper_mica` draws blurred-wallpaper Mica behind the window;
    /// `AppBackground` applies the `MicaBaseAlt` tint (`BG_MAIN_MICA_ALT_RGBA` / `BG_MICA_ROOT_RGBA`),
    /// and all surfaces above it use WinUI 3 (`App.xaml` Dark theme) translucent white-alpha layers
    /// so the Unibody shell and floating cards let Mica shine through seamlessly.
    pub const BG_MICA_ROOT_RGBA: u32 = 0x1F1F1FA6;
    /// TabBar / titlebar strip (`App.Theme.BackgroundBrush` = `Transparent` over Mica Alt base)
    pub const BG_MICA_CHROME_RGBA: u32 = 0x00000000;
    /// Unibody shell layer (`LayerOnMicaBaseAltFillColorDefault` = `#FFFFFF0A`)
    /// Shared identically by Selected Tab, NavigationToolbar (AddressBar), and SidebarView pane background.
    pub const BG_UNIBODY_LAYER_RGBA: u32 = 0xFFFFFF0A;
    /// Primary FileArea floating card (`App.Theme.FileArea.BackgroundBrush` = `CardBackgroundFillColorDefault` `#FFFFFF0D`)
    pub const BG_MICA_CONTENT_RGBA: u32 = 0xFFFFFF0D;
    /// Primary FileArea floating card (`CardBackgroundFillColorDefault` `#FFFFFF0D`)
    pub const BG_MAIN_RGBA: u32 = 0xFFFFFF0D;
    pub const BG_MAIN_MICA_ALT_RGBA: u32 = 0x161616D4;
    pub const BG_MAIN_RGB: u32 = 0x191919;

    /// Sidebar background (`App.Theme.Sidebar.BackgroundBrush` = `LayerOnMicaBaseAltFillColorDefault` `#FFFFFF0A`)
    pub const BG_SIDEBAR_RGBA: u32 = 0xFFFFFF0A;
    pub const BG_SIDEBAR_RGB: u32 = 0x202020;

    /// Dialog background (Acrylic / Elevated Flyout surface)
    pub const BG_DIALOG_RGB: u32 = 0x2B2B2B;
    pub const BG_DIALOG_RGBA: u32 = 0x2B2B2BF2;

    /// Menus & Flyouts (Sort, Group, Context, Layout, Selection, Tooltips) Acrylic / Mica darkish tint
    /// Alpha 0xF0 = 240/255 = 94.1% opacity: darkish acrylic Mica tint preserving wallpaper reflection.
    pub const BG_FLYOUT_MICA_RGBA: u32 = 0x202020F0;
    pub const BG_FLYOUT_MICA_RGB: u32 = 0x202020;

    /// Tab Bar background (`App.Theme.BackgroundBrush` = `Transparent` over Mica titlebar)
    pub const BG_TAB_BAR_RGBA: u32 = 0x00000000;

    /// Navigation / Breadcrumb Bar background (`App.Theme.AddressBar.BackgroundBrush` = `LayerOnMicaBaseAltFillColorDefault` `#FFFFFF0A`)
    pub const BG_NAV_BAR_RGBA: u32 = 0xFFFFFF0A;
    pub const BG_NAV_BAR_RGB: u32 = 0x202020;

    /// Toolbar & InfoPane floating card background (`App.Theme.Toolbar.BackgroundBrush` = `CardBackgroundFillColorSecondary` `#FFFFFF08`)
    pub const BG_TOOLBAR_RGBA: u32 = 0xFFFFFF08;
    pub const BG_TOOLBAR_RGB: u32 = 0x282828;

    /// Status bar background (transparent inside ModernShellPage card)
    pub const BG_STATUS_BAR_RGBA: u32 = 0x00000000;

    /// Omnibar / Breadcrumb pill (`ControlFillColorDefaultBrush` = `#FFFFFF0F`)
    pub const BG_BREADCRUMB_RGBA: u32 = 0xFFFFFF0F;
    /// Omnibar unfocused stroke (`CircleElevationBorderBrush` = `#FFFFFF18`)
    pub const BORDER_OMNIBAR_RGBA: u32 = 0xFFFFFF18;

    /// Inactive pane dimming (`CardBackgroundFillColorSecondary`)
    pub const BG_INACTIVE_PANE_RGBA: u32 = 0xFFFFFF06;

    /// Item hover: SubtleFillColorSecondary (~6% white)
    pub const BG_ITEM_HOVER_RGBA: u32 = 0xFFFFFF0F;

    /// Item selected: SubtleFillColorTertiary (~9.4% white)
    pub const BG_ITEM_SELECTED_RGBA: u32 = 0xFFFFFF18;

    /// Item selected+hover
    pub const BG_ITEM_SELECTED_HOVER_RGBA: u32 = 0xFFFFFF25;

    /// Badge background (~20% white)
    pub const BG_BADGE_RGBA: u32 = 0xFFFFFF33;

    /// Transparent fallback
    pub const BG_TRANSPARENT_RGBA: u32 = 0x00000000;

    // ─────────────────────────────────────────────────────────────────────────────
    // COLORS — Accent & State
    // ─────────────────────────────────────────────────────────────────────────────

    /// Files-community blue accent (#0078D4 / #005FB8), fully opaque
    pub const ACCENT_RGBA: u32 = 0x0078D4FF;
    pub const ACCENT_COLOR_RGB: u32 = 0x0078D4;
    pub const DANGER_RGBA: u32 = 0xFF99A4FF;
    pub const SYSTEM_FILL_COLOR_CRITICAL_RGB: u32 = 0xC42B1C;

    // ─────────────────────────────────────────────────────────────────────────────
    // COLORS — Text (WinUI 3 Semantic)
    // ─────────────────────────────────────────────────────────────────────────────

    /// ~89% white (WinUI3 TextFillColorPrimary)
    pub const TEXT_PRIMARY_RGBA: u32 = 0xFFFFFFE4;
    /// ~62% white (WinUI3 TextFillColorSecondary)
    pub const TEXT_SECONDARY_RGBA: u32 = 0xFFFFFF9D;
    /// ~36% white (WinUI3 TextFillColorTertiary/Disabled)
    pub const TEXT_MUTED_RGBA: u32 = 0xFFFFFF5C;
    pub const TEXT_PRIMARY_RGB: u32 = 0xFFFFFF;
    pub const TEXT_SECONDARY_RGB: u32 = 0x9D9D9D;
    pub const TEXT_MUTED_RGB: u32 = 0x5C5C5C;

    // ─────────────────────────────────────────────────────────────────────────────
    // Borders & Dividers (WinUI 3 Fluent 1px Strokes)
    // ─────────────────────────────────────────────────────────────────────────────

    /// Subtle 1px card border stroke (#FFFFFF0F on dark mode)
    pub const CARD_STROKE_RGBA: u32 = 0xFFFFFF0F;
    /// Flyout/menu surface border stroke (slightly stronger than card stroke)
    pub const SURFACE_STROKE_FLYOUT_RGBA: u32 = 0xFFFFFF1F;
    /// ~8% white divider (DividerStrokeColorDefault)
    pub const DIVIDER_RGBA: u32 = 0xFFFFFF15;
    pub const DIVIDER_RGB: u32 = 0x333333;
    /// ~7% white control stroke (ControlStrokeColorDefault)
    pub const STROKE_RGBA: u32 = 0xFFFFFF12;
    pub const STROKE_RGB: u32 = 0x404040;

    // ─────────────────────────────────────────────────────────────────────────────
    // LAYOUT — Dimensions
    // ─────────────────────────────────────────────────────────────────────────────

    pub const SIDEBAR_WIDTH_RAW: f64 = 256.0;
    pub const SIDEBAR_WIDTH_COLLAPSED_RAW: f64 = 48.0;
    pub const SIDEBAR_WIDTH_MIN_RAW: f64 = 180.0;
    pub const SIDEBAR_WIDTH_MAX_RAW: f64 = 500.0;
    pub const ITEM_HEIGHT_RAW: f64 = 32.0;
    pub const SECTION_HEADER_HEIGHT_RAW: f64 = 28.0;
    pub const TAB_BAR_HEIGHT: f64 = 40.0;
    pub const TOOLBAR_HEIGHT: f64 = 40.0;
    pub const NAV_BAR_HEIGHT: f64 = 48.0;
    pub const STATUS_BAR_HEIGHT_RAW: f64 = 32.0;
    pub const GRID_ITEM_HEIGHT: f64 = 130.0;
    pub const GRID_GAP_RAW: f64 = 8.0;
    pub const GRID_ITEM_SIZE: f64 = 120.0;
    pub const GRID_ICON_SIZE: f64 = 72.0;
    pub const SPLITTER_WIDTH_RAW: f64 = 4.0;

    // ─────────────────────────────────────────────────────────────────────────────
    // TYPOGRAPHY & SPACING
    // ─────────────────────────────────────────────────────────────────────────────

    pub const FONT_MAIN: &'static str = "Segoe UI Variable Text";
    pub const FONT_FAMILY_DEFAULT: &'static str = "Segoe UI Variable Text";
    pub const FONT_ICONS: &'static str = "Segoe Fluent Icons";
    pub const FONT_MDL2: &'static str = "Segoe Fluent Icons";

    pub const ITEM_FONT_SIZE_RAW: f64 = 13.0;
    pub const SECTION_HEADER_FONT_SIZE_RAW: f64 = 11.0;
    pub const TEXT_SIZE_STATUS_BAR: f64 = 12.0;
    pub const PADDING_BASE: f64 = 12.0;
    pub const PADDING_LARGE_RAW: f64 = 16.0;
    pub const PADDING_MEDIUM_RAW: f64 = 8.0;
    pub const PADDING_SMALL_RAW: f64 = 4.0;
    pub const BORDER_RADIUS_SMALL_RAW: f64 = 4.0;

    pub const ICON_SIZE_RAW: f64 = 24.0;
    pub const ICON_SIZE_MEDIUM: f64 = 16.0;
    pub const ICON_SIZE_SIDEBAR: f64 = 16.0;
    pub const ICON_SIZE_SMALL: f64 = 16.0;
    pub const ICON_SIZE_LARGE: f64 = 64.0;
    pub const ICON_SIZE_FILE_LIST: f64 = 24.0;
    pub const NAV_BTN_WIDTH: f64 = 36.0;
    pub const NAV_BTN_HEIGHT: f64 = 32.0;

    pub const SELECTED_BORDER_WIDTH: f64 = 3.0;
}

/// Live theme & color palette resolved from `AppearanceConfig` (`theme` + `theme_preset`).
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub is_high_contrast: bool,
    pub bg_main_rgb: u32,
    pub bg_mica_root_rgba: u32,
    pub bg_mica_alt_rgba: u32,
    pub bg_sidebar_rgba: u32,
    pub bg_content_rgba: u32,
    pub bg_card_rgba: u32,
    pub bg_dialog_rgb: u32,
    pub bg_flyout_rgba: u32,
    pub bg_hover_rgba: u32,
    pub bg_selected_rgba: u32,
    pub text_primary_rgba: u32,
    pub text_secondary_rgba: u32,
    pub text_muted_rgba: u32,
    pub text_primary_rgb: u32,
    pub accent_rgb: u32,
    pub accent_rgba: u32,
    pub accent_light_rgb: u32,
    pub card_stroke_rgba: u32,
    pub divider_rgba: u32,
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self::from_appearance(&crate::config::config::AppearanceConfig::default())
    }
}

impl ThemePalette {
    fn global_lock() -> &'static std::sync::RwLock<ThemePalette> {
        static PALETTE: std::sync::OnceLock<std::sync::RwLock<ThemePalette>> =
            std::sync::OnceLock::new();
        PALETTE.get_or_init(|| std::sync::RwLock::new(ThemePalette::default()))
    }

    pub fn current() -> ThemePalette {
        *Self::global_lock()
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn apply_from_appearance(appearance: &crate::config::config::AppearanceConfig) {
        let next = Self::from_appearance(appearance);
        if let Ok(mut guard) = Self::global_lock().write() {
            *guard = next;
        }
    }

    #[cfg(windows)]
    fn system_prefers_light() -> bool {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) =
            hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
            && let Ok(val) = key.get_value::<u32, _>("AppsUseLightTheme")
        {
            return val != 0;
        }
        false
    }

    #[cfg(not(windows))]
    fn system_prefers_light() -> bool {
        false
    }

    /// Parse a `#RRGGBB` or `RRGGBB` hex string into a `0xRRGGBB` `u32`.
    pub fn parse_hex_rgb(s: &str) -> Option<u32> {
        let trimmed = s.trim().trim_start_matches('#');
        if trimmed.len() != 6 {
            return None;
        }
        u32::from_str_radix(trimmed, 16).ok()
    }

    pub fn from_appearance(appearance: &crate::config::config::AppearanceConfig) -> Self {
        let is_high_contrast = appearance.theme == "high_contrast";
        let is_light = match appearance.theme.as_str() {
            "light" => true,
            "dark" | "high_contrast" => false,
            _ => Self::system_prefers_light(),
        };

        let (mut preset_dark_bg, mut preset_accent, mut preset_accent_light) =
            if let Some(pack) = files_core::theme_pack::find_builtin_theme_pack(
                &appearance.theme_preset,
            )
            .or_else(|| {
                let themes_dir = crate::config::config::AppConfig::config_path()
                    .parent()
                    .map(|p| p.join("themes"))?;
                files_core::theme_pack::load_user_theme_packs(&themes_dir)
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&appearance.theme_preset))
            }) {
                let bg = Self::parse_hex_rgb(&pack.bg_main_hex).unwrap_or(0x191919);
                let accent = Self::parse_hex_rgb(&pack.accent_hex).unwrap_or(0x0078D4);
                (bg, accent, accent)
            } else {
                match appearance.theme_preset.as_str() {
                    "Cool Blue" => (0x132235u32, 0x3B9EFFu32, 0x70B8FFu32),
                    "Emerald" => (0x132A22u32, 0x10B981u32, 0x34D399u32),
                    "Amethyst" => (0x241734u32, 0xA855F7u32, 0xC084FCu32),
                    "Sunset Gold" => (0x2B2114u32, 0xF59E0Bu32, 0xFBBF24u32),
                    "Crimson" => (0x2D161Bu32, 0xEF4444u32, 0xF87171u32),
                    "Slate" => (0x1E242Bu32, 0x64748Bu32, 0x94A3B8u32),
                    _ => (0x191919u32, 0x0078D4u32, 0x60CDFFu32),
                }
            };

        if let Some(hex) = appearance.custom_accent_hex.as_deref().and_then(Self::parse_hex_rgb) {
            preset_accent = hex;
            preset_accent_light = hex;
        }
        if let Some(hex) = appearance.custom_surface_hex.as_deref().and_then(Self::parse_hex_rgb) {
            preset_dark_bg = hex;
        }

        let tint = appearance.mica_tint_strength.clamp(0.0, 1.0);
        let is_acrylic = appearance.backdrop_material.eq_ignore_ascii_case("acrylic");
        let root_alpha = if is_acrylic {
            ((0.35 + tint * 0.45) * 255.0).round().clamp(40.0, 235.0) as u32
        } else {
            ((0.40 + tint * 0.52) * 255.0).round().clamp(50.0, 245.0) as u32
        };
        let alt_alpha = if is_acrylic {
            ((0.42 + tint * 0.48) * 255.0).round().clamp(55.0, 242.0) as u32
        } else {
            ((0.52 + tint * 0.44) * 255.0).round().clamp(70.0, 250.0) as u32
        };
        let border_alpha = (appearance.card_border_opacity.clamp(0.0, 0.25) * 255.0).round() as u32;

        if is_high_contrast {
            return Self {
                is_dark: true,
                is_high_contrast: true,
                bg_main_rgb: 0x000000,
                bg_mica_root_rgba: 0x000000FF,
                bg_mica_alt_rgba: 0x000000FF,
                bg_sidebar_rgba: 0x000000FF,
                bg_content_rgba: 0x000000FF,
                bg_card_rgba: 0x0A0A0AFF,
                bg_dialog_rgb: 0x000000,
                bg_flyout_rgba: 0x000000FF,
                bg_hover_rgba: 0xFFFFFF28,
                bg_selected_rgba: 0x1AEBFF44,
                text_primary_rgba: 0xFFFFFFFF,
                text_secondary_rgba: 0xE0E0E0FF,
                text_muted_rgba: 0xB0B0B0FF,
                text_primary_rgb: 0xFFFFFF,
                accent_rgb: 0x1AEBFF,
                accent_rgba: 0x1AEBFF << 8 | 0xFF,
                accent_light_rgb: 0x1AEBFF,
                card_stroke_rgba: 0xFFFFFFFF,
                divider_rgba: 0xFFFFFFFF,
            };
        }

        if is_light {
            let light_tint = match appearance.theme_preset.as_str() {
                "Cool Blue" => 0xEAF3FCu32,
                "Emerald" => 0xE9F7F1u32,
                "Amethyst" => 0xF3ECFCu32,
                "Sunset Gold" => 0xFCF4E8u32,
                "Crimson" => 0xFCECEEu32,
                "Slate" => 0xEDF0F4u32,
                _ => 0xF3F3F3u32,
            };
            return Self {
                is_dark: false,
                is_high_contrast: false,
                bg_main_rgb: light_tint,
                bg_mica_root_rgba: (light_tint << 8) | 0xD8,
                bg_mica_alt_rgba: (light_tint << 8) | 0xE0,
                bg_sidebar_rgba: 0x00000008,
                bg_content_rgba: 0xFFFFFFB8,
                bg_card_rgba: 0xFFFFFFCC,
                bg_dialog_rgb: 0xF7F7F7,
                bg_flyout_rgba: 0xF9F9F9F5,
                bg_hover_rgba: 0x0000000F,
                bg_selected_rgba: 0x00000018,
                text_primary_rgba: 0x1A1A1AE8,
                text_secondary_rgba: 0x4A4A4AE0,
                text_muted_rgba: 0x6E6E6ECC,
                text_primary_rgb: 0x1A1A1A,
                accent_rgb: preset_accent,
                accent_rgba: (preset_accent << 8) | 0xFF,
                accent_light_rgb: preset_accent,
                card_stroke_rgba: 0x00000018,
                divider_rgba: 0x00000014,
            };
        }

        let custom_sidebar_rgba = appearance
            .custom_sidebar_hex
            .as_deref()
            .and_then(Self::parse_hex_rgb)
            .map(|rgb| (rgb << 8) | 0xA8);

        Self {
            is_dark: true,
            is_high_contrast: false,
            bg_main_rgb: preset_dark_bg,
            bg_mica_root_rgba: (preset_dark_bg << 8) | root_alpha,
            bg_mica_alt_rgba: (preset_dark_bg << 8) | alt_alpha,
            bg_sidebar_rgba: custom_sidebar_rgba.unwrap_or(UiConstants::BG_SIDEBAR_RGBA),
            bg_content_rgba: UiConstants::BG_MICA_CONTENT_RGBA,
            bg_card_rgba: 0xFFFFFF09,
            bg_dialog_rgb: UiConstants::BG_DIALOG_RGB,
            bg_flyout_rgba: UiConstants::BG_FLYOUT_MICA_RGBA,
            bg_hover_rgba: UiConstants::BG_ITEM_HOVER_RGBA,
            bg_selected_rgba: UiConstants::BG_ITEM_SELECTED_RGBA,
            text_primary_rgba: UiConstants::TEXT_PRIMARY_RGBA,
            text_secondary_rgba: UiConstants::TEXT_SECONDARY_RGBA,
            text_muted_rgba: UiConstants::TEXT_MUTED_RGBA,
            text_primary_rgb: UiConstants::TEXT_PRIMARY_RGB,
            accent_rgb: preset_accent,
            accent_rgba: (preset_accent << 8) | 0xFF,
            accent_light_rgb: preset_accent_light,
            card_stroke_rgba: if border_alpha == 0 {
                UiConstants::CARD_STROKE_RGBA
            } else {
                0xFFFFFF00 | border_alpha
            },
            divider_rgba: UiConstants::DIVIDER_RGBA,
        }
    }
}

#[cfg(test)]
mod theme_palette_tests {
    use super::*;
    use crate::config::config::AppearanceConfig;

    #[test]
    fn test_theme_palette_variants_and_presets() {
        let mut cfg = AppearanceConfig::default();
        cfg.theme = "dark".to_string();
        cfg.theme_preset = "Emerald".to_string();
        let dark_emerald = ThemePalette::from_appearance(&cfg);
        assert!(dark_emerald.is_dark);
        assert_eq!(dark_emerald.accent_rgb, 0x10B981);

        cfg.theme = "light".to_string();
        cfg.theme_preset = "Crimson".to_string();
        let light_crimson = ThemePalette::from_appearance(&cfg);
        assert!(!light_crimson.is_dark);
        assert_eq!(light_crimson.accent_rgb, 0xEF4444);

        cfg.theme = "high_contrast".to_string();
        let hc = ThemePalette::from_appearance(&cfg);
        assert!(hc.is_high_contrast);
        assert_eq!(hc.bg_main_rgb, 0x000000);
        assert_eq!(hc.text_primary_rgb, 0xFFFFFF);
    }

    #[test]
    fn test_custom_theme_colors_and_tint_modulation() {
        assert_eq!(ThemePalette::parse_hex_rgb("#FF5500"), Some(0xFF5500));
        assert_eq!(ThemePalette::parse_hex_rgb("00aaff"), Some(0x00AAFF));
        assert_eq!(ThemePalette::parse_hex_rgb("bad"), None);

        let mut cfg = AppearanceConfig::default();
        cfg.theme = "dark".to_string();
        cfg.theme_preset = "Custom".to_string();
        cfg.custom_accent_hex = Some("#FF5500".to_string());
        cfg.custom_surface_hex = Some("#112233".to_string());
        cfg.custom_sidebar_hex = Some("#0A0B0C".to_string());
        cfg.mica_tint_strength = 0.2;
        let low = ThemePalette::from_appearance(&cfg);
        assert_eq!(low.accent_rgb, 0xFF5500);
        assert_eq!(low.bg_main_rgb, 0x112233);
        assert_eq!(low.bg_sidebar_rgba, 0x0A0B0CA8);

        cfg.mica_tint_strength = 0.95;
        let high = ThemePalette::from_appearance(&cfg);
        assert!((high.bg_mica_alt_rgba & 0xFF) > (low.bg_mica_alt_rgba & 0xFF));
    }
}
