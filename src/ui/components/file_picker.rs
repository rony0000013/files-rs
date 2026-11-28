//! File Picker / System Dialog Mode (`Select Folder`, `Open File`, `Open Files`, `Save File`).
//!
//! Renders a Windows 11-style modal file/folder picker chrome around the standard
//! `files-rs` navigation bar, toolbar, sidebar, and main view:
//! - `PickerTitleBarView`: Compact 36px draggable title bar with dialog title & Close (`×`) button.
//! - `PickerFooterView`: Bottom dialog bar with `Folder:` / `File name:` text input,
//!   optional file-type filter dropdown, inline validation message, and `Select Folder` /
//!   `Open` / `Save` + `Cancel` buttons.

use crate::app_state::AppWindow;
use crate::domain::metadata::FileItem;
use crate::storage::storage::FileType;
use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputState, TextInputStyle,
};
use crate::ui::constants::{ThemePalette, UiConstants};
use gpui::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Supported picker dialog modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerMode {
    OpenFile,
    OpenFiles,
    SaveFile,
    SelectFolder,
}

impl PickerMode {
    pub fn default_title(&self) -> &'static str {
        match self {
            Self::OpenFile => "Open",
            Self::OpenFiles => "Open",
            Self::SaveFile => "Save As",
            Self::SelectFolder => "Select Folder",
        }
    }

    pub fn confirm_label(&self) -> &'static str {
        match self {
            Self::OpenFile | Self::OpenFiles => "Open",
            Self::SaveFile => "Save",
            Self::SelectFolder => "Select Folder",
        }
    }

    pub fn input_label(&self) -> &'static str {
        match self {
            Self::SelectFolder => "Folder:",
            Self::OpenFile | Self::OpenFiles | Self::SaveFile => "File name:",
        }
    }

    pub fn is_folder_only(&self) -> bool {
        matches!(self, Self::SelectFolder)
    }

    pub fn allows_multi(&self) -> bool {
        matches!(self, Self::OpenFiles)
    }
}

/// File extension filter for Open/Save dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerFilter {
    pub label: String,
    /// Lowercase extensions without leading dot (empty = allow all files).
    pub extensions: Vec<String>,
}

impl PickerFilter {
    pub fn all_files() -> Self {
        Self {
            label: "All Files (*.*)".to_string(),
            extensions: Vec::new(),
        }
    }

    /// Parse `"Label|*.png;*.jpg"` or `"*.png;*.jpg"`.
    pub fn parse(spec: &str) -> Self {
        let trimmed = spec.trim();
        let (label_part, pat_part) = if let Some((l, p)) = trimmed.split_once('|') {
            (l.trim(), p.trim())
        } else {
            (trimmed, trimmed)
        };

        let mut extensions = Vec::new();
        let mut is_wildcard = false;
        for token in pat_part.split([';', ',']) {
            let t = token.trim();
            if t.is_empty() {
                continue;
            }
            if t == "*" || t == "*.*" {
                is_wildcard = true;
                break;
            }
            let ext = t
                .trim_start_matches('*')
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if !ext.is_empty() && !extensions.contains(&ext) {
                extensions.push(ext);
            }
        }

        if is_wildcard {
            extensions.clear();
        }

        let label = if label_part.is_empty() {
            "All Files (*.*)".to_string()
        } else {
            label_part.to_string()
        };

        Self { label, extensions }
    }

    pub fn matches_filename(&self, name: &str) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let Some(ext) = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            return false;
        };
        self.extensions.iter().any(|allowed| allowed == &ext)
    }
}

/// Configuration parsed from CLI arguments for picker mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerConfig {
    pub mode: PickerMode,
    pub title: String,
    pub initial_dir: Option<PathBuf>,
    pub default_name: Option<String>,
    pub filters: Vec<PickerFilter>,
    pub output_file: Option<PathBuf>,
}

