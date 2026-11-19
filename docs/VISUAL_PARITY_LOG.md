# Visual Parity Run — files-rs vs Files-community (live, iterative)

> **Historical Engineering Log (Oct 15–21, 2026):** Point-in-time iterative parity log comparing `files-rs` against installed `Files.exe`. Chronology below was normalized so `19 Oct (later)` precedes `21 Oct (early)`. Several intermediate decisions recorded here were subsequently superseded in later commits (e.g., Unibody translucent Mica compositing over `wallpaper_mica` in `UiConstants`, 6 `ViewMode`s with stepped `80..300px` Grid sizes in `grid_view.rs`, `1.25s` tooltip delay, and November 2026 thread-offloading & UI bug fixes).
>
> Rule learned: never repeat a failed approach — record it here.  
> Started: 2026-10-15 ~05:00 IST.

## Sections checklist
- [x] 1. Window backdrop (Mica/MicaAlt translucency — later evolved into Unibody Mica + `wallpaper_mica`)
- [x] 2. Tab bar (geometry, active blending, drag/reorder)
- [x] 3. Navigation bar / omnibar (height, buttons, breadcrumb, modes)
- [x] 4. Toolbar / command bar (buttons, split buttons, overflow)
- [x] 5. Sidebar (widths, rows, selection pill, tree, icons)
- [x] 6. File views (details/list/grid/columns geometry + hover/selection; later expanded to List/Cards/Tree)
- [x] 7. Status bar (height, transparency, items)
- [x] 8. Context menus (item menu, background menu vs Files flyouts + classic STA `IContextMenu`)
- [x] 9. Animations (entrance, hover, selection, flyouts, scroll physics)
- [x] 10. Fonts & icons (`Segoe UI Variable Text`, `Segoe Fluent Icons`)

## Log

### 05:00 — §1 Mica investigation chain (transparency pipeline, root-caused)
- Tried: read current tokens (`BG_MAIN 0x1C1C1CD8` etc.), vibrancy call sites, user settings (`mica_enabled=true`).
- Tried: zeroed root/sidebar/toolbar fills to `0x00000000`, rebuilt, screenshot — still 100% opaque. Fills NOT the blocker.
- Tried: logged vibrancy result — `apply_mica applied` (DWM accepts). DWM/taskbar blur works OS-wide. Not the call.
- Tried: read gpui 0.2.2 renderer source. FOUND IT: `set_background_appearance(Blurred)` sets legacy `ACCENT_ENABLE_ACRYLICBLURBEHIND`, which fights `DWMWA_SYSTEMBACKDROP_TYPE` (Mica) — the two composition systems cancel out to opaque. Swapchain itself is alpha-capable (`PREMULTIPLIED`, DirectComposition on).
- Fix applied: `Transparent` (TRANSPARENTGRADIENT, no competing policy) + vibrancy Mica on top. Rebuilding to verify visually.
- Result: STILL opaque. Transparent didn't help either.
- Root-caused deeper: DWM spy confirms backdrop=2 (Mica) on the live HWND; swapchain is premultiplied-alpha DirectComposition; fills are genuinely translucent (`rgba()` = RRGGBBAA verified); scene root has no bg. New theory: BOTH legacy accent policies (Acrylic AND TransparentGradient) fight `DWMWA_SYSTEMBACKDROP_TYPE`. Fix applied: `Opaque` (ACCENT_DISABLED = clean slate) + vibrancy Mica + scene RGBA fills. This is the textbook recipe.

### 05:30 — §1 Mica verdict *(historical intermediate note — later superseded by Unibody Mica + `wallpaper_mica`)*
- Captured the REAL Files app (Files.exe): tab strip ~#1E1E1E, address ~#2D2D2D, sidebar ~#2A2A2A, content ~#323233 — ALL FLAT OPAQUE. Taskbar in same shot shows wallpaper blur (DWM works), Files shows none.
- Conclusion: visible translucency is NOT a differentiator in dark theme alone, though subsequent `wallpaper_mica` compositing brought subtle wallpaper tinting back to the Unibody shell (`BG_MICA_ROOT_RGBA = 0x1F1F1FA6`, `BG_UNIBODY_LAYER_RGBA = 0xFFFFFF0A`).
- Reference numbers captured: tabs 32px h, 8px top radius, 4-8px gaps, active = navbar-color fill; sidebar rows 28-30px, selection = full-width #3D3D3D rounded + 2-3px blue left bar; toolbar 40-44px, blue Cut/Copy; cards 110-120x130-150, checkbox 16px top-left on hover/select, selection = 1px #60CDFF border + faint fill; label 12px, 2 lines + ellipsis.

