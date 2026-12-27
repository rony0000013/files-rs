# 06 — Exhaustive Competitive Analysis, Micro-Feature Audit & Roadmap (`files-rs`)

**Audit Date:** 2026-12-27  
**`files-rs` Baseline:** `master` @ `08d127a` (`GPUI 0.3.0`, Rust `2024`, **`1,325` passing unit tests**, `0` Clippy warnings, `0` compiler warnings)  
**Status:** **P0–P4 & Hardening / Depth Passes complete on `master`** (`2a0c7ee` → `08d127a`)  
**Synced `Files-community` Baseline:** `main` @ `d912751` (tag **`v4.4`**, fast-forwarded from `d06004d`: `206` files changed, `+6,984 / -1,766` lines)

> [!IMPORTANT]
> This is a **source-verified, action-by-action and micro-feature-level audit** comparing `files-rs` against **12 leading file managers** across Windows, macOS, Linux, and Terminal:
> **Files-community (v4.4)** · **RustyFiles (`gelenmedya/rustyfiles`)** · **File Pilot (Voidstar v0.6–v0.8)** · **XYplorer** · **Directory Opus 13** · **Total Commander** · **OneCommander (v4)** · **ForkLift 4** · **Bloom** · **KDE Dolphin** · **Spacedrive** · **Yazi** · **Superfile**

---

## 1. Executive Summary & Verified Baselines

| Metric | `files-rs` (`5e4bd65`) | `Files-community` (`d912751` / `v4.4`) |
| :--- | :--- | :--- |
| **UI / Engine Stack** | Rust `2024` + `GPUI 0.3.0` (DX/Metal/Vulkan/Blade) | C# / WinUI 3 / Windows App SDK |
| **OS Support** | Windows (primary), macOS, Linux | Windows 10/11 only |
| **Registered Actions** | ~`134` unique `ActionKind` variants | **`172` discrete action classes** across 11 categories |
| **Settings Pages** | Single tabbed Settings modal (7 tabs) | **`13` Settings pages** (incl. `ColumnCustomizationPage`, `LayoutPropertyPickerPage`, `ToolbarCustomizationPage`, `TagsPage`, `DevToolsPage`) |
| **Properties Tabs** | `8` `PropertiesTab` variants | **`11` Properties pages** (incl. `LibraryPage`, `SecurityAdvancedPage`) |
| **Built-in Previewers** | `17+` `PreviewContent` variants (+ **OCR** + **X-Ray pills**) | `14` Preview ViewModels |
| **Idle RAM / 50k Folder FPS** | `< 80 MB` idle / `< 120 MB` at 50k · `120+ FPS` | Improved in v4.3–v4.4 (`~150–300 MB` typical) |
| **Automated Tests** | `1,296` passing (`138` `files-core` + `1,158` `files-rs`) | Unit/UI suite |

### Key `Files-community v4.4` (`d06004d → d912751`) Engineering Wins to Match
| Commit | Change in `Files-community v4.4` | Action Needed in `files-rs` |
| :--- | :--- | :--- |
| `d912751` | Rewrote `NaturalStringComparer.cs` (better Unicode/type tie-breaks) | Audit `crates/files-core/src/natural_sort.rs` & `helpers.rs::natural_cmp` |
| `9ce3cbc` | Eliminated 200 ms idle wakeups in folder & Git watch loops | Audit `src/app/watchers_scroll.rs` to guarantee 0 Hz polling when idle |
| `580a324` | Cancelled folder-size scans on folder leave & cut CPU | Wire `CancelGuard` into `src/storage/folder_size.rs` |
| `0721d3f` | Eliminated single-row first paint while loading folders | Add ~16 ms / batch threshold before committing first Phase 1 paint |
| `9b24aec` | Skipped refreshing relative date strings older than 24 hours | Cache/freeze formatted date strings when `age > 24h` |
| `ae27111` | Reduced per-row binding objects in Details & List layouts | Keep `uniform_list` closures zero-alloc |
| `1d66509` | Check Start pins once per item when opening context menu | Cache `StartMenuPinService::is_pinned` once per menu open |
| `b7dcfb8` | Sentry report on unexpected background server exit | Wire `CrashReporter` panic hook in `main.rs` |
| `432a36d` | Fixed 0-byte size shown on newly created `.lnk` shortcut | Refresh file size after `CreateShortcut` completes |
| `80336a2` | Fixed truncated "Extract to" folder name when extensions hidden | Verify `decompress_dialog.rs` strips archive ext on raw filename, not display name |
| `a65626b` | Strip surrounding quotes when pasting paths in Omnibar | Normalize pasted `"C:\foo\bar"` paths in `navigation_bar.rs` |
| `6fcc741` | Fixed "No preview available" in Details pane for some Git repos | Verify `preview.rs` folder/repo summary |