impl PickerConfig {
    /// Parse CLI arguments (without argv[0]).
    ///
    /// Returns `(positional_folder_path, Some(PickerConfig))` when `--picker` is present,
    /// or `(positional_folder_path, None)` for normal explorer launches.
    pub fn from_args(args: &[String]) -> (Option<PathBuf>, Option<Self>) {
        let mut mode: Option<PickerMode> = None;
        let mut title: Option<String> = None;
        let mut initial_dir: Option<PathBuf> = None;
        let mut default_name: Option<String> = None;
        let mut filters: Vec<PickerFilter> = Vec::new();
        let mut output_file: Option<PathBuf> = None;
        let mut positional_path: Option<PathBuf> = None;

        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            match arg {
                "--picker" => {
                    if let Some(val) = args.get(i + 1) {
                        mode = match val.to_ascii_lowercase().as_str() {
                            "select-folder" | "folder" => Some(PickerMode::SelectFolder),
                            "open-file" | "open" => Some(PickerMode::OpenFile),
                            "open-files" => Some(PickerMode::OpenFiles),
                            "save-file" | "save" => Some(PickerMode::SaveFile),
                            _ => mode,
                        };
                        i += 1;
                    }
                }
                "--title" => {
                    if let Some(val) = args.get(i + 1) {
                        title = Some(val.clone());
                        i += 1;
                    }
                }
                "--initial-dir" => {
                    if let Some(val) = args.get(i + 1) {
                        initial_dir = Some(PathBuf::from(val));
                        i += 1;
                    }
                }
                "--default-name" => {
                    if let Some(val) = args.get(i + 1) {
                        default_name = Some(val.clone());
                        i += 1;
                    }
                }
                "--filter" => {
                    if let Some(val) = args.get(i + 1) {
                        filters.push(PickerFilter::parse(val));
                        i += 1;
                    }
                }
                "--output" => {
                    if let Some(val) = args.get(i + 1) {
                        output_file = Some(PathBuf::from(val));
                        i += 1;
                    }
                }
                other if !other.starts_with('-') && positional_path.is_none() => {
                    positional_path = Some(PathBuf::from(other));
                }
                _ => {}
            }
            i += 1;
        }

        let Some(mode) = mode else {
            return (positional_path, None);
        };

        if !mode.is_folder_only() && filters.is_empty() {
            filters.push(PickerFilter::all_files());
        }

        let resolved_title = title.unwrap_or_else(|| mode.default_title().to_string());
        let resolved_initial = initial_dir.or_else(|| positional_path.clone());

        (
            positional_path,
            Some(Self {
                mode,
                title: resolved_title,
                initial_dir: resolved_initial,
                default_name,
                filters,
                output_file,
            }),
        )
    }
}

/// Outcome of resolving the user's current picker confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerResolveOutcome {
    Confirmed(Vec<PathBuf>),
    NavigateTo(PathBuf),
    Error(String),
}

/// Runtime UI state for an active File Picker window.
#[derive(Debug, Clone)]
pub struct PickerState {
    pub config: PickerConfig,
    pub name_input: TextInputState,
    pub name_input_focused: bool,
    pub active_filter_index: usize,
    pub filter_dropdown_open: bool,
    pub validation_error: Option<String>,
}

impl PickerState {
    pub fn new(config: PickerConfig) -> Self {
        let mut name_input = TextInputState::default();
        if let Some(ref default_name) = config.default_name {
            name_input.set_text(default_name.clone());
        }
        Self {
            config,
            name_input,
            name_input_focused: false,
            active_filter_index: 0,
            filter_dropdown_open: false,
            validation_error: None,
        }
    }

    pub fn active_filter(&self) -> Option<&PickerFilter> {
        self.config.filters.get(self.active_filter_index)
    }

    pub fn active_filter_extensions(&self) -> Vec<String> {
        self.active_filter()
            .map(|f| f.extensions.clone())
            .unwrap_or_default()
    }