### 05:45 — §8 Context menus (structure + motion)
- Compared canonical order vs `ContentPageContextFlyoutFactory.cs`: ours already matches (Open, Open With, New Tab/Window, Terminal, pins, clipboard, Properties).
- Live Files menu via synthetic VK_APPS: ignored, no menu opened. Structural parity asserted from XAML tokens instead (radius 8, 250px width, 480px max, separators).
- Diffs fixed: all glyphs were accent-blue (Files: monochrome secondary) → secondary; labels 13px → 14px; added 120ms opacity entrance on finished menu.
- Learned: `with_animation` returns AnimationElement (no `.child`) — must wrap at return; changed return type to `impl IntoElement`.

### 06:15 — §3 Nav bar + §5/§6 selection pills
- Nav bar 44px → 48px, buttons 32x32 → 36x32, dropped bottom divider (reference is seamless).
- Details flat/grouped + List flat/grouped: full-height accent border → 3x16 rounded pill child (matches sidebar pill + reference rows).
- Sidebar selection already conformant (translucent block + 3x16 pill); status bar 32px with counts/git/mode conformant; fonts already Variable/Fluent.

### 06:40 — Pill verification: vision lies, pixels don't (READ THIS)
- After adding pills, 4 separate vision_analyze crops all reported "no pill, tint only" — including a 4x nearest-neighbor enlargement where the model mistook the zip icon's blue spine for the only blue.
- Pixel scan (PIL, accent-blue runs >=12px vertical) found the truth: 3px-wide x 14-16px-tall ACCENT run at x=258-260, y=539-554 — exactly the selected row's left edge. The pill was rendering all along.
- RULE: never trust prose vision for elements <=4px. Verify micro-geometry with pixel scans: load PNG in PIL, threshold the exact token color, find vertical/horizontal runs, report coordinates. One 30-line script beats ten crop analyses.
- Almost "fixed" working code with a width-toggle refactor based on false vision; reverted (conditional child proven on pixels). Width-toggle also would have shifted every row's content via flex gap.
- Also fixed: flat-details pill used stray gold 0xF5B942 instead of ACCENT blue → now ACCENT_COLOR_RGB everywhere.

### 07:00 — §9 Dialog entrances
- Inventory: tooltip fade + menu fade + cursor blink existed. Added 120ms dialog-container fade (same pattern) in `dialogs.rs` render.
- Skipped (low value / high risk): tab open/close layout animation, sidebar collapse animation, hover fades (GPUI hover is stateless).

### 07:15 — §6 Grid cards
- Selection was 2px accent border, no fill → now 1px #60CDFF + faint selected fill (reference tokens).
- Checkbox only in checkbox-mode → now also on selected cards (reference shows on hover/select; hover-structure impossible in GPUI).

### 07:30 — §6 Columns view
- Rows had fill only → added 3x16 accent pill (same proven pattern; all five surfaces now unified: sidebar/details/list/grid-checkbox/columns).

### 07:35 — §1 Caption buttons: conformant, no change
- 46x32, Segoe glyphs E921/E922/E923/E8BB, red #E81123 close-hover. Matches Windows/Files spec.

### 07:50 — §3 Nav buttons, scrollbars, home/empty/preview
- Up glyph was E197 (Upload) → E74A (Up, Files token). Back E72B / Forward E72A / Refresh E72C already correct.
- Removed tracked stale `navigation_bar.rs.bak` (41KB Jun23 leftover).
- Scrollbars: custom 6px minimal (bouncy_scroll.rs) — close to Files overlay style, leave.
- Home (Quick Access/Drives/Recent/Tags/Network), empty-state, details pane (thumbnail/name/Properties/Dimensions/Dates) all structurally conformant.