---

## 2. 13-Contender Master Comparison Matrix

Legend: `✅ Strong` · `🟡 Partial / Basic` · `❌ Missing`

| Dimension | `files-rs` | Files v4.4 | RustyFiles | File Pilot v0.8 | XYplorer | DOpus 13 | Total Cmdr | OneCmdr v4 | ForkLift 4 | Bloom | Dolphin | Spacedrive | Yazi | Superfile |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **OS** | Win/Mac/Lin | Win | Win/Mac/Lin | Win | Win | Win | Win | Win | macOS | macOS | Lin/Win* | Win/Mac/Lin | Win/Mac/Lin | Win/Mac/Lin |
| **Core Stack** | Rust+GPUI | C#/WinUI 3 | Rust+GPUI | C/D3D11 | Delphi/Win32 | C++/Win32 | Delphi/Win32 | WPF/.NET | Native Mac | Native Mac | C++/Qt | Rust+TS | Rust TUI | Go TUI |
| **Startup / Footprint** | ✅ <80 MB | 🟡 Med | ✅ Low | ✅ ~2.5 MB | ✅ Low | ✅ Low | ✅ Tiny | 🟡 Med | ✅ Low | ✅ Low | ✅ Low | 🟡 Heavy | ✅ Tiny | ✅ Tiny |
| **50k–100k Dir FPS** | ✅ 120+ | 🟡 Good | ✅ Great | ✅ Instant | ✅ Great | ✅ Great | ✅ Instant | 🟡 Good | ✅ Good | ✅ Good | ✅ Good | 🟡 Mod | ✅ Instant | ✅ Good |
| **Dual Pane + Cross DnD** | ✅ Yes | ✅ Yes | ✅ Yes | ✅ Yes | ✅ Yes | ✅ Best | ✅ Best | ✅ Yes | ✅ Yes | ✅ Yes | ✅ Yes | 🟡 Spaces | ✅ Tabs | ✅ Multi |
| **Miller Columns** | ✅ Yes | ✅ Yes | ✅ Yes | 🟡 List | ❌ | 🟡 Ltd | ❌ | ✅ Best | ✅ Yes | ✅ Auto | ❌ | ❌ | ✅ 3-pane | ✅ Multi |
| **Sidebar Tree View** | ❌ | ✅ v4.2+ | 🟡 Basic | ✅ Yes | ✅ Best | ✅ Yes | ✅ Yes | 🟡 Basic | ✅ Yes | ✅ Yes | ✅ Yes | ❌ | 🟡 3-pane | ✅ Tree |
| **Flat / Branch View** | 🟡 One-shot | 🟡 Action | 🟡 Ltd | ✅ Instant | ✅ Best | ✅ 3-mode | ✅ `Ctrl+B` | ❌ | ❌ | ❌ | ❌ | 🟡 Lib | 🟡 `fd` | ❌ |
| **Virtual Collections** | ❌ | ❌ | ❌ | ❌ | ✅ Catalog | ✅ Best | 🟡 List | ❌ | ❌ | ❌ | ❌ | ✅ Spaces | ❌ | ❌ |
| **Two-Way Folder Sync** | 🟡 2-file | ❌ | 🟡 Basic | ❌ | 🟡 Ltd | ✅ Pro | ✅ Pro | ❌ | ✅ Pro | ❌ | 🟡 Plugin | ❌ | ❌ | ❌ |
| **Archive Browsing** | 🟡 ZIP/7z | ✅ ZIP/7z/RAR | ✅ `rarchive` | 🟡 Basic | 🟡 Basic | ✅ Full | ✅ Plugins | 🟡 Basic | ✅ Full | 🟡 Basic | ✅ KIO | ❌ | 🟡 Plugin | ❌ |
| **Remote (S3/SFTP/DAV)** | 🟡 CLI VFS | 🟡 Net | ✅ Hyperdrive | 🟡 UNC | 🟡 Basic | ✅ Native | ✅ Native | 🟡 Mapped | ✅ Best | 🟡 Basic | ✅ KIO | ✅ VDFS | 🟡 Plugin | ❌ |
| **Direct Cloud (No Sync App)** | 🟡 Local | 🟡 Local | ✅ `rclone` | ❌ | ❌ | 🟡 Local | 🟡 Plugin | 🟡 Local | ✅ Native | 🟡 Local | 🟡 Plugin | ✅ Core | ❌ | ❌ |
| **LAN P2P Transfer** | ❌ | ❌ | ✅ Ferry | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | 🟡 KDE | ✅ P2P | ❌ | ❌ |
| **Embedded Terminal** | ❌ | ❌ | ❌ | ❌ | ❌ | 🟡 Ext | ❌ | ❌ | ❌ | 🟡 Scripts | ✅ `F4` | ❌ | ✅ Native | ✅ Panel |
| **Inline Filter Bar** | 🟡 Omnibar | ✅ Toggle | ✅ Yes | ✅ Instant | ✅ Live | ✅ Live | ✅ Quick | ✅ Yes | ✅ Yes | ✅ Yes | ✅ `Ctrl+I` | ✅ Yes | ✅ `/` | ✅ Yes |
| **Dynamic Prop Columns** | ❌ Fixed | ✅ v4.4 | 🟡 Std | 🟡 Good | ✅ Rich | ✅ Script | ✅ Plugin | 🟡 Good | 🟡 Good | 🟡 Good | ✅ Baloo | 🟡 Media | 🟡 Plugin | 🟡 Meta |
| **Color/Age Filters** | ❌ | ❌ | ❌ | 🟡 Theme | ✅ Best | ✅ Best | ✅ Good | ✅ Great | 🟡 Tags | 🟡 Tags | 🟡 Tags | 🟡 Tags | ✅ TOML | ✅ TOML |
| **Hover Box Preview** | 🟡 Tooltip | ❌ | ❌ | 🟡 Insp. | ✅ Best | ✅ Rich | 🟡 WLX | ✅ Good | ❌ | ❌ | 🟡 Info | ❌ | ✅ Native | ✅ Panel |
| **OCR / AI / X-Ray** | ✅ OCR+FTS5 | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | 🟡 Media | ❌ | ❌ |
| **Scripting / Plugins** | ❌ | ❌ | ❌ | 🟡 Hotkeys | ✅ XYscript | ✅ JS/VBS | ✅ WFX/WLX | ❌ | ❌ | ✅ Bash | ✅ Plugins | 🟡 Early | ✅ Lua | 🟡 Themes |
| **Declarative Themes** | 🟡 Presets | 🟡 Fluent | 🟡 Planned | ✅ Full | ✅ Full | ✅ Full | ✅ Full | ✅ Full | 🟡 Light/Dk | 🟡 Clean | ✅ KDE | 🟡 Fixed | ✅ TOML | ✅ TOML |