    /// Update the `Folder:` / `File name:` text input from the current view selection.
    pub fn sync_from_selection(&mut self, selected: &[&FileItem]) {
        self.validation_error = None;
        match self.config.mode {
            PickerMode::SelectFolder => {
                if let Some(dir) = selected
                    .iter()
                    .find(|item| matches!(item.file_type, FileType::Directory))
                {
                    self.name_input.set_text(dir.name.clone());
                } else if selected.is_empty() {
                    self.name_input.set_text(String::new());
                }
            }
            PickerMode::OpenFile | PickerMode::SaveFile => {
                if let Some(file) = selected
                    .iter()
                    .find(|item| !matches!(item.file_type, FileType::Directory))
                {
                    self.name_input.set_text(file.name.clone());
                }
            }
            PickerMode::OpenFiles => {
                let files: Vec<&FileItem> = selected
                    .iter()
                    .copied()
                    .filter(|item| !matches!(item.file_type, FileType::Directory))
                    .collect();
                if files.len() == 1 {
                    self.name_input.set_text(files[0].name.clone());
                } else if files.len() > 1 {
                    let formatted: Vec<String> =
                        files.iter().map(|f| format!("\"{}\"", f.name)).collect();
                    self.name_input.set_text(formatted.join(" "));
                }
            }
        }
    }

    /// Resolve what confirming the picker should do given `current_dir` and `selected`.
    pub fn resolve_selection(
        &self,
        current_dir: &Path,
        selected: &[&FileItem],
    ) -> PickerResolveOutcome {
        let raw = self.name_input.text.trim();
        match self.config.mode {
            PickerMode::SelectFolder => {
                if !raw.is_empty() {
                    let candidate = resolve_candidate_path(current_dir, raw);
                    if candidate.is_dir() {
                        return PickerResolveOutcome::Confirmed(vec![candidate]);
                    }
                    return PickerResolveOutcome::Error(format!(
                        "Folder does not exist: {}",
                        candidate.display()
                    ));
                }
                if selected.len() == 1 && matches!(selected[0].file_type, FileType::Directory) {
                    return PickerResolveOutcome::Confirmed(vec![selected[0]
                        .path
                        .as_path()
                        .to_path_buf()]);
                }
                PickerResolveOutcome::Confirmed(vec![current_dir.to_path_buf()])
            }
            PickerMode::OpenFile => {
                if !raw.is_empty() {
                    let candidate = resolve_candidate_path(current_dir, raw);
                    if candidate.is_dir() {
                        return PickerResolveOutcome::NavigateTo(candidate);
                    }
                    if candidate.is_file() {
                        return PickerResolveOutcome::Confirmed(vec![candidate]);
                    }
                    return PickerResolveOutcome::Error(format!(
                        "File not found: {}",
                        candidate.display()
                    ));
                }
                if let Some(first_file) = selected
                    .iter()
                    .find(|item| !matches!(item.file_type, FileType::Directory))
                {
                    return PickerResolveOutcome::Confirmed(vec![first_file
                        .path
                        .as_path()
                        .to_path_buf()]);
                }
                if let Some(first_dir) = selected
                    .iter()
                    .find(|item| matches!(item.file_type, FileType::Directory))
                {
                    return PickerResolveOutcome::NavigateTo(
                        first_dir.path.as_path().to_path_buf(),
                    );
                }
                PickerResolveOutcome::Error("Select a file to open.".to_string())
            }
            PickerMode::OpenFiles => {
                if !raw.is_empty() {
                    let tokens = parse_multi_file_input(raw);
                    if tokens.len() == 1 {
                        let candidate = resolve_candidate_path(current_dir, &tokens[0]);
                        if candidate.is_dir() {
                            return PickerResolveOutcome::NavigateTo(candidate);
                        }
                    }
                    let mut paths = Vec::with_capacity(tokens.len());
                    for tok in tokens {
                        let candidate = resolve_candidate_path(current_dir, &tok);
                        if !candidate.is_file() {
                            return PickerResolveOutcome::Error(format!(
                                "File not found: {}",
                                candidate.display()
                            ));
                        }
                        paths.push(candidate);
                    }
                    if !paths.is_empty() {
                        return PickerResolveOutcome::Confirmed(paths);
                    }
                }
                let files: Vec<PathBuf> = selected
                    .iter()
                    .filter(|item| !matches!(item.file_type, FileType::Directory))
                    .map(|item| item.path.as_path().to_path_buf())
                    .collect();
                if !files.is_empty() {
                    return PickerResolveOutcome::Confirmed(files);
                }
                if selected.len() == 1 && matches!(selected[0].file_type, FileType::Directory) {
                    return PickerResolveOutcome::NavigateTo(
                        selected[0].path.as_path().to_path_buf(),
                    );
                }
                PickerResolveOutcome::Error("Select one or more files to open.".to_string())
            }
            PickerMode::SaveFile => {
                if raw.is_empty() {
                    return PickerResolveOutcome::Error("Enter a file name to save.".to_string());
                }
                let mut candidate = resolve_candidate_path(current_dir, raw);
                if candidate.is_dir() {
                    return PickerResolveOutcome::NavigateTo(candidate);
                }
                if candidate.extension().is_none()
                    && let Some(filter) = self.active_filter()
                    && let Some(ext) = filter.extensions.first()
                {
                    candidate.set_extension(ext);
                }
                PickerResolveOutcome::Confirmed(vec![candidate])
            }
        }
    }
}