### 08:05 — §8 Functional gap: keyboard context menu
- Synthetic right-click/Apps-key never reached either app (message-level limitation), which exposed a REAL gap: our app had no keyboard path to context menus at all.
- Added Menu-key (VK_APPS→"menu" in GPUI) + Shift+F10 → `show_context_menu(first_selected, viewport-center)`; threaded `&mut Window` through `handle_key_event` (single caller).

### 19 Oct — Main-view + context-menu parity vs installed Files (CUA captures)
- Method: PrintWindow black for WinUI → staged windows side-by-side, real `mouse_event` clicks, atomic hide-Hermes + CopyFromScreen captures, `vision_analyze` for enumeration + PIL for ≤4px.
- Item menu rebuilt to Files order: icon toolbar (Cut/Copy/Paste/Share/Delete/Properties) + Open / Open with › / Copy item path (Ctrl+Shift+C) / Create shortcut / Compress › / Extract Here? / Open in New Tab / New Window / sep / Pins / sep / Rename (F2) / sep / Extras (VS Code, Git Status, Delete Permanently). Removed flat Cut/Copy/Paste/Share/Delete/Properties rows (toolbar covers) and 48px primaries (now 32px rows with hints/chevrons E76C).
- New `CopyItemPath` action (Ctrl+Shift+C) wired to Ctrl+Shift+C binding + `copy_item_path` handler.
- Bg menu reordered to Files: View / Sort By / NEW Group by (None/Name/Date modified/Date created/Size/Type→FileType) / Refresh / New Folder / New Text Document / Properties / Terminal / Paste(end).
- Grid zoom curve 80+140z → 140+120z (cap 260) *(subsequently superseded by stepped `80..300px` `GridViewSizeKind` steps in `grid_view.rs`)*.
- Status bar left → Files text: "N items | M selected | size" (singular "1 item selected").
- FPS badge gated behind FILES_RS_FPS=1 (was a fake "tab" in the tab strip).
- Deviations kept: no submenu flyouts yet (chevron rows fire the default action — flat sections instead), Rename kept in item menu (no Show-more dialog to host it), Paste kept on bg menu, extras section, Properties on bg menu.
- Verified on pixels: item menu (toolbar + 12 rows + hints + chevrons), bg menu (View/Sort/Group sections), 5-col grid, "420 items | 1 item selected | 164.9 KB".