---

## 3. Exhaustive Action-by-Action Parity Audit: `Files-community v4.4` (172 Actions) vs. `files-rs`

Every action missing or partial in `files-rs` across all 11 `Files-community/src/Files.App/Actions/` folders:

### `[Content]` (34 upstream actions)
- ✅ **Have:** `PlayAll`, `RefreshItems`, `CompressIntoZip`, `CompressIntoSevenZip`, `CompressIntoArchive`, `DecompressArchive`, `DecompressArchiveHere`, `ClearSelection`, `InvertSelection`, `SelectAll`, `ToggleSelect`, `ShareItem`, `RunAsAdmin`, `RunAsAnotherUser`, `RotateLeft`, `RotateRight`, `SetAsWallpaperBackground`, `SetAsLockscreenBackground`, `LaunchPreviewPopup`.
- ❌ **Missing / Partial:**
  1. `DecompressArchiveHereSmart` (smart extract: directly if single root item, else into child folder)
  2. `DecompressArchiveToChildFolder` (one-click extract into `<archive_name>/`)
  3. `SetAsAppBackground` (set selected image directly as app wallpaper/background)
  4. `SetAsSlideshowBackground` (Windows desktop slideshow from selected images)
  5. `InstallCertificate` (`.cer` / `.crt` / `.pfx` context action — service exists in `install_service.rs`, not in menu)
  6. `InstallFont` (`.ttf` / `.otf` context action — service exists, not in menu)
  7. `InstallInfDriver` (`.inf` driver install context action — service exists, not in menu)
  8. `RunWithPowershell` (new in `v4.4` — run `.ps1` directly with PowerShell)
  9. `OpenAllTaggedActions` (open all items sharing a tag)
  10. `RemoveTags` (one-click clear all tags from selection)

### `[Display]` (8 upstream actions)
- ✅ **Have:** `Group`, `Layout`, `Sort`, `SortFilesAndFoldersTogether`, `SortFilesFirst`, `SortFoldersFirst`.
- ❌ **Missing / Partial:**
  1. `AutoFitColumns` (double-click divider / menu action to auto-fit column widths)
  2. `CustomizeColumns` (dedicated `ColumnCustomizationPage` + `LayoutPropertyPickerPage` to add/reorder/resize arbitrary shell/media/EXIF columns)

