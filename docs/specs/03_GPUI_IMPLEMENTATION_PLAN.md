# 03 — GPUI Frontend & Fluent Design Specification (`files-rs`)

**Target Modules:** `src/main.rs`, `src/wallpaper_mica.rs`, `src/app_render.rs`, `src/ui/constants.rs`, `src/ui/components/`, `src/ui/views/`  
**Framework:** Zed's `gpui = "0.2.2"` + `window-vibrancy = "0.8.1"`  
**Visual Target:** `Files-community` (Windows 11 WinUI 3 Fluent Design) at locked **120+ FPS / 144 Hz** (`< 6.94 ms` frame time)

---

## 1. Windows 11 Mica / Mica Alt & Translucent Surface Architecture

### 1.1 Window Creation & DWM Backdrop (`src/main.rs` & `src/wallpaper_mica.rs`)
GPUI `0.2.2` defines `WindowBackgroundAppearance::{Opaque, Transparent, Blurred}` (there are **no** `MicaAltBackdrop` or `MicaBackdrop` variants in GPUI `0.2.2`). Both `Transparent` (`TRANSPARENTGRADIENT`) and `Blurred` (`ACRYLICBLURBEHIND`) install legacy Win32 accent policies that fight `DWMWA_SYSTEMBACKDROP_TYPE` and composite opaque. Therefore `src/main.rs` uses:
1. Read `appearance.mica_enabled`, `appearance.mica_alt`, and `appearance.transparent_window` from `AppConfig`.
2. Set `WindowOptions::window_background`:
   - `WindowBackgroundAppearance::Transparent` when `transparent_window` is `true`
   - `WindowBackgroundAppearance::Opaque` (`ACCENT_DISABLED` — clean DWM composition slate) otherwise
3. Inside `cx.open_window(...)` on `#[cfg(windows)]`:
```rust
#[cfg(windows)]
{
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(h) = window.window_handle()
        && let RawWindowHandle::Win32(w) = h.as_raw()
    {
        let hwnd_raw = w.hwnd.get();
        files_rs::platform::windows::shell::apply_window_icon(hwnd_raw);
        if mica_enabled {
            files_rs::wallpaper_mica::set_main_hwnd(hwnd_raw);
        }
    }
    if mica_enabled {
        if mica_alt {
            let _ = window_vibrancy::apply_tabbed(&*window, Some(true));
        } else {
            let _ = window_vibrancy::apply_mica(&*window, Some(true));
        }
        // In-app blurred-wallpaper backdrop slid per-frame from live window bounds
        files_rs::wallpaper_mica::prime();
        std::thread::spawn(files_rs::wallpaper_mica::ensure_async);
        std::thread::spawn(files_rs::wallpaper_mica::watch_source);
    }
}
```

### 1.2 Semantic Fluent Color & Typography Tokens (`src/ui/constants.rs`)
Note: GPUI `rgba(u32)` expects **`0xRRGGBBAA`** byte order.

| Token Constant | Value (`0xRRGGBBAA`) | WinUI 3 Equivalent | Purpose |
| :--- | :--- | :--- | :--- |
| `FONT_MAIN` / `FONT_FAMILY_DEFAULT` | `"Segoe UI Variable Text"` | `BodyStrongTextBlockStyle` / `BodyTextBlockStyle` | Primary UI & file list font family |
| `FONT_ICONS` / `FONT_MDL2` | `"Segoe Fluent Icons"` | `SymbolThemeFontFamily` | Crisp Windows 11 vector icon glyphs |
| `BG_MICA_ROOT_RGBA` | `0x1F1F1FA6` (65% alpha) | `MicaBaseAlt` dark tint | Root scene layer over `wallpaper_mica` |
| `BG_MAIN_MICA_ALT_RGBA` | `0x161616D4` (83% alpha) | `MicaAlt` active tint | Deeper Mica Alt window base |
| `BG_UNIBODY_LAYER_RGBA` | `0xFFFFFF0A` (3.9% alpha) | `LayerOnMicaBaseAltFillColorDefault` | Active tab, sidebar (`BG_SIDEBAR_RGBA`), address bar (`BG_NAV_BAR_RGBA`) |
| `BG_MAIN_RGBA` / `BG_MICA_CONTENT_RGBA` | `0xFFFFFF0D` (5.1% alpha) | `CardBackgroundFillColorDefault` | Floating FileArea card surface |
| `BG_TOOLBAR_RGBA` | `0xFFFFFF08` (3.1% alpha) | `CardBackgroundFillColorSecondary` | Toolbar & Info/Preview card surface |
| `BG_TAB_BAR_RGBA` / `BG_STATUS_BAR_RGBA` | `0x00000000` (transparent) | `App.Theme.BackgroundBrush` | Transparent titlebar strip & status bar |
| `BG_FLYOUT_MICA_RGBA` | `0x202020F0` (94% alpha) | Elevated acrylic flyout | Context menus, sort/view/tooltip flyouts |
| `CARD_STROKE_RGBA` / `SURFACE_STROKE_FLYOUT_RGBA` | `0xFFFFFF0F` / `0xFFFFFF1F` | `CardStrokeColorDefault` | 1px subtle borders on cards & flyouts |
| `BG_ITEM_HOVER_RGBA` / `BG_ITEM_SELECTED_RGBA` | `0xFFFFFF0F` / `0xFFFFFF18` | `SubtleFillColorSecondary` / `Tertiary` | Row/tile hover and selection fills |