### 19 Oct (evening) — Files-canonical menus, shell extensions, behavior fixes
- Read Files-community `ContentPageContextFlyoutFactory.cs` (`GetBaseItemMenuItems`): item menu = toolbar + Open / Open with › / Paste shortcut / Copy item path / Create folder with selection / Create shortcut / Compress › / Send to › / (pins, extras) / Show more options; bg menu = Layout › / Sort by › / Group by › / Refresh / New › / Pin to Sidebar / Open in Terminal / Show more options. Rebuilt both menus to exactly this.
- Hover flyout submenus (`SubmenuKind` + `on_hover` on stateful row wrappers, panel child of the row so hover persists into the flyout): Layout, Sort by, Group by, New, Open With (Default app + Choose another app...), Compress (Compress to ZIP + conditional Extract Here), Send to (live %APPDATA% SendTo entries; folder targets copy, executables launch with paths).
- "Show more options" opens the NATIVE classic shell menu via `IContextMenu` on a dedicated STA thread (`classic_menu.rs` / `shell_menu_service.rs`: SHParseDisplayName → SHBindToParent → BindToObject → GetUIObjectOf → QueryContextMenu → TrackPopupMenuEx → InvokeCommand). Windows-only row (cfg-gated).
- Right-click now SELECTS first (exclusive unless already in selection, so multi-select is preserved); right-click on empty space clears selection and opens the background menu. Menu open also kills any visible hover tooltip.
- Grid: card height reserves multi-line measured labels + `overflow_hidden` on cards; labels already middle-ellipsis at 48 chars.
- Details: header Date/Type/Size columns now align with rows (rows gained the same 8px spacers as the in-flow resize handles: 8/16/24px drift fixed).
- Properties error fixed everywhere: all go through ShellExecuteExW "properties" verb (plus built-in CustomPropertiesDialog).
- Refresh hint is now Ctrl+R (`F5` still works); Open in Terminal hint is Ctrl+`.
- Hover tooltip delay 350ms → 900ms *(later tuned to 1.25s)*; never appears over an open menu.
- New actions: `create_new_folder`, `create_new_text_document`, `create_folder_with_selection`, `paste_as_shortcut`, `send_to_target`, `show_classic_menu_for`, `set_open_submenu`.

### 19 Oct (night) — Show more options crash root cause + look pass
- Root cause: `SHBindToParent`/`ILFindLastID` returns an INTERIOR pointer into the full PIDL; freeing the full PIDL and using the interior pointer caused use-after-free (`GetUIObjectOf` failure / heap corruption). Fixed with `ILClone(ILFindLastID(full))` owned copies.
- Look pass from Files' measured pixels (292px wide, ~28px rows, ~34px toolbar): menu w 250->292 + 4px vertical padding, rows py 8->5 (~28px), glyphs 14->16, toolbar buttons 36x32->34x28 (7 buttons fit), submenu anchor follows (left 290), viewport clamp 284->300.

### 19 Oct (later) — User screenshot teardown & color/icon/keyboard fixes
- Fixed 3 live defects from user screenshot:
  1. Menu bg rendered REDDISH — GPUI `rgba()` takes `0xRRGGBBAA` (not `AARRGGBB` `0xF21A1A1A`) -> fixed to `0x1A1A1AF2` along with 6 other hex spots (`0x12FFFFFF` -> `0xFFFFFF12`, `0x0A000000` -> `0x0000000A`).
  2. Row icon/tofu boxes — added `FONT_MDL2` (`"Segoe Fluent Icons"`) to `context_menu_row`, `context_menu_item`, and fallback glyphs across details, list, and columns views.
  3. Extras spilling past menu box — removed fixed `max_h(480)` cap; `show_context_menu` uses viewport size to clamp/flip.
- `DialogType::ContextMenu` + builder carry `selected_count` / `is_dir`; multi-select hides Open / Open With / New Tab / New Window / Create Shortcut; Rename opens BulkRename for multi.
- Empty-space left-click clears selection in grid/details/list; keyboard bindings verified (`Enter`, `Backspace`, `Space`, `F2`, `Delete`, `Shift+Delete`, `Ctrl+C/X/V/A`, `F5`, `Ctrl+T/W/N`, `Ctrl+Tab`, digits, `Menu`/`Shift+F10`, `Alt+arrows`, `Ctrl+Shift+C`).

### 21 Oct — Menu hover travel, inline icons, live notifications & Mica slide
- **Context Menu Refinements:**
  - "Show more options" enumerates native `IContextMenu` `HMENU` items (`labels`, `states`, real extension icons via `GetDIBits`→`RenderImage`) and renders GPUI rows with nested flyouts (`WinRAR ›`, `Send to ›`, etc.) dispatched safely via `(offset, label)` guard; classic items preload asynchronously when the menu opens; sibling hover-intent ~200ms / grace-close 500ms prevents flyouts dying on diagonal travel.
  - Added Settings › General › Context menu style toggle: `Files` (hover flyouts), `Expanded` (inlined), `Windows classic` (native popup).
  - Menu row tooltips rendered for toolbar icons and classic rows; bottom-anchored / viewport-clamped nested flyouts and exact `292px` outer width fixed trailing black gaps.
- **Mica Live Compositing (`wallpaper_mica.rs`):**
  - Full screen wallpaper blurred ONCE per wallpaper change (`ensure_async` / `watch_source`) and slid per-frame from live window bounds (`placement`), turning resize/drag tracking into zero-I/O math; resize reflow pump-wake + 350ms settle guard keep caption buttons and panes aligned.
- **Transfers & Notification Center:**
  - Paste (copy/move cross-volume), permanent delete, and trash delete run as async engine jobs reporting progress, speed, and ETA into the bell-button Notification Center flyout (88px speed graph, cancel/dismiss buttons).
  - Toolbar icons (`Cut`/`Copy`/`Paste`/`Rename`/`Share`/`Delete`) close the menu when clicked.