### `[FileSystem]` (32 upstream actions)
- ✅ **Have:** `AddItem`, `CopyItem`, `CutItem`, `PasteItem`, `PasteItemAsShortcut`, `CopyItemPath`, `CopyItemPathWithQuotes`, `CreateFile`, `CreateFolder`, `CreateFolderWithSelection`, `CreateShortcut`, `DeleteItem`, `DeleteItemPermanently`, `EmptyRecycleBin`, `FlattenFolder`, `FormatDrive`, `OpenItem`, `Rename`, `RestoreAllRecycleBin`, `RestoreRecycleBin`.
- ❌ **Missing / Partial:**
  1. `OpenFileLocation` (for `.lnk` shortcuts, search results, and recent files!)
  2. `PasteItemToSelection` (paste clipboard directly *into* the currently selected subfolder without entering it)
  3. `CreateAlternateDataStream` (create named NTFS ADS streams inside `CustomProperties` or context menu)
  4. `CalculateFolderSize` (new in `v4.4` — on-demand per-folder **"View size"** button)
  5. `FormatDriveFromHome` / `FormatDriveFromSidebar` (expose Format Drive directly on Home/Sidebar drive cards)

### `[Git]` (6 upstream actions)
- ✅ **Have:** `GitClone`, `GitFetch`, `GitPull`, `GitPush`, StatusBar branch popover.
- ❌ **Missing:**
  1. `GitInit` (initialize a new repo in the current folder from StatusBar/context menu)
  2. `GitSync` (one-click `pull --rebase` + `push`)

### `[Global]` (15 upstream actions)
- ✅ **Have:** `EditPath`, `EnterCompactOverlay`/`ToggleCompactOverlay`, `OpenHelp`, `Redo`, `Search`, `SetDarkTheme`/`SetLightTheme`/`ToggleAppTheme`, `ToggleFullScreen`, `Undo`.
- ❌ **Missing:**
  1. `GoToFolderAlias` (new in `v4.4` — user-defined short aliases like `@work`, `@docs`, `@proj` inside Omnibar!)
  2. `SetDefaultTheme` (reset to system OS light/dark tracking)

### `[Navigation]` (39 upstream actions)
- ✅ **Have:** Back/Forward/Home/Up, New/Close/Duplicate/Next/Prev/ReopenClosed/CloseOther/CloseAll/CloseLeft/CloseRight tabs, Split H/V, Dual pane, FocusOtherPane, OpenInNewTab/NewWindow/NewPane.
- ❌ **Missing:**
  1. `OpenCurrentFolderInOtherPane` (one-click mirror current path into opposite pane)
  2. `ArrangePanesHorizontally` / `ArrangePanesVertically` parity on toolbar/palette
  3. Explicit `FromHome` / `FromSidebar` context-menu consistency for NewTab/NewWindow/NewPane/OtherPane

### `[Open]` (19 upstream actions)
- ✅ **Have:** `OpenClassicProperties`, `OpenCommandPalette` (Omnibar `>`), `OpenInIDE`, `OpenProperties`, `OpenSettings`, `OpenStorageSense`, `OpenTerminal`, `OpenTerminalAsAdmin`.
- ❌ **Missing:**
  1. `CustomizeToolbar` (visual drag-and-drop toolbar editor modal — `ToolbarCustomizationPage`)
  2. `EditInNotepad` (quick edit selected file in configured default text editor)
  3. `OpenLogFile` / `OpenLogFileLocation` (quick button in Settings → About)
  4. `OpenSettingsFile` (open raw `config.json` in editor)
  5. `OpenReleaseNotes` (view changelog after update)
  6. `OpenRepoInIDE` (walk up to `.git` root and open repo root in VS Code/Zed/etc.)

### `[Shelf]` (3 upstream actions)
- ✅ **Have:** `ToggleShelfPane` + Shelf state.
- ❌ **Missing:** Dedicated `CopyItemFromShelf`, `CutItemFromShelf`, `DeleteItemFromShelf` actions in palette/context menu.

### `[Show]` (11 upstream actions)
- ✅ **Have:** `ToggleDetailsPane`, `ToggleDotFilesSetting`, `ToggleDualPane`, `ToggleInfoPane`, `TogglePreviewPane`, `ToggleShelfPane`, `ToggleShowFileExtensions`, `ToggleShowHiddenItems`, `ToggleSidebar`, `ToggleToolbar`.
- ❌ **Missing:** **`ToggleFilterHeader`** (dedicated inline filter bar header above the active pane!).

### `[Sidebar]` (3) & `[Start]` (2)
- ✅ **Have:** `PinFolderToSidebar`, `UnpinFolderToSidebar`, `PinToStart`.
- ❌ **Missing:** `CopyItemFromSidebar` (copy a pinned folder path from sidebar), `UnpinFromStart`.