### 1.3 `AppBackground` Compositor (`src/ui/components/app_background.rs`)
`AppBackground::build(folder_bg, mica_enabled, mica_alt, mica_geo, children)` composites:
1. Solid opaque fallback `BG_MAIN_RGB` (`0x191919`) when `mica_enabled` is false, or `wallpaper_mica` full-screen blurred wallpaper positioned via `MicaGeo` (`left/top/w/h` offset relative to virtual screen) beneath `BG_MAIN_MICA_ALT_RGBA` / `BG_MICA_ROOT_RGBA` when `mica_enabled` is true.
2. Optional per-folder background image layer (`desktop.ini` `image_path`, `opacity`, mapping `BackgroundFit::Fill | Stretch => ObjectFit::Cover` and `BackgroundFit::Fit | Center => ObjectFit::Contain`).
3. Foreground UI child stack.

---

## 2. Strict Viewport Virtualization (`uniform_list` + Windowed Grouped List)

### 2.1 Flat Views (`uniform_list` across all 6 `ViewMode`s)
To maintain `< 6.94 ms` frame times on 50,000+ file directories:
- **Details & Tree (`src/ui/views/details_view.rs`):** Both flat `Details` and `Tree` render via `uniform_list("details-scroll-primary" / "details-scroll-secondary", visible_count, ...)` bound to `state.uniform_list_scroll_handle`.
- **List & Cards (`src/ui/views/list_view.rs`):** Both `List` (multi-column horizontal-wrap `260px` columns via `uniform_list`) and `Cards` (`GridViewSizeKind`-stepped card rows via `uniform_list`) stay $O(\text{viewport rows})$.
- **Grid (`src/ui/views/grid_view.rs`):** Computes `cols = grid_columns_for_width(pane_w, tile_size)` using `((avail + gap) / (item_width + gap)).floor().clamp(1, 32)` across stepped tile sizes (`80px..300px` in `20px` increments) and virtualizes rows via `uniform_list`.
- **Columns (`src/ui/views/columns_view.rs`):** Virtualizes all 3 Miller panes (`col1_scroll_handle`, `uniform_list_scroll_handle`, `col3_scroll_handle`) via `uniform_list`; sibling/child directory reads are cached off-thread via `schedule_columns_caches_refresh` so `render()` never blocks on `std::fs`.

### 2.2 Variable-Height Grouped Views (`src/ui/views/main_view_grouped.rs`)
GPUI `0.2.2`'s `uniform_list` measures only item `0` (a `28–32px` header) and forces every row, card, or grid tile to that fixed height. Therefore grouped views (`Details`, `List`, `Cards`, `Grid`, `Columns`) flatten collapsible headers (`GroupedItemType::Header`) and rows (`GroupedItemType::Item` / `GridRow`) with explicit per-entry heights and render through binary-searched windowed virtualization (`MainViewState::render_virtualized_grouped_list`), building only viewport-visible items plus overscan between top and bottom spacer `div`s.

---

## 3. Single-Clock Display-Refresh-Rate Physics & WinUI 3 Easing (`src/ui/components/bouncy_scroll.rs`)

### 3.1 Single-Clock Smooth Scroll & Spring-Back Loop
- Constants in `src/ui/components/bouncy_scroll.rs`:
  - `SPRING_STIFFNESS = 220.0`, `SPRING_DAMPING = 32.0` (critically damped overscroll spring)
  - `SMOOTH_SCROLL_SPEED = 24.0`, `INITIAL_STEP_FRACTION = 0.34` (WinUI 3 exponential target glide)
  - `RUBBER_BAND_RESISTANCE = 30.0`, `MAX_OVERSCROLL = 48.0`, `SETTLE_OFFSET = 0.45`, `MOMENTUM_GRACE_TICKS = 1`, `VELOCITY_BLEND_HISTORY = 0.80`
- Wheel events update `target_offset` and set `state.animating = true` with zero detached background timers.
- `AppWindow::render()` calls `self.tick_bouncy_scrolls(_window, cx)` once per frame using measured `dt` (`last_render_time`) and calls `_window.request_animation_frame()` while active.

### 3.2 WinUI 3 Cubic-Bezier Easing Functions
`src/ui/components/bouncy_scroll.rs` provides Newton-Raphson cubic-bezier evaluators matching Windows 11 WinUI 3 motion tokens:
- `fluent_entrance_ease(t: f32) -> f32`: `cubic-bezier(0.1, 0.9, 0.2, 1.0)` (Direct Enter — 167ms–250ms flyouts, dialogs, selection pills)
- `fluent_exit_ease(t: f32) -> f32`: `cubic-bezier(0.7, 0.0, 1.0, 0.5)` (Fast Exit — 120ms dismissal)