fn resolve_candidate_path(current_dir: &Path, raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        p
    } else {
        current_dir.join(p)
    }
}

fn parse_multi_file_input(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut token = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                token.push(c);
            }
            if !token.is_empty() {
                out.push(token);
            }
        } else {
            let mut token = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                token.push(c);
                chars.next();
            }
            if !token.is_empty() {
                out.push(token);
            }
        }
    }
    out
}

/// Compact dialog title bar replacing `TabBarView` in Picker mode.
pub struct PickerTitleBarView;

impl PickerTitleBarView {
    pub fn build(title: &str, view: Entity<AppWindow>) -> impl IntoElement {
        let palette = ThemePalette::current();
        let title_owned = title.to_string();
        let view_drag = view.clone();
        let view_close = view;

        div()
            .id("picker-title-bar")
            .w_full()
            .h(px(36.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .pl(px(14.0))
            .bg(rgba(UiConstants::BG_TAB_BAR_RGBA))
            .child(
                div()
                    .id("picker-title-drag-area")
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_grow(1.0)
                    .h_full()
                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                        crate::ui::components::tab_bar::handle_titlebar_drag_mouse_down(
                            ev.click_count,
                            window,
                            cx,
                            &view_drag,
                        );
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(palette.text_primary_rgba))
                            .child(title_owned),
                    ),
            )
            .child(
                div()
                    .id("picker-title-close-btn")
                    .w(px(46.0))
                    .h(px(36.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(rgba(palette.text_primary_rgba))
                    .hover(|s| s.bg(rgba(0xC42B1CFF)).text_color(rgba(0xFFFFFFFF)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        view_close.update(cx, |this, cx| {
                            this.cancel_picker(cx);
                        });
                    })
                    .child("✕"),
            )
    }
}

/// Bottom dialog bar with `Folder:`/`File name:` input, filter dropdown, and action buttons.
pub struct PickerFooterView;

impl PickerFooterView {
    pub fn build(picker: &PickerState, view: Entity<AppWindow>) -> impl IntoElement {
        let palette = ThemePalette::current();
        let mode = picker.config.mode;
        let show_filters = !mode.is_folder_only() && !picker.config.filters.is_empty();
        let active_filter_label = picker
            .active_filter()
            .map(|f| f.label.clone())
            .unwrap_or_else(|| "All Files (*.*)".to_string());

        let mut input_style = TextInputStyle::dialog();
        input_style.font_size = 12.5;
        input_style.min_height = 30.0;
        input_style.max_height = Some(30.0);
        input_style.padding_y = 4.0;
        if palette.is_dark {
            input_style.bg = 0x181818E8;
            input_style.bg_focused = 0x181818FF;
            input_style.border_color = 0xFFFFFF24;
            input_style.border_focused_color = palette.accent_rgba;
        } else {
            input_style.text_color = 0x1A1A1AFF;
            input_style.placeholder_color = 0x6E6E6EFF;
            input_style.cursor_color = 0x1A1A1AFF;
            input_style.bg = 0xFFFFFFEA;
            input_style.bg_focused = 0xFFFFFFFF;
            input_style.border_color = 0x00000024;
            input_style.border_focused_color = palette.accent_rgba;
        }

        let access: crate::ui::components::text_input::TextInputMutator =
            Rc::new(|app: &mut AppWindow| -> Option<&mut TextInputState> {
                app.state.picker.as_mut().map(|p| &mut p.name_input)
            });
        let focus_hook = Rc::new(
            |app: &mut AppWindow, window: &mut Window, cx: &mut Context<AppWindow>| {
                app.dismiss_omnibar(cx);
                app.commit_rename_if_active(cx);
                if let Some(ref mut p) = app.state.picker {
                    p.name_input_focused = true;
                    p.filter_dropdown_open = false;
                }
                if let Some(ref focus) = app.state.main_focus {
                    window.focus(focus, cx);
                }
                cx.notify();
            },
        );

        let name_box = render_text_input(
            "picker-name-input",
            &picker.name_input,
            if mode.is_folder_only() {
                "Enter folder path or select from list"
            } else {
                "Enter file name"
            },
            picker.name_input_focused,
            false,
            TextInputMode::SingleLine,
            input_style,
            view.clone(),
            access,
            Some(focus_hook),
        );

        let view_filter = view.clone();
        let view_confirm = view.clone();
        let view_cancel = view.clone();

        let btn_secondary_bg = if palette.is_dark {
            0xFFFFFF12
        } else {
            0x0000000C
        };
        let btn_secondary_hover = if palette.is_dark {
            0xFFFFFF1E
        } else {
            0x00000016
        };
        let btn_border = if palette.is_dark {
            0xFFFFFF22
        } else {
            0x00000022
        };

        let mut row1 = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(72.0))
                    .flex_shrink_0()
                    .text_size(px(12.5))
                    .text_color(rgba(palette.text_primary_rgba))
                    .text_right()
                    .child(mode.input_label()),
            )
            .child(div().flex_grow(1.0).min_w(px(120.0)).child(name_box));

        if show_filters {
            row1 = row1.child(
                div()
                    .id("picker-filter-dropdown-btn")
                    .w(px(190.0))
                    .h(px(30.0))
                    .px(px(10.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .rounded(px(5.0))
                    .bg(rgba(btn_secondary_bg))
                    .border_1()
                    .border_color(rgba(btn_border))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(btn_secondary_hover)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        view_filter.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.state.picker {
                                p.filter_dropdown_open = !p.filter_dropdown_open;
                                p.name_input_focused = false;
                                cx.notify();
                            }
                        });
                    })
                    .child(
                        div()
                            .flex_grow(1.0)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.text_primary_rgba))
                            .child(active_filter_label),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgba(palette.text_secondary_rgba))
                            .child("▾"),
                    ),
            );
        }

        let err_el = if let Some(ref err) = picker.validation_error {
            div()
                .flex_grow(1.0)
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .text_color(rgba(0xFF6B6BFF))
                .child(err.clone())
                .into_any_element()
        } else {
            div().flex_grow(1.0).into_any_element()
        };

        let row2 = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(err_el)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .id("picker-confirm-btn")
                            .min_w(px(110.0))
                            .h(px(30.0))
                            .px(px(14.0))
                            .rounded(px(5.0))
                            .bg(rgba(palette.accent_rgba))
                            .border_1()
                            .border_color(rgba(0xFFFFFF28))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                view_confirm.update(cx, |this, cx| {
                                    this.confirm_picker(cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(0xFFFFFFFF))
                                    .child(mode.confirm_label()),
                            ),
                    )
                    .child(
                        div()
                            .id("picker-cancel-btn")
                            .min_w(px(96.0))
                            .h(px(30.0))
                            .px(px(14.0))
                            .rounded(px(5.0))
                            .bg(rgba(btn_secondary_bg))
                            .border_1()
                            .border_color(rgba(btn_border))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(btn_secondary_hover)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                view_cancel.update(cx, |this, cx| {
                                    this.cancel_picker(cx);
                                });
                            })
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(rgba(palette.text_primary_rgba))
                                    .child("Cancel"),
                            ),
                    ),
            );

        div()
            .id("picker-footer-bar")
            .w_full()
            .flex_shrink_0()
            .px(px(16.0))
            .py(px(10.0))
            .bg(rgba(palette.bg_sidebar_rgba))
            .border_t_1()
            .border_color(rgba(palette.card_stroke_rgba))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
            })
            .child(row1)
            .child(row2)
    }

    /// Floating upward dropdown for selecting a file-type filter.
    pub fn render_filter_dropdown_overlay(
        picker: &PickerState,
        view: Entity<AppWindow>,
    ) -> Option<AnyElement> {
        if !picker.filter_dropdown_open
            || picker.config.mode.is_folder_only()
            || picker.config.filters.is_empty()
        {
            return None;
        }
        let palette = ThemePalette::current();
        let mut list = div()
            .id("picker-filter-dropdown-menu")
            .absolute()
            .right(px(16.0))
            .bottom(px(82.0))
            .w(px(240.0))
            .max_h(px(220.0))
            .overflow_hidden()
            .p(px(4.0))
            .rounded(px(7.0))
            .bg(rgba(palette.bg_flyout_rgba))
            .border_1()
            .border_color(rgba(UiConstants::SURFACE_STROKE_FLYOUT_RGBA))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            });

        for (idx, filter) in picker.config.filters.iter().enumerate() {
            let is_active = idx == picker.active_filter_index;
            let view_item = view.clone();
            list = list.child(
                div()
                    .id(("picker-filter-opt", idx))
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(rgba(if is_active {
                        palette.bg_selected_rgba
                    } else {
                        0x00000000
                    }))
                    .hover(|s| s.bg(rgba(palette.bg_hover_rgba)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        view_item.update(cx, |this, cx| {
                            this.set_picker_filter(idx, cx);
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(palette.text_primary_rgba))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(filter.label.clone()),
                    ),
            );
        }

        Some(list.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::path_util::FilesPath;
    use core::prelude::v1::test;

    fn make_item(name: &str, path: &Path, is_dir: bool) -> FileItem {
        FileItem {
            name: name.to_string(),
            path: FilesPath::new(path),
            file_type: if is_dir {
                FileType::Directory
            } else {
                FileType::File
            },
            size: if is_dir { 0 } else { 128 },
            is_hidden: false,
            is_system: false,
            modified: None,
            created: None,
            tags: Vec::new(),
            cloud_status: Default::default(),
        }
    }

    #[test]
    fn test_cli_parsing_picker_and_positional() {
        let args = vec![
            "--picker".to_string(),
            "open-files".to_string(),
            "--title".to_string(),
            "Upload Files".to_string(),
            "--initial-dir".to_string(),
            "C:\\Downloads".to_string(),
            "--filter".to_string(),
            "Images|*.png;*.jpg".to_string(),
            "--filter".to_string(),
            "All Files|*.*".to_string(),
            "--output".to_string(),
            "C:\\temp\\out.txt".to_string(),
        ];
        let (_, cfg) = PickerConfig::from_args(&args);
        let cfg = cfg.expect("expected PickerConfig");
        assert_eq!(cfg.mode, PickerMode::OpenFiles);
        assert_eq!(cfg.title, "Upload Files");
        assert_eq!(cfg.initial_dir, Some(PathBuf::from("C:\\Downloads")));
        assert_eq!(cfg.filters.len(), 2);
        assert_eq!(cfg.filters[0].extensions, vec!["png", "jpg"]);
        assert!(cfg.filters[1].extensions.is_empty());
        assert_eq!(cfg.output_file, Some(PathBuf::from("C:\\temp\\out.txt")));

        let normal_args = vec!["D:\\Projects".to_string()];
        let (pos, cfg2) = PickerConfig::from_args(&normal_args);
        assert_eq!(pos, Some(PathBuf::from("D:\\Projects")));
        assert!(cfg2.is_none());
    }

    #[test]
    fn test_filter_matching() {
        let img = PickerFilter::parse("Images|*.PNG; *.jpg");
        assert!(img.matches_filename("photo.png"));
        assert!(img.matches_filename("pic.JPG"));
        assert!(!img.matches_filename("notes.txt"));
        assert!(!img.matches_filename("noext"));

        let all = PickerFilter::all_files();
        assert!(all.matches_filename("anything.bin"));
        assert!(all.matches_filename("README"));
    }

    #[test]
    fn test_resolve_select_folder_and_open_save_modes() {
        let temp = tempfile::tempdir().unwrap();
        let sub = temp.path().join("docs");
        std::fs::create_dir(&sub).unwrap();
        let file_a = temp.path().join("report.pdf");
        let file_b = temp.path().join("notes.txt");
        std::fs::write(&file_a, b"a").unwrap();
        std::fs::write(&file_b, b"b").unwrap();

        let item_sub = make_item("docs", &sub, true);
        let item_a = make_item("report.pdf", &file_a, false);
        let item_b = make_item("notes.txt", &file_b, false);

        // SelectFolder: empty input + no selection -> current_dir
        let mut st_folder = PickerState::new(PickerConfig {
            mode: PickerMode::SelectFolder,
            title: "Select Folder".into(),
            initial_dir: None,
            default_name: None,
            filters: vec![],
            output_file: None,
        });
        assert_eq!(
            st_folder.resolve_selection(temp.path(), &[]),
            PickerResolveOutcome::Confirmed(vec![temp.path().to_path_buf()])
        );

        // SelectFolder: selecting a folder updates name_input and resolves to it
        st_folder.sync_from_selection(&[&item_sub]);
        assert_eq!(st_folder.name_input.text, "docs");
        assert_eq!(
            st_folder.resolve_selection(temp.path(), &[&item_sub]),
            PickerResolveOutcome::Confirmed(vec![sub.clone()])
        );

        // OpenFile: typed folder name navigates into it; valid file confirms
        let mut st_open = PickerState::new(PickerConfig {
            mode: PickerMode::OpenFile,
            title: "Open".into(),
            initial_dir: None,
            default_name: None,
            filters: vec![PickerFilter::all_files()],
            output_file: None,
        });
        st_open.name_input.set_text("docs");
        assert_eq!(
            st_open.resolve_selection(temp.path(), &[]),
            PickerResolveOutcome::NavigateTo(sub.clone())
        );
        st_open.name_input.set_text("report.pdf");
        assert_eq!(
            st_open.resolve_selection(temp.path(), &[]),
            PickerResolveOutcome::Confirmed(vec![file_a.clone()])
        );

        // OpenFiles: multi selection formats quoted string and resolves all files
        let mut st_multi = PickerState::new(PickerConfig {
            mode: PickerMode::OpenFiles,
            title: "Open".into(),
            initial_dir: None,
            default_name: None,
            filters: vec![PickerFilter::all_files()],
            output_file: None,
        });
        st_multi.sync_from_selection(&[&item_a, &item_b]);
        assert_eq!(st_multi.name_input.text, "\"report.pdf\" \"notes.txt\"");
        assert_eq!(
            st_multi.resolve_selection(temp.path(), &[&item_a, &item_b]),
            PickerResolveOutcome::Confirmed(vec![file_a.clone(), file_b.clone()])
        );

        // SaveFile: appends default extension from active filter when omitted
        let st_save = PickerState::new(PickerConfig {
            mode: PickerMode::SaveFile,
            title: "Save As".into(),
            initial_dir: None,
            default_name: Some("export".into()),
            filters: vec![PickerFilter::parse("PDF|*.pdf")],
            output_file: None,
        });
        assert_eq!(
            st_save.resolve_selection(temp.path(), &[]),
            PickerResolveOutcome::Confirmed(vec![temp.path().join("export.pdf")])
        );
    }
}