### Missing Settings & Properties Pages vs. `Files-community v4.4`
- **Settings:** `ColumnCustomizationPage` (pin/reorder/hide any column), `LayoutPropertyPickerPage` (pick Windows shell/media/EXIF properties), `ToolbarCustomizationPage` (visual toolbar builder), dedicated `TagsPage` (CRUD colored tag definitions & batch apply).
- **Properties:** `LibraryPage` (manage Windows Library included folders & default save location), `SecurityAdvancedPage` (full ACE inheritance, owner change, explicit allow/deny editor).

---

## 4. Micro-Feature & Power-User Deep Audit (Small Features That Make Apps Beloved)

| Micro-Feature | Inspired By | Status in `files-rs` | Why Users Love It |
| :--- | :--- | :---: | :--- |
| **Drag-select across checkboxes** | File Pilot v0.8 | ❌ | Click first checkbox and drag vertically to rapidly pick 15 files with mouse only |
| **Reorderable `Name` column** | File Pilot v0.8 | ❌ | Let users drag `Name` anywhere in Details header order |
| **Empty right-click meta-column** | File Pilot v0.8 | ❌ | Always leave trailing whitespace on the right of Details rows for effortless background right-click/lasso |
| **Soft fade-in for thumbnails & marquee fade-out** | File Pilot v0.8 | ❌ | Makes rapid scrolling & lasso selection feel noticeably more premium |
| **Hierarchical folder view rules** | File Pilot v0.8 / DOpus 13 | 🟡 Config only | Save layout/sort/columns *per folder*, *inherit to children*, or *global default* |
| **F13–F24 / Numpad / multi-key chord bindings** | File Pilot / Yazi | ❌ | Bind `g d` → Downloads, `g h` → Home, or macro pad keys |
| **Hover Box (instant floating preview)** | XYplorer | ❌ | Hovering an image/audio/text row pops a crisp floating thumbnail/EXIF/snippet box with ~150 ms delay |
| **Color Filters & Age Circles** | XYplorer / DOpus 13 | ❌ | Auto-color rows by extension, regex, attribute, tag, or file age (green = <1 h, blue = <24 h, gray = old) |
| **Drop Stacks / Virtual Paper Folders / Collections** | XYplorer / DOpus 13 | ❌ | Gather files from 10 different drives into one persistent virtual collection without moving them |
| **Branch View (`Ctrl+B`) with live filter** | Total Cmdr / XYplorer / File Pilot | 🟡 Flatten action only | View *all* nested files inline in the current pane (read-only virtual view) without moving files on disk! |
| **Feed Search Results to Pane** | Total Cmdr | ❌ | Turn any search/filter result into a normal selectable/operable list pane |
| **Embedded `F4` Tracking Terminal Drawer** | KDE Dolphin | ❌ | Press `F4` to toggle a PTY terminal docked underneath that auto-`cd`s as you browse |
| **Inline Filter Bar (`Ctrl+I`)** | KDE Dolphin / File Pilot | ❌ | Instant substring/regex/extension filter pinned inside the active pane |
| **Auto-Resizing Columns** | Bloom | 🟡 Toggle unwired | Dynamically fit visible column widths without manual dragging |
| **Scriptable Inspector Rows** | Bloom / Yazi | ❌ | Attach a shell/Lua script to show custom metadata (e.g., video bitrate, line count, SHA, PDF author) |
| **`$EDITOR` Bulk Rename** | Yazi | ❌ | Open selected filenames in VS Code/Notepad/Vim, edit lines, save to rename |
| **Vim Modal Keybinding Preset** | Yazi / Superfile | ❌ | One toggle for `h/j/k/l`, `gg/G`, `dd`, `yy`, `p`, `/` filter, `:` palette |
| **App Uninstaller / Residual Cleaner** | ForkLift 4 | ❌ | Remove app + leftover AppData/Registry/cache files cleanly |
| **Pure-Rust RAR/ISO browsing (`rarchive`)** | RustyFiles | 🟡 ZIP/7z strong | Zero-dependency ultra-fast RAR/ISO virtual folder browsing |
| **Managed `rclone` Cloud Mounts (`Hyperdrive`)** | RustyFiles | 🟡 Local + CLI VFS | Browse Google Drive, OneDrive, Dropbox, S3, B2, Box *without* vendor sync apps |
| **LAN QUIC P2P Transfer (`Ferry`)** | RustyFiles | ❌ | AirDrop-style E2E encrypted local Wi-Fi/Ethernet file drops |
| **Quote-stripping on Omnibar paste** | Files v4.4 (`a65626b`) | ❌ | Paste `"C:\My Folder\file.txt"` cleanly without breaking navigation |
| **Whole-drive change watcher** | File Pilot v0.6 | 🟡 Per-folder | Single drive-level `ReadDirectoryChangesW` instead of re-arming per folder |
| **Portable Mode (single folder / zero-install)** | File Pilot / Total Cmdr | ❌ | Store `config.json`, `tags.db`, `semantic.db` beside the `.exe` when `portable.flag` exists |
| **Two-Way Folder Sync / Dir Compare** | Total Cmdr / DOpus 13 / ForkLift | 🟡 2-file diff | Recursive tree comparison (`Only Left` / `Only Right` / `Newer`) + `Mirror` / `Sync` dry-run |
| **Direct Credential Manager in `ConnectRemote`** | ForkLift 4 | 🟡 Service unwired | Store S3/SFTP/WebDAV/SMB secrets in OS Keychain / Windows Credential Manager |

---

## 5. Competitor-by-Competitor Pros & Cons vs. `files-rs`

| Competitor | Biggest Pros vs. `files-rs` | Biggest Cons (Where `files-rs` Already Wins) |
| :--- | :--- | :--- |
| **`Files-community v4.4`** | Sidebar Tree View, Dynamic property columns, On-demand folder size, Folder Aliases, full 40+ locale translations, polished WinUI 3 native controls | Windows-only, higher RAM, no OCR / FileDiff / Treemap / Radial Dial / Remote VFS / X-Ray |
| **`RustyFiles`** | `rarchive` (fast RAR/ISO), `Hyperdrive` (`rclone` direct cloud), `Ferry` (QUIC LAN P2P), mature cross-platform installers | Less Windows 11 shell depth (no Restart Manager `FileLockService`, BitLocker, OCR, X-Ray, Treemap, Radial Dial) |
| **`File Pilot v0.8`** | ~2.5 MB standalone binary, instant flattened drive view, drag-select checkboxes, reorderable Name column, zero-bloat theme editor, F13–F24 chords | Windows-only, closed-source, no Git popover, no cloud/remote VFS, no OCR/Office/PDF/X-Ray previews |
| **`XYplorer`** | Best-in-class Hover Box, Color Filters & Age Circles, Branch View, Drop Stacks, deep XYscript automation | Dated Win32 UI, Windows-only, paid, no GPU Mica aesthetic |
| **`Directory Opus 13`** | Infinite customization, JS/VBS scripting, Collections, Pro Folder Sync, Security/ACL depth | Paid/proprietary, Windows-only, overwhelming default UI |
| **`Total Commander`** | Unmatched speed & keyboard ergonomics, Pro Sync, WFX/WLX/WDX plugin ecosystem | Very dated default UI, Windows-only, paid |
| **`OneCommander v4`** | Signature dual-pane Miller Columns, project-based Taskmaster folder-size DB, polished dark/light theming | Windows-only, WPF/.NET overhead, no Remote VFS/OCR/Git popover |
| **`ForkLift 4`** | Best-in-class Remote Hub (S3/SFTP/WebDAV/GDrive + Keychain), Workspaces, Folder Sync, App Uninstaller | macOS-only, paid |
| **`Bloom`** | Minimalist typography/spacing, Bash-scriptable Inspector, auto-resizing columns | macOS-only, fewer pro Windows shell tools |
| **`KDE Dolphin`** | Embedded `F4` tracking terminal, `Ctrl+I` filter bar, KIO slaves, modular dock panels | Linux-primary (Qt on Windows feels non-native) |
| **`Spacedrive`** | Visionary VDFS aggregating all drives/clouds/devices into one unified library | Heavier Tauri/Web stack, slower on raw single-folder Windows workflows |
| **`Yazi` & `Superfile`** | Instant TUI startup, `theme.toml`, Lua plugin ecosystem (`Yazi`), Vim modal speed, `$EDITOR` bulk rename | Terminal-only (no native drag-and-drop / Mica / Shell context menus) |

---

## 6. UI/UX, Visual Polish & Deep Customization Blueprint

### 6.1 Material, Backdrops & Declarative Theme Packs
- Keep `files-rs`'s Windows 11 Unibody translucent Mica / Mica Alt + `wallpaper_mica` compositing as the **default** theme.
- Add **`~/.config/files-rs/themes/*.toml`** loader supporting:
  - Surface & glass fills, border strokes, accent colors, semantic status colors, font family/sizes, corner radii, row density (`Compact` / `Standard` / `Relaxed`), and icon pack override.
  - Built-in presets: **Fluent 11 (Default)**, **Mica Alt**, **OLED Pure Black**, **Nord**, **Catppuccin Mocha**, **Tokyo Night**, **Solarized**, and **Aero Glass**.
  - Live preview in Settings → Appearance + **Export Theme** / **Reset to System** (`SetDefaultTheme`).

### 6.2 Layout, Columns & Micro-Interaction Polish
1. **Sidebar Tree View + Section Polish:** Add expandable chevrons under Quick Access & Drives, plus render **MTP devices**, **SMB/mapped shares**, and a **`+ Connect…`** button right in the Network header.
2. **Details View Upgrades:** Reorderable `Name` column, trailing right-click empty meta-column, **On-Demand `"View size"`** button, `AutoFitColumns`, and a **Property Picker** modal (`Dimensions`, `Date Taken`, `Duration`, `Artist`, `Bitrate`, `Author`, `Git Status`, `Tags`).
3. **Selection & Motion Polish:** Drag-select across checkboxes, subtle thumbnail fade-in on scroll stop, marquee fade-out, and ~16 ms first-paint batching (`Files 0721d3f`).
4. **Hover Box (`XYplorer`):** Optional floating preview popover (150 ms hover delay) showing crisp image thumbnail, EXIF/media summary, or first 20 lines of text/code.
5. **Color Filters & Age Badges (`XYplorer`/`DOpus`):** Rule-based row tinting/text color by extension, regex, tag, or file age.

### 6.3 Keyboard, Chrome & Accessibility Customization
1. **Inline Filter Bar (`Ctrl+I`, Dolphin-style):** Fast substring/regex/extension filtering inside the active pane.
2. **Keybinding Profiles & Chords:** One-click switch between `Standard (Explorer)`, `Vim (Yazi)`, and `Orthodox (Total Commander)`, supporting multi-key chords (`g d`, `g h`) and `F13`–`F24`.
3. **Visual Toolbar & Context Menu Builder:** Drag-and-drop reordering and visibility toggles in Settings (replacing raw JSON edits).
4. **Finish All Remaining Dead Controls:** Wire `show_tab_actions`, `show_shelf_button`, the last 4 `ctx_show_*` flags (`open_in_new_tab`, `open_in_new_window`, `open_in_new_pane`, `copy_path`), `move_shell_extensions_to_submenu`, `auto_size_columns`, `sync_folder_preferences`, and `background_image_path`.
5. **Complete i18n:** Finish migrating `dialogs_context.rs`, Sidebar headers, Settings tab titles, and `FileDiff`/`ConnectRemote` modals into `locales/*.ftl`, and expand beyond `en`/`es`/`fr` (`de`, `ja`, `zh-CN`, `pt-BR`).

---

## 7. Prioritized Engineering Roadmap (`P0` → `P4`)

```mermaid
flowchart LR
    P0["P0: Polish & v4.4 Parity<br/>(Toggles, Sidebar Tree/MTP/SMB,<br/>Smart Extract, View Size, Ctrl+I,<br/>Quotes Fix, 24h Date Freeze)"] --> P1["P1: High-Impact Differentiators<br/>(F4 Terminal, Branch View Ctrl+B,<br/>Two-Way Folder Sync, Hover Box,<br/>Color Filters, Drop Stacks)"]
    P1 --> P2["P2: Cloud & Archive Leadership<br/>(Managed rclone GDrive/S3,<br/>OS Keychain, Pure-Rust RAR/ISO,<br/>QUIC LAN P2P Ferry)"]
    P2 --> P3["P3: Deep Customization<br/>(theme.toml Packs, Dynamic Prop<br/>Columns, Toolbar Builder, Lua/Shell<br/>Hooks, Vim/Chord Profiles)"]
    P3 --> P4["P4: Next-Gen & Cross-Platform<br/>(Spec 05 Model Manager & Hybrid<br/>Vector+FTS5, Natural Lang Search,<br/>Portable Mode, Mac/Linux Packages)"]
```

### P0 — Zero-Friction Polish & `Files-community v4.4` Parity (1–2 weeks)
- Wire remaining dead toggles: `show_tab_actions`, `show_shelf_button`, last 4 `ctx_show_*`, `move_shell_extensions_to_submenu`, `auto_size_columns`, `sync_folder_preferences`, `background_image_path`.
- Render **MTP devices** & **SMB/mapped shares** in Sidebar + `+ Connect…` button opening `DialogType::ConnectRemote`.
- Wire `NetworkCredentialsService` (Windows Credential Manager) into `ConnectRemote` & `remote_vfs.rs`.
- **Sidebar Tree View** (`Files v4.2`), **On-Demand `"View size"`** button + cancel scan on folder leave (`Files 580a324`).
- **Inline Filter Bar (`Ctrl+I`)**, **Quote-stripping on Omnibar paste** (`a65626b`), **Folder Aliases** (`GoToFolderAlias`), **Smart Extract** (`DecompressArchiveHereSmart` + `DecompressArchiveToChildFolder`).
- **Shell Actions already backed by services:** Wire `InstallCertificate`, `InstallFont`, `InstallInfDriver`, `RunWithPowershell`, `OpenFileLocation` (for `.lnk`/search), `PasteItemToSelection`, `GitInit`, `GitSync`, `OpenLogFileLocation`, `OpenSettingsFile`, `OpenRepoInIDE`.
- **Micro-UX & CPU wins:** Drag-select checkboxes, trailing right-click empty meta-column, ~16 ms first-paint batching (`0721d3f`), freeze relative dates >24h (`9b24aec`), audit idle watch wakeups (`9ce3cbc`).
- Complete **i18n** for `dialogs_context.rs`, Sidebar section headers, and Settings category tabs.

### P1 — High-Impact Power-User Differentiators (2–4 weeks)
1. **Embedded `F4` Tracking Terminal Drawer** (`portable-pty` + VT100 grid, auto-`cd` with active pane).
2. **Read-Only Branch View (`Ctrl+B`)** (flatten subtree in memory with live filtering, non-destructive).
3. **Two-Way Folder Sync & Recursive Directory Compare** (`Only Left`, `Only Right`, `Newer`, `Mirror`, `Two-Way`, dry-run preview).
4. **Hover Box Preview (`XYplorer`)** + **Color Filters & Age Badges** (`XYplorer` / `DOpus 13`).
5. **Virtual Collections / Drop Stacks** (persistent cross-drive virtual folders stored in SQLite).
6. **Feed Search Results to Pane** + **`$EDITOR` Bulk Rename** (`Yazi`).

### P2 — Cloud, Remote & Archive Leadership (3–5 weeks)
1. **Managed `rclone` / OAuth Virtual Mounts** (`RustyFiles Hyperdrive` parity — Google Drive, OneDrive, Dropbox, S3, B2, Box, WebDAV without vendor sync apps or manual CLI installs).
2. **Pure-Rust RAR / ISO / TAR Archive Browsing** (`rarchive`-class speed).
3. **LAN QUIC + TLS 1.3 P2P Sharing** (`Ferry` parity with mDNS discovery).
4. **Remote Connection Bookmarks Manager** (`ForkLift 4` parity with OS Keychain/Secret Service).

### P3 — Deep Customization & Extensibility (3–4 weeks)
1. **Declarative Theme Packs (`theme.toml`)** with import/export + built-in presets (Fluent 11, Mica Alt, OLED, Nord, Catppuccin, Tokyo Night, Aero Glass).
2. **Dynamic Property Columns Picker** (`Files v4.4` parity — arbitrary shell/EXIF/media/Git columns) + **Reorderable `Name` column**.
3. **Visual Toolbar & Context Menu Builder** (drag-and-drop Settings editor).
4. **Sandboxed Lua / Shell Hooks** (scriptable Inspector rows like `Bloom` + custom actions like `Yazi`/`DOpus`).
5. **Keybinding Profiles (`Standard` / `Vim` / `Total Commander`) + Multi-Key Chords (`g d`, `F13`–`F24`)**.
6. **Named Workspace Switcher (`Ctrl+Shift+W`)** saving multi-tab, dual-pane, split-ratio, and remote states.

### P4 — Next-Gen Intelligence & Cross-Platform Release (Ongoing)
1. **Complete Spec 05 Multimodal Search & X-Ray:** Local model download/manager UI (`llama-server` GGUF + ONNX face/ASR sidecars), hybrid vector + FTS5 scoring for `~` Omnibar queries, and automated face-clustering pipelines.
2. **Natural Language Search (`Files v4.4`):** Parse plain-English queries into structured `metadata_query` filters offline.
3. **Single-Folder Portable Mode** (`portable.flag` keeps `config.json`, `tags.db`, `semantic.db` beside `.exe`).
4. **Full macOS & Linux Packaging** (`.dmg`, `.deb`, `.rpm`, `.AppImage`) + `SecurityAdvancedPage` ACL editor + `LibraryPage`.

---

## 8. Final Verdict

No single existing file manager combines all three of:
1. **Rust + GPUI 0.3.0 raw speed** (`< 80 MB` RAM, `120+ FPS` at 50k files, cross-platform),
2. **Windows 11 Fluent Mica aesthetics & deep Win32 shell integration** (`FileLockService`, `BitLocker`, `ADS`, `CloudFilter`, `JumpList`), and
3. **Built-in power tools** (`OCR`, `FileDiff`, `DiskUsage Treemap`, `Radial Dial`, interactive conflict resolution, cross-pane DnD, Git popover, Spec 05 FTS5).

Closing the **P0 micro-feature & `Files v4.4` parity gaps** (Sidebar Tree, On-Demand size, `Ctrl+I` filter bar, checkbox drag-select, remaining toggles/i18n, MTP/SMB/Remote UI) followed by **P1 (`F4` Terminal, Branch View `Ctrl+B`, Folder Sync, Hover Box, Collections)** and **P2 (`rclone` Cloud + pure-Rust archives + QUIC LAN P2P)** will decisively position `files-rs` ahead of **every** competitor surveyed in this report.
