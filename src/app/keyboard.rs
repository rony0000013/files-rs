use super::*;

impl AppWindow {
    /// Unified keyboard handler for the omnibar breadcrumb chevron dropdown.
    /// Uses `keystroke.key_char` when available so uppercase, spaces, and symbols all work.
    pub fn handle_breadcrumb_dropdown_key(
        &mut self,
        keystroke: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) {
        if !self.state.nav_bar.breadcrumb_dropdown_open {
            return;
        }
        let key = keystroke.key.as_str();
        match key {
            "escape" | "Escape" => {
                self.state.nav_bar.close_breadcrumb_dropdown();
                cx.notify();
            }
            "enter" | "return" | "Enter" | "Return" => {
                if let Some(idx) = self.state.nav_bar.breadcrumb_dropdown_selected {
                    let filtered = self.state.nav_bar.breadcrumb_dropdown_filtered_siblings();
                    if let Some((_, path)) = filtered.get(idx) {
                        let path = (*path).clone();
                        let ctrl = keystroke.modifiers.control;
                        self.state.nav_bar.close_breadcrumb_dropdown();
                        if ctrl {
                            self.open_path_in_new_tab(path, cx);
                        } else {
                            self.navigate(path, cx);
                        }
                    }
                }
            }
            "up" | "Up" => {
                let count = self
                    .state
                    .nav_bar
                    .breadcrumb_dropdown_filtered_siblings()
                    .len();
                if count > 0 {
                    let current = self.state.nav_bar.breadcrumb_dropdown_selected.unwrap_or(0);
                    self.state.nav_bar.breadcrumb_dropdown_selected = Some(if current > 0 {
                        current - 1
                    } else {
                        count - 1
                    });
                    cx.notify();
                }
            }
            "down" | "Down" => {
                let count = self
                    .state
                    .nav_bar
                    .breadcrumb_dropdown_filtered_siblings()
                    .len();
                if count > 0 {
                    let current = self.state.nav_bar.breadcrumb_dropdown_selected.unwrap_or(0);
                    self.state.nav_bar.breadcrumb_dropdown_selected =
                        Some(if current + 1 < count { current + 1 } else { 0 });
                    cx.notify();
                }
            }
            "backspace" | "Backspace" => {
                if keystroke.modifiers.control {
                    self.state.nav_bar.breadcrumb_dropdown_filter.clear();
                } else {
                    self.state.nav_bar.breadcrumb_dropdown_filter.pop();
                }
                let visible = self.state.nav_bar.breadcrumb_dropdown_filtered_count();
                self.state.nav_bar.breadcrumb_dropdown_selected =
                    if visible == 0 { None } else { Some(0) };
                cx.notify();
            }
            _ => {
                if !keystroke.modifiers.control
                    && !keystroke.modifiers.alt
                    && !keystroke.modifiers.platform
                {
                    let ch_opt = keystroke.key_char.as_deref().filter(|s| !s.is_empty());
                    let fallback = if keystroke.key.chars().count() == 1 {
                        Some(keystroke.key.as_str())
                    } else if key.eq_ignore_ascii_case("space") {
                        Some(" ")
                    } else {
                        None
                    };
                    if let Some(text) = ch_opt.or(fallback)
                        && text.chars().all(|c| !c.is_control())
                    {
                        self.state.nav_bar.breadcrumb_dropdown_filter.push_str(text);
                        let visible = self.state.nav_bar.breadcrumb_dropdown_filtered_count();
                        self.state.nav_bar.breadcrumb_dropdown_selected =
                            if visible == 0 { None } else { Some(0) };
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Handle a keyboard event by dispatching to the appropriate handler.
    pub fn handle_key_event(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        let key_combo =
            crate::core::action_registry::from_gpui_keystroke(keystroke);

        use crate::ui::components::dialogs::DialogType;

        // Escape closes any open floating text-field context menu or radial dial first
        if self.state.radial_dial.is_some()
            && keystroke.key.as_str().eq_ignore_ascii_case("escape")
        {
            self.state.radial_dial = None;
            cx.notify();
            return;
        }
        // Ctrl+Shift+T opens Filee-style Radial "Donut" Dial for selected files
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && !keystroke.modifiers.alt
            && keystroke.key.as_str().eq_ignore_ascii_case("t")
            && crate::core::file_tools::radial_dial_enabled()
        {
            let pv = self.state.active_view();
            let paths: Vec<std::path::PathBuf> = pv
                .selected_indices
                .iter()
                .filter_map(|&i| pv.items.get(i))
                .map(|it| it.path.as_path().to_path_buf())
                .collect();
            let center = gpui::point(
                px(f32::from(self.state.last_window_size.width) * 0.5),
                px(f32::from(self.state.last_window_size.height) * 0.5),
            );
            self.open_radial_dial(center, paths, cx);
            return;
        }
        if self.state.text_context_menu.is_some()
            && keystroke.key.as_str().eq_ignore_ascii_case("escape")
        {
            self.state.text_context_menu = None;
            cx.notify();
            return;
        }

        // Escape during an active tab drag cancels the drag and restores the tab to its initial slot
        if self.state.tab_drag.is_dragging
            && keystroke.key.as_str().eq_ignore_ascii_case("escape")
        {
            self.cancel_tab_drag(cx);
            return;
        }

        // Intercept keyboard input while the omnibar breadcrumb chevron dropdown is open
        if self.state.nav_bar.breadcrumb_dropdown_open {
            self.handle_breadcrumb_dropdown_key(keystroke, cx);
            return;
        }

        // Intercept Key & Mouse Combination Recorder before any global shortcuts
        if self.state.settings_ui.recorder.is_some() {
            let key = keystroke.key.as_str();
            if !keystroke.modifiers.modified() && key.eq_ignore_ascii_case("escape") {
                self.state.settings_ui.recorder = None;
                cx.notify();
                return;
            }
            if !keystroke.modifiers.modified()
                && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
                && self
                    .state
                    .settings_ui
                    .recorder
                    .as_ref()
                    .and_then(|r| r.recorded_combo.as_ref())
                    .is_some()
                {
                    self.commit_keybinding_recorder(cx);
                    return;
                }
            // Ignore bare modifier key presses
            let k_lower = key.to_ascii_lowercase();
            if !matches!(
                k_lower.as_str(),
                "control" | "ctrl" | "shift" | "alt" | "win" | "super" | "meta" | "platform"
            ) && !key_combo.is_empty()
            {
                self.record_candidate_binding(key_combo, cx);
            }
            return;
        }

        // Menu key (VK_APPS) / Shift+F10: open the context menu when no modal dialog is open
        let key_name = keystroke.key.as_str();
        if self.state.active_dialog.is_none()
            && !self.is_any_text_input_active()
            && (key_name == "menu"
                || (key_name.eq_ignore_ascii_case("f10") && keystroke.modifiers.shift))
        {
            let vp = window.viewport_size();
            let pos = gpui::Point {
                x: (vp.width - gpui::px(250.0)) / 2.0,
                y: vp.height * 0.4,
            };
            let first_selected = self
                .state
                .active_view()
                .selected_indices
                .iter()
                .next()
                .copied();
            self.show_context_menu(first_selected, pos, window, cx);
            return;
        }

        // Ctrl+Tab / Ctrl+Shift+Tab and Ctrl+PageDown / Ctrl+PageUp: cycle tabs
        if keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
            && !self.is_any_text_input_active()
            && self.state.active_dialog.is_none()
        {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("tab") {
                if keystroke.modifiers.shift {
                    self.cycle_tab_prev(cx);
                } else {
                    self.cycle_tab_next(cx);
                }
                return;
            }
            if key.eq_ignore_ascii_case("pagedown") {
                if keystroke.modifiers.shift {
                    self.move_active_tab_right(cx);
                } else {
                    self.cycle_tab_next(cx);
                }
                return;
            }
            if key.eq_ignore_ascii_case("pageup") {
                if keystroke.modifiers.shift {
                    self.move_active_tab_left(cx);
                } else {
                    self.cycle_tab_prev(cx);
                }
                return;
            }
            if keystroke.modifiers.shift
                && !self.is_any_text_input_active()
                && (key.eq_ignore_ascii_case("left") || key.eq_ignore_ascii_case("arrowleft"))
            {
                self.move_active_tab_left(cx);
                return;
            }
            if keystroke.modifiers.shift
                && !self.is_any_text_input_active()
                && (key.eq_ignore_ascii_case("right") || key.eq_ignore_ascii_case("arrowright"))
            {
                self.move_active_tab_right(cx);
                return;
            }
        }

        // Ctrl+1..8: switch to tab 1..8; Ctrl+9: switch to last tab (Files-community parity)
        if keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
            && !keystroke.modifiers.shift
            && !self.is_any_text_input_active()
            && self.state.active_dialog.is_none()
        {
            let key = keystroke.key.as_str();
            if key == "9" {
                let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
                if tab_count > 0 {
                    self.switch_tab(tab_count - 1, cx);
                    return;
                }
            } else if let Some(digit) = key.chars().next().and_then(|c| c.to_digit(10)) {
                let tab_count = self.state.navigation.read(cx).tabs.tabs.len();
                if (1..=8).contains(&digit) {
                    let idx = (digit - 1) as usize;
                    if idx < tab_count {
                        self.switch_tab(idx, cx);
                        return;
                    }
                }
            }
        }

        // Intercept keyboard navigation when Status Center flyout is open
        if matches!(
            self.state.active_dialog,
            Some(DialogType::StatusCenter { .. })
        ) {
            let key = keystroke.key.as_str();
            let total_cards = self.state.status_center.conflicts.len()
                + self.state.status_center.jobs.len()
                + self.state.status_center.notifications.len();
            match key.to_lowercase().as_str() {
                "escape" => {
                    self.state.status_center.is_open = false;
                    self.close_dialog(cx);
                    return;
                }
                "up" | "arrowup" => {
                    if total_cards > 0 {
                        if self.state.status_center.selected_index > 0 {
                            self.state.status_center.selected_index -= 1;
                        } else {
                            self.state.status_center.selected_index = total_cards - 1;
                        }
                        self.sync_status_center_dialog();
                        cx.notify();
                    }
                    return;
                }
                "down" | "arrowdown" => {
                    if total_cards > 0 {
                        self.state.status_center.selected_index =
                            (self.state.status_center.selected_index + 1) % total_cards;
                        self.sync_status_center_dialog();
                        cx.notify();
                    }
                    return;
                }
                "tab" | "right" | "arrowright" => {
                    use crate::ui::components::status_center::StatusCenterFilter;
                    self.state.status_center.active_filter =
                        match self.state.status_center.active_filter {
                            StatusCenterFilter::All => StatusCenterFilter::Active,
                            StatusCenterFilter::Active => StatusCenterFilter::Completed,
                            StatusCenterFilter::Completed => StatusCenterFilter::Alerts,
                            StatusCenterFilter::Alerts => StatusCenterFilter::All,
                        };
                    self.state.status_center.selected_index = 0;
                    self.sync_status_center_dialog();
                    cx.notify();
                    return;
                }
                "left" | "arrowleft" => {
                    use crate::ui::components::status_center::StatusCenterFilter;
                    self.state.status_center.active_filter =
                        match self.state.status_center.active_filter {
                            StatusCenterFilter::All => StatusCenterFilter::Alerts,
                            StatusCenterFilter::Active => StatusCenterFilter::All,
                            StatusCenterFilter::Completed => StatusCenterFilter::Active,
                            StatusCenterFilter::Alerts => StatusCenterFilter::Completed,
                        };
                    self.state.status_center.selected_index = 0;
                    self.sync_status_center_dialog();
                    cx.notify();
                    return;
                }
                "space" => {
                    let job_idx = self.state.status_center.selected_index;
                    if let Some(job) = self.state.status_center.jobs.iter().rev().nth(job_idx) {
                        let id = job.id;
                        if job.is_running_or_paused() {
                            self.toggle_pause_job(id, cx);
                        } else {
                            self.state.status_center.toggle_expanded(id);
                            self.sync_status_center_dialog();
                            cx.notify();
                        }
                    }
                    return;
                }
                "e" => {
                    let job_idx = self.state.status_center.selected_index;
                    if let Some(job) = self.state.status_center.jobs.iter().rev().nth(job_idx) {
                        let id = job.id;
                        self.state.status_center.toggle_expanded(id);
                        self.sync_status_center_dialog();
                        cx.notify();
                    }
                    return;
                }
                "enter" | "return" => {
                    let job_idx = self.state.status_center.selected_index;
                    if let Some(job) = self.state.status_center.jobs.iter().rev().nth(job_idx) {
                        if let Some(dest) = job.destination_path.clone() {
                            self.state.status_center.is_open = false;
                            self.close_dialog(cx);
                            self.navigate(dest, cx);
                        } else {
                            let id = job.id;
                            self.state.status_center.toggle_expanded(id);
                            self.sync_status_center_dialog();
                            cx.notify();
                        }
                    }
                    return;
                }
                "delete" | "backspace" => {
                    let job_idx = self.state.status_center.selected_index;
                    if let Some(job) = self.state.status_center.jobs.iter().rev().nth(job_idx) {
                        let id = job.id;
                        if job.is_running_or_paused() {
                            self.state.progress_engine.request_cancel(id);
                        } else {
                            self.state.status_center.jobs.retain(|j| j.id != id);
                            self.state.status_center.expanded.retain(|e| *e != id);
                            self.sync_status_center_dialog();
                        }
                        cx.notify();
                    }
                    return;
                }
                "c" => {
                    self.state.status_center.clear_finished();
                    self.sync_status_center_dialog();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Intercept Navigation Bar / Omnibar input typing & keyboard shortcuts
        // (only when no modal dialog is open so modals never lose keystrokes to the omnibar)
        let is_nav_bar_active = self.state.nav_bar.is_focused() && self.state.active_dialog.is_none();

        if is_nav_bar_active {
            use crate::ui::components::navigation_bar::{OmnibarMode, SuggestionKind};
            let key = keystroke.key.as_str();
            let key_lower = key.to_lowercase();
            let ctrl = keystroke.modifiers.control;
            let shift = keystroke.modifiers.shift;
            let alt = keystroke.modifiers.alt;

            // Alt+1 / Alt+2 / Alt+3: direct Omnibar mode switching
            if alt && !ctrl {
                match key_lower.as_str() {
                    "1" => {
                        self.activate_omnibar_path_mode(cx);
                        return;
                    }
                    "2" => {
                        self.activate_omnibar_command_mode(cx);
                        return;
                    }
                    "3" => {
                        self.activate_omnibar_search_mode(cx);
                        return;
                    }
                    "r" => {
                        self.toggle_search_option("regex", cx);
                        return;
                    }
                    "c" => {
                        self.toggle_search_option("case", cx);
                        return;
                    }
                    "t" => {
                        self.toggle_search_option("content", cx);
                        return;
                    }
                    "m" => {
                        self.toggle_search_option("metadata", cx);
                        return;
                    }
                    "s" => {
                        self.toggle_search_option("recursive", cx);
                        return;
                    }
                    _ => {}
                }
            }

            // Ctrl+L / Ctrl+F / Ctrl+Shift+P while already inside Omnibar switches modes cleanly
            if ctrl && !alt && !keystroke.modifiers.platform {
                match key_lower.as_str() {
                    "l" => {
                        self.activate_omnibar_path_mode(cx);
                        return;
                    }
                    "f" | "e" => {
                        self.activate_omnibar_search_mode(cx);
                        return;
                    }
                    "p" if shift => {
                        self.activate_omnibar_command_mode(cx);
                        return;
                    }
                    _ => {}
                }
            }

            match key_lower.as_str() {
                "escape" => {
                    // Files-community Omnibar.Events.cs parity:
                    // If a suggestion was selected via arrow keys, first Escape reverts to user input
                    // and closes the popup; next Escape exits Omnibar focus completely.
                    if self.state.nav_bar.show_suggestions
                        && self.state.nav_bar.selected_suggestion_index.is_some()
                        && !matches!(
                            self.state.nav_bar.omnibar_mode,
                            OmnibarMode::CommandPalette
                        )
                    {
                        self.state.nav_bar.revert_to_user_input();
                        self.state.nav_bar.show_suggestions = false;
                        cx.notify();
                    } else if matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Search)
                        || self.state.main_view.search_state.is_searching
                        || !self.state.main_view.filter_text.is_empty()
                    {
                        self.clear_search(cx);
                    } else {
                        self.dismiss_omnibar(cx);
                    }
                    return;
                }
                "enter" | "return" => {
                    self.handle_suggestion_confirm_with_modifiers(ctrl, shift, alt, cx);
                    cx.notify();
                    return;
                }
                "up" | "arrowup" if !shift => {
                    if !self.state.nav_bar.suggestions.is_empty() {
                        self.state.nav_bar.show_suggestions = true;
                        let len = self.state.nav_bar.suggestions.len();
                        match self.state.nav_bar.selected_suggestion_index {
                            Some(0) => {
                                self.state.nav_bar.revert_to_user_input();
                            }
                            Some(cur) => {
                                let next = cur - 1;
                                self.state.nav_bar.selected_suggestion_index = Some(next);
                                self.preview_selected_suggestion(next);
                            }
                            None => {
                                let next = len - 1;
                                self.state.nav_bar.selected_suggestion_index = Some(next);
                                self.preview_selected_suggestion(next);
                            }
                        }
                        cx.notify();
                    }
                    return;
                }
                "down" | "arrowdown" if !shift => {
                    if !self.state.nav_bar.suggestions.is_empty() {
                        self.state.nav_bar.show_suggestions = true;
                        let len = self.state.nav_bar.suggestions.len();
                        match self.state.nav_bar.selected_suggestion_index {
                            Some(cur) if cur + 1 < len => {
                                let next = cur + 1;
                                self.state.nav_bar.selected_suggestion_index = Some(next);
                                self.preview_selected_suggestion(next);
                            }
                            Some(_) => {
                                self.state.nav_bar.revert_to_user_input();
                            }
                            None => {
                                self.state.nav_bar.selected_suggestion_index = Some(0);
                                self.preview_selected_suggestion(0);
                            }
                        }
                        cx.notify();
                    }
                    return;
                }
                "pageup" => {
                    if self.state.nav_bar.show_suggestions
                        && !self.state.nav_bar.suggestions.is_empty()
                    {
                        let cur = self.state.nav_bar.selected_suggestion_index.unwrap_or(0);
                        let next = cur.saturating_sub(5);
                        self.state.nav_bar.selected_suggestion_index = Some(next);
                        self.preview_selected_suggestion(next);
                        cx.notify();
                    }
                    return;
                }
                "pagedown" => {
                    if self.state.nav_bar.show_suggestions
                        && !self.state.nav_bar.suggestions.is_empty()
                    {
                        let len = self.state.nav_bar.suggestions.len();
                        let cur = self.state.nav_bar.selected_suggestion_index.unwrap_or(0);
                        let next = (cur + 5).min(len.saturating_sub(1));
                        self.state.nav_bar.selected_suggestion_index = Some(next);
                        self.preview_selected_suggestion(next);
                        cx.notify();
                    }
                    return;
                }
                "right" | "arrowright"
                    if !shift
                        && self.state.nav_bar.text_input.selection_range().is_none()
                        && self.state.nav_bar.text_input.cursor
                            >= self.state.nav_bar.text_input.len_chars()
                        && self.state.nav_bar.ghost_prediction.is_some() =>
                {
                    if self.state.nav_bar.accept_ghost_prediction() {
                        if matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Search) {
                            let q = self.state.nav_bar.search_query.clone();
                            self.update_search(q, cx);
                        }
                        self.refresh_omnibar_suggestions(cx);
                    }
                    return;
                }
                "tab" => {
                    // 1. If a suggestion is highlighted, autocomplete it into the input box
                    if let Some(idx) = self.state.nav_bar.selected_suggestion_index
                        && let Some(suggestion) = self.state.nav_bar.suggestions.get(idx).cloned() {
                            match suggestion.kind {
                                SuggestionKind::Path { path } => {
                                    let mut p_str = path.to_string_lossy().to_string();
                                    if path.as_path().is_dir()
                                        && !p_str.ends_with('\\')
                                        && !p_str.ends_with('/')
                                    {
                                        p_str.push(std::path::MAIN_SEPARATOR);
                                    }
                                    self.state.nav_bar.set_active_text(p_str, false);
                                    self.state.nav_bar.selected_suggestion_index = None;
                                    self.refresh_omnibar_suggestions(cx);
                                }
                                SuggestionKind::SearchHistory { query } => {
                                    self.state.nav_bar.set_active_text(query.clone(), false);
                                    self.state.nav_bar.selected_suggestion_index = None;
                                    self.update_search(query, cx);
                                    self.refresh_omnibar_suggestions(cx);
                                }
                                SuggestionKind::AqsFilter { token } => {
                                    self.apply_aqs_filter_suggestion(&token, cx);
                                }
                                SuggestionKind::SearchItem { path, .. } => {
                                    let name = path
                                        .as_path()
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    self.state.nav_bar.set_active_text(name.clone(), false);
                                    self.update_search(name, cx);
                                    self.refresh_omnibar_suggestions(cx);
                                }
                                SuggestionKind::Command { .. } => {
                                    self.state
                                        .nav_bar
                                        .set_active_text(suggestion.label, false);
                                    self.refresh_omnibar_suggestions(cx);
                                }
                            }
                            return;
                        }
                    // 2. Otherwise accept FilePilot inline predictive ghost completion
                    if self.state.nav_bar.accept_ghost_prediction() {
                        if matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Search) {
                            let q = self.state.nav_bar.search_query.clone();
                            self.update_search(q, cx);
                        }
                        self.refresh_omnibar_suggestions(cx);
                        return;
                    }
                    // 3. Otherwise select the first suggestion in the dropdown
                    if !self.state.nav_bar.suggestions.is_empty() {
                        self.state.nav_bar.selected_suggestion_index = Some(0);
                        self.preview_selected_suggestion(0);
                        cx.notify();
                    }
                    return;
                }
                "delete" if shift => {
                    // Shift+Delete removes a highlighted SearchHistory item
                    if let Some(idx) = self.state.nav_bar.selected_suggestion_index
                        && let Some(SuggestionKind::SearchHistory { query }) =
                            self.state.nav_bar.suggestions.get(idx).map(|s| s.kind.clone())
                        {
                            self.state.nav_bar.remove_search_history_item(&query);
                            self.refresh_omnibar_suggestions(cx);
                            return;
                        }
                }
                _ => {}
            }

            // Prefix mode switching: typing `>` or `?` at start of Path Mode switches to
            // Command Palette or Search Mode automatically!
            if !ctrl && !alt && !keystroke.modifiers.platform {
                let typed_str = keystroke.key_char.as_deref().unwrap_or(key);
                if matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Path)
                    && (self.state.nav_bar.text_input.is_all_selected()
                        || self.state.nav_bar.edit_text.is_empty())
                {
                    if typed_str == ">" {
                        self.activate_omnibar_command_mode(cx);
                        return;
                    } else if typed_str == "?" {
                        self.activate_omnibar_search_mode(cx);
                        return;
                    }
                }
            }

            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                disallow_filename_chars: false,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            match self.state.nav_bar.text_input.handle_keystroke(keystroke, cx, &opts) {
                TextInputKeyOutcome::Changed => {
                    self.state.nav_bar.sync_mode_from_text_input();
                    self.state.nav_bar.selected_suggestion_index = None;
                    self.state.nav_bar.show_suggestions = true;
                    if matches!(self.state.nav_bar.omnibar_mode, OmnibarMode::Search) {
                        let query = self.state.nav_bar.search_query.clone();
                        self.update_search(query, cx);
                    }
                    self.refresh_omnibar_suggestions(cx);
                }
                TextInputKeyOutcome::Handled => {
                    self.state.nav_bar.sync_mode_from_text_input();
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        // Keybinding recorder was already handled at the top of `handle_key_event`.
        // Intercept Settings sidebar search, Actions filter search, New Tag name input, or Custom Terminal inputs
        if matches!(
            self.state.main_view.target,
            crate::ui::views::main_view::ViewTarget::Settings
        ) && (self.state.settings_ui.search_focused
            || self.state.settings_ui.actions_search_focused
            || self.state.settings_ui.is_creating_tag
            || self.state.settings_ui.terminal_focused_field.is_some())
        {
            use crate::ui::components::text_input::{TextInputKeyOptions, TextInputKeyOutcome};
            let is_term_path =
                self.state.settings_ui.terminal_focused_field.as_deref() == Some("path");
            let is_term_args =
                self.state.settings_ui.terminal_focused_field.as_deref() == Some("args");
            let target_input = if is_term_path {
                &mut self.state.settings_ui.custom_terminal_path
            } else if is_term_args {
                &mut self.state.settings_ui.custom_terminal_args
            } else if self.state.settings_ui.is_creating_tag {
                &mut self.state.settings_ui.new_tag_input
            } else if self.state.settings_ui.actions_search_focused {
                &mut self.state.settings_ui.actions_search_input
            } else {
                &mut self.state.settings_ui.search_input
            };
            match target_input.handle_keystroke(keystroke, cx, &TextInputKeyOptions::default()) {
                TextInputKeyOutcome::Cancelled => {
                    if is_term_path || is_term_args {
                        self.state.settings_ui.terminal_focused_field = None;
                    } else if self.state.settings_ui.is_creating_tag {
                        self.state.settings_ui.is_creating_tag = false;
                    } else if self.state.settings_ui.actions_search_focused {
                        self.state.settings_ui.actions_search_focused = false;
                        self.state.settings_ui.clear_actions_search();
                    } else {
                        self.state.settings_ui.search_focused = false;
                        self.state.settings_ui.clear_search();
                    }
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Submitted => {
                    if is_term_path || is_term_args {
                        self.state.settings_ui.terminal_focused_field = None;
                        self.apply_custom_terminal_settings(cx);
                    } else if self.state.settings_ui.is_creating_tag {
                        self.commit_create_tag(cx);
                    } else {
                        self.state.settings_ui.search_focused = false;
                        self.state.settings_ui.actions_search_focused = false;
                        cx.notify();
                    }
                    return;
                }
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => {
                    if is_term_path || is_term_args {
                        self.apply_custom_terminal_settings(cx);
                    } else {
                        self.state.settings_ui.sync_from_inputs();
                    }
                    cx.notify();
                    return;
                }
                TextInputKeyOutcome::Ignored | TextInputKeyOutcome::TabPressed { .. } => {}
            }
        }

        // Intercept DecompressArchive dialog input typing & keyboard shortcuts
        if matches!(
            self.state.active_dialog,
            Some(DialogType::DecompressArchive { .. })
        ) {
            use crate::ui::components::text_input::{TextInputKeyOptions, TextInputKeyOutcome};
            use crate::ui::dialog_services::decompress_dialog::DecompressInputField;
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
                return;
            }
            if key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return") {
                self.execute_decompress_dialog(cx);
                return;
            }

            if let Some(DialogType::DecompressArchive { ref mut state }) =
                self.state.active_dialog
                && let Some(field) = state.focused_field {
                    let is_dest = field == DecompressInputField::Destination;
                    let allow_copy = is_dest || state.show_password;
                    let ti = match field {
                        DecompressInputField::Destination => &mut state.destination_input,
                        DecompressInputField::Password => &mut state.password_input,
                    };
                    let opts = TextInputKeyOptions {
                        allow_copy,
                        ..Default::default()
                    };
                    match ti.handle_keystroke(keystroke, cx, &opts) {
                        TextInputKeyOutcome::TabPressed { .. } => {
                            state.focused_field = Some(if is_dest {
                                DecompressInputField::Password
                            } else {
                                DecompressInputField::Destination
                            });
                            cx.notify();
                            return;
                        }
                        TextInputKeyOutcome::Changed
                        | TextInputKeyOutcome::AutocompleteAccepted
                        | TextInputKeyOutcome::AutocompleteCycle { .. } => {
                            if is_dest {
                                state.sync_destination_from_text();
                            } else {
                                state.sync_password_from_input();
                            }
                            if is_dest {
                                self.refresh_dialog_path_completions(cx);
                            }
                            cx.notify();
                            return;
                        }
                        TextInputKeyOutcome::Handled => {
                            cx.notify();
                            return;
                        }
                        TextInputKeyOutcome::Submitted
                        | TextInputKeyOutcome::Cancelled
                        | TextInputKeyOutcome::Ignored => {}
                    }
                }
        }

        if matches!(
            self.state.active_dialog,
            Some(DialogType::CustomProperties { .. })
        ) {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            use crate::ui::dialog_services::custom_properties_dialog::PropertiesInputField;
            let key = keystroke.key.as_str();

            if key.eq_ignore_ascii_case("escape") {
                let mut had_focus = false;
                if let Some(DialogType::CustomProperties { ref mut state }) =
                    self.state.active_dialog
                    && state.focused_input.is_some() {
                        state.focused_input = None;
                        had_focus = true;
                    }
                if had_focus {
                    cx.notify();
                } else {
                    self.close_dialog(cx);
                }
                return;
            }

            let focused_field = if let Some(DialogType::CustomProperties { ref state }) =
                self.state.active_dialog
            {
                state.focused_input
            } else {
                None
            };

            if focused_field.is_none()
                && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
            {
                self.save_and_close_properties_dialog(cx);
                return;
            }

            if let Some(field) = focused_field
                && let Some(DialogType::CustomProperties { ref mut state }) =
                    self.state.active_dialog
                {
                    let is_comment = field == PropertiesInputField::ShortcutComment;
                    let is_hash = field == PropertiesInputField::HashCompare;
                    let opts = TextInputKeyOptions {
                        mode: if is_comment {
                            TextInputMode::MultiLine {
                                max_lines: None,
                                allow_newlines: true,
                                text_align_center: false,
                            }
                        } else {
                            TextInputMode::SingleLine
                        },
                        disallow_filename_chars: field == PropertiesInputField::ItemName,
                        submit_on_enter: !is_comment,
                        allow_copy: true,
                        ..Default::default()
                    };
                    match state.input_mut(field).handle_keystroke(keystroke, cx, &opts) {
                        TextInputKeyOutcome::Submitted => {
                            if !is_hash {
                                self.save_and_close_properties_dialog(cx);
                            }
                            return;
                        }
                        TextInputKeyOutcome::Changed
                        | TextInputKeyOutcome::AutocompleteAccepted
                        | TextInputKeyOutcome::AutocompleteCycle { .. } => {
                            state.sync_inputs_to_fields();
                            if matches!(
                                field,
                                PropertiesInputField::ShortcutTarget
                                    | PropertiesInputField::ShortcutWorkingDir
                                    | PropertiesInputField::CustomIconPath
                            ) {
                                self.refresh_dialog_path_completions(cx);
                            }
                            cx.notify();
                            return;
                        }
                        TextInputKeyOutcome::Handled => {
                            cx.notify();
                            return;
                        }
                        _ => {}
                    }
                }
        }

        // Intercept AddItem / Rename / ConnectRemote dialog input typing
        if matches!(
            self.state.active_dialog,
            Some(DialogType::AddItem { .. } | DialogType::Rename { .. } | DialogType::ConnectRemote { .. })
        ) {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let is_remote = matches!(self.state.active_dialog, Some(DialogType::ConnectRemote { .. }));
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                disallow_filename_chars: !is_remote,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.active_dialog {
                Some(DialogType::AddItem { ref mut input, .. })
                | Some(DialogType::Rename { ref mut input, .. })
                | Some(DialogType::ConnectRemote { ref mut input }) => {
                    input.handle_keystroke(keystroke, cx, &opts)
                }
                _ => TextInputKeyOutcome::Ignored,
            };
            match outcome {
                TextInputKeyOutcome::Cancelled => {
                    self.close_dialog(cx);
                }
                TextInputKeyOutcome::Submitted => {
                    if matches!(self.state.active_dialog, Some(DialogType::AddItem { .. })) {
                        self.confirm_add_item(cx);
                    } else if matches!(self.state.active_dialog, Some(DialogType::Rename { .. })) {
                        self.confirm_rename_dialog(cx);
                    } else if let Some(DialogType::ConnectRemote { ref input }) =
                        self.state.active_dialog
                    {
                        let raw = input.text.clone();
                        self.confirm_connect_remote(raw, false, cx);
                    } else {
                        self.close_dialog(cx);
                    }
                }
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => {
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::LanShare { .. })) {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
                return;
            }
            if key.eq_ignore_ascii_case("tab") {
                if let Some(DialogType::LanShare {
                    ref mut active_field, ..
                }) = self.state.active_dialog
                {
                    *active_field = if *active_field == 0 { 1 } else { 0 };
                    cx.notify();
                }
                return;
            }
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.active_dialog {
                Some(DialogType::LanShare {
                    ref mut peer_input,
                    ref mut pin_input,
                    active_field,
                    ..
                }) => {
                    if active_field == 0 {
                        peer_input.handle_keystroke(keystroke, cx, &opts)
                    } else {
                        pin_input.handle_keystroke(keystroke, cx, &opts)
                    }
                }
                _ => return,
            };
            match outcome {
                TextInputKeyOutcome::Submitted => self.send_lan_drop_action(cx),
                TextInputKeyOutcome::Changed | TextInputKeyOutcome::Handled => cx.notify(),
                _ => {}
            }
            return;
        }

        if matches!(
            self.state.active_dialog,
            Some(
                DialogType::RenameConflict { .. }
                    | DialogType::DiskUsage { .. }
                    | DialogType::ConfirmDelete { .. }
                    | DialogType::FileDiff { .. }
                    | DialogType::FolderSync { .. }
            )
        ) {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::Conflict { .. })) {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.cancel_active_conflict(cx);
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::BulkRename { .. })) {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("tab") {
                if let Some(DialogType::BulkRename {
                    ref mut focused_field,
                    ..
                }) = self.state.active_dialog
                {
                    *focused_field = 1 - *focused_field;
                    cx.notify();
                }
                return;
            }
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.active_dialog {
                Some(DialogType::BulkRename {
                    ref mut find_input,
                    ref mut replace_input,
                    focused_field,
                    ..
                }) => {
                    if focused_field == 0 {
                        find_input.handle_keystroke(keystroke, cx, &opts)
                    } else {
                        replace_input.handle_keystroke(keystroke, cx, &opts)
                    }
                }
                _ => TextInputKeyOutcome::Ignored,
            };
            match outcome {
                TextInputKeyOutcome::Cancelled => self.close_dialog(cx),
                TextInputKeyOutcome::Submitted => self.confirm_bulk_rename_dialog(cx),
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => cx.notify(),
                _ => {}
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::HashChecker { .. })) {
            let opts = crate::ui::components::text_input::TextInputKeyOptions {
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.active_dialog {
                Some(DialogType::HashChecker { ref mut state }) => {
                    state.expected_input.handle_keystroke(keystroke, cx, &opts)
                }
                _ => crate::ui::components::text_input::TextInputKeyOutcome::Ignored,
            };
            match outcome {
                crate::ui::components::text_input::TextInputKeyOutcome::Cancelled => {
                    self.close_dialog(cx);
                }
                crate::ui::components::text_input::TextInputKeyOutcome::Changed
                | crate::ui::components::text_input::TextInputKeyOutcome::Handled => {
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::FileTools { .. })) {
            let opts = crate::ui::components::text_input::TextInputKeyOptions {
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.active_dialog {
                Some(DialogType::FileTools { ref mut state }) => {
                    let o = state.text_param.handle_keystroke(keystroke, cx, &opts);
                    if matches!(
                        o,
                        crate::ui::components::text_input::TextInputKeyOutcome::Changed
                    ) && matches!(
                        state.action,
                        crate::core::file_tools::FileToolAction::ResizeImage { .. }
                    ) {
                        state.resize_percent = None;
                    }
                    o
                }
                _ => crate::ui::components::text_input::TextInputKeyOutcome::Ignored,
            };
            match outcome {
                crate::ui::components::text_input::TextInputKeyOutcome::Cancelled => {
                    self.close_dialog(cx);
                }
                crate::ui::components::text_input::TextInputKeyOutcome::Submitted => {
                    let run_info = match self.state.active_dialog.take() {
                        Some(DialogType::FileTools { state }) => {
                            Some((state.paths.clone(), state.resolved_action()))
                        }
                        other => {
                            self.state.active_dialog = other;
                            None
                        }
                    };
                    if let Some((paths, action)) = run_info {
                        self.run_file_tool_action(paths, action, cx);
                    }
                    cx.notify();
                }
                crate::ui::components::text_input::TextInputKeyOutcome::Changed
                | crate::ui::components::text_input::TextInputKeyOutcome::AutocompleteAccepted
                | crate::ui::components::text_input::TextInputKeyOutcome::AutocompleteCycle { .. }
                | crate::ui::components::text_input::TextInputKeyOutcome::Handled => {
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        if matches!(
            self.state.active_dialog,
            Some(DialogType::CreateArchive { .. } | DialogType::CreateShortcut { .. })
        ) {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
            } else if key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return") {
                if matches!(self.state.active_dialog, Some(DialogType::CreateArchive { .. })) {
                    self.confirm_create_archive(cx);
                } else {
                    self.confirm_create_shortcut(cx);
                }
            }
            return;
        }

        if matches!(self.state.active_dialog, Some(DialogType::CloneRepo { .. })) {
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
            } else if key.eq_ignore_ascii_case("backspace") {
                if let Some(DialogType::CloneRepo { ref mut state }) = self.state.active_dialog {
                    state.url.pop();
                    cx.notify();
                }
            } else if !keystroke.modifiers.control
                && !keystroke.modifiers.alt
                && !keystroke.modifiers.platform
                && key.chars().count() == 1
            {
                let ch = key.chars().next().unwrap();
                if !ch.is_control()
                    && let Some(DialogType::CloneRepo { ref mut state }) =
                        self.state.active_dialog
                {
                    state.url.push(ch);
                    cx.notify();
                }
            }
            return;
        }

        // Modal key-sink: prevent any keystrokes from leaking behind open dialogs/menus to the file list.
        if self.state.active_dialog.is_some() {
            if keystroke.key.as_str().eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
            }
            return;
        }

        // F4 toggles the embedded tracking terminal/command drawer (Dolphin parity)
        if self.state.active_dialog.is_none()
            && !keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && !keystroke.modifiers.platform
            && keystroke.key.as_str().eq_ignore_ascii_case("f4")
        {
            self.toggle_terminal_drawer(cx);
            return;
        }

        // Route typing / Enter / Escape to the F4 terminal drawer when open & focused
        if self.state.active_dialog.is_none()
            && self.state.terminal_drawer_open
            && self.state.terminal_drawer_focused
        {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let key = keystroke.key.as_str();
            if key.eq_ignore_ascii_case("escape") {
                self.state.terminal_drawer_focused = false;
                self.state.terminal_drawer_open = false;
                cx.notify();
                return;
            }
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            match self
                .state
                .terminal_input
                .handle_keystroke(keystroke, cx, &opts)
            {
                TextInputKeyOutcome::Submitted => {
                    self.execute_terminal_drawer_command(cx);
                }
                TextInputKeyOutcome::Handled | TextInputKeyOutcome::Changed => {
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        // Ctrl+Shift+Enter feeds active Omnibar search suggestions into the pane
        if self.state.active_dialog.is_none()
            && self.state.nav_bar.show_suggestions
            && keystroke.modifiers.control
            && keystroke.modifiers.shift
            && !keystroke.modifiers.alt
            && (keystroke.key.as_str().eq_ignore_ascii_case("enter")
                || keystroke.key.as_str().eq_ignore_ascii_case("return"))
        {
            self.feed_search_results_to_pane(cx);
            return;
        }

        // Ctrl+Shift+W opens the Named Workspace Switcher modal (P3.4)
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && !keystroke.modifiers.alt
            && keystroke.key.as_str().eq_ignore_ascii_case("w")
        {
            self.state.active_dialog = Some(DialogType::WorkspaceSwitcher {
                input: crate::ui::components::text_input::TextInputState::new(""),
            });
            cx.notify();
            return;
        }

        // WorkspaceSwitcher modal keyboard input
        if matches!(
            self.state.active_dialog,
            Some(DialogType::WorkspaceSwitcher { .. })
        ) {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            if keystroke.key.as_str().eq_ignore_ascii_case("escape") {
                self.close_dialog(cx);
                return;
            }
            if keystroke.key.as_str().eq_ignore_ascii_case("enter")
                || keystroke.key.as_str().eq_ignore_ascii_case("return")
            {
                let name = if let Some(DialogType::WorkspaceSwitcher { ref input }) =
                    self.state.active_dialog
                {
                    input.text.trim().to_string()
                } else {
                    String::new()
                };
                if !name.is_empty() {
                    self.save_named_workspace(name, cx);
                }
                self.close_dialog(cx);
                return;
            }
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                submit_on_enter: true,
                disallow_filename_chars: false,
                allow_copy: true,
                tab_autocomplete: false,
                allow_tab_indent: false,
            };
            let mut changed = false;
            if let Some(DialogType::WorkspaceSwitcher { ref mut input }) =
                self.state.active_dialog
                && matches!(
                    input.handle_keystroke(keystroke, cx, &opts),
                    TextInputKeyOutcome::Changed
                )
            {
                changed = true;
            }
            if changed {
                cx.notify();
            }
            return;
        }

        // Multi-key chords (`g h`, `g d`, `g c`, `g p`, `g g`) & KeybindingProfile (`Vim` / `Orthodox`)
        if self.state.active_dialog.is_none()
            && !self.is_any_text_input_active()
            && !keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
        {
            let k = keystroke.key.as_str().to_ascii_lowercase();
            let profile = self
                .state
                .settings
                .read(cx)
                .config()
                .preferences
                .keybinding_profile;

            // Resolve pending chord within 800 ms window
            if let Some((lead, at)) = self.state.pending_chord.take()
                && at.elapsed() <= std::time::Duration::from_millis(800)
            {
                match (lead.as_str(), k.as_str()) {
                    ("g", "h") => {
                        self.navigate(crate::core::path_util::FilesPath::new("Home"), cx);
                        return;
                    }
                    ("g", "d") => {
                        if let Some(dir) = dirs::download_dir() {
                            self.navigate(crate::core::path_util::FilesPath::new(dir), cx);
                        }
                        return;
                    }
                    ("g", "c") => {
                        if let Some(dir) = dirs::document_dir() {
                            self.navigate(crate::core::path_util::FilesPath::new(dir), cx);
                        }
                        return;
                    }
                    ("g", "p") => {
                        if let Some(dir) = dirs::picture_dir() {
                            self.navigate(crate::core::path_util::FilesPath::new(dir), cx);
                        }
                        return;
                    }
                    ("g", "g") => {
                        let pane_focus = self.state.active_pane_focus();
                        let v = self.state.pane_view_mut(pane_focus);
                        if !v.items.is_empty() {
                            v.selected_indices.clear();
                            v.selected_indices.insert(0);
                            cx.notify();
                        }
                        return;
                    }
                    ("d", "d") if profile == crate::config::config::KeybindingProfile::Vim => {
                        self.delete_selected(cx);
                        return;
                    }
                    ("y", "y") if profile == crate::config::config::KeybindingProfile::Vim => {
                        self.copy_selected(cx);
                        return;
                    }
                    _ => {}
                }
            }

            if k == "g" && !keystroke.modifiers.shift {
                self.state.pending_chord = Some(("g".to_string(), std::time::Instant::now()));
                return;
            }

            if profile == crate::config::config::KeybindingProfile::Vim {
                if keystroke.modifiers.shift && k == "g" {
                    let pane_focus = self.state.active_pane_focus();
                    let v = self.state.pane_view_mut(pane_focus);
                    if let Some(last) = v.items.len().checked_sub(1) {
                        v.selected_indices.clear();
                        v.selected_indices.insert(last);
                        cx.notify();
                    }
                    return;
                }
                match k.as_str() {
                    "j" | "k" => {
                        let delta: isize = if k == "j" { 1 } else { -1 };
                        let pane_focus = self.state.active_pane_focus();
                        let v = self.state.pane_view_mut(pane_focus);
                        let count = v.items.len();
                        if count > 0 {
                            let cur = v.selected_indices.iter().next().copied().unwrap_or(0) as isize;
                            let next = (cur + delta).clamp(0, (count - 1) as isize) as usize;
                            v.selected_indices.clear();
                            v.selected_indices.insert(next);
                            cx.notify();
                        }
                        return;
                    }
                    "h" => {
                        self.navigate_up(cx);
                        return;
                    }
                    "l" => {
                        let pane_focus = self.state.active_pane_focus();
                        let target = self
                            .state
                            .pane_view(pane_focus)
                            .selected_indices
                            .iter()
                            .next()
                            .and_then(|&idx| self.state.pane_view(pane_focus).items.get(idx))
                            .map(|it| it.path.clone());
                        if let Some(p) = target {
                            self.navigate(p, cx);
                        }
                        return;
                    }
                    "d" => {
                        self.state.pending_chord = Some(("d".to_string(), std::time::Instant::now()));
                        return;
                    }
                    "y" => {
                        self.state.pending_chord = Some(("y".to_string(), std::time::Instant::now()));
                        return;
                    }
                    "p" => {
                        self.paste(cx);
                        return;
                    }
                    "/" => {
                        let pane_focus = self.state.active_pane_focus();
                        self.state.pane_view_mut(pane_focus).show_filter_bar = true;
                        cx.notify();
                        return;
                    }
                    ":" => {
                        self.open_command_palette(cx);
                        return;
                    }
                    _ => {}
                }
            } else if profile == crate::config::config::KeybindingProfile::Orthodox {
                match k.as_str() {
                    "f3" => {
                        self.toggle_preview_pane(cx);
                        return;
                    }
                    "f5" => {
                        self.copy_selected(cx);
                        return;
                    }
                    "f6" => {
                        self.cut_selected(cx);
                        return;
                    }
                    "f7" => {
                        self.state.active_dialog = Some(DialogType::AddItem {
                            is_folder: true,
                            input: crate::ui::components::text_input::TextInputState::new(""),
                        });
                        cx.notify();
                        return;
                    }
                    "f8" => {
                        self.delete_selected(cx);
                        return;
                    }
                    "tab"
                        if self.state.main_view.pane_type
                            == crate::ui::views::main_view::PaneType::Dual =>
                    {
                        let other = match self.state.active_pane_focus() {
                            crate::core::navigation_manager::PaneFocus::Primary => {
                                crate::core::navigation_manager::PaneFocus::Secondary
                            }
                            crate::core::navigation_manager::PaneFocus::Secondary => {
                                crate::core::navigation_manager::PaneFocus::Primary
                            }
                        };
                        self.focus_pane(other, cx);
                        return;
                    }
                    _ => {}
                }
            }
        }

        // Ctrl+B toggles read-only Branch View (flat recursive folder listing)
        if self.state.active_dialog.is_none()
            && !self.is_any_text_input_active()
            && keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && keystroke.key.as_str().eq_ignore_ascii_case("b")
        {
            self.toggle_branch_view(cx);
            return;
        }

        // Ctrl+I toggles the inline Filter Header bar (`Files-community ToggleFilterHeader` / Dolphin `Ctrl+I`)
        if keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && keystroke.key.as_str().eq_ignore_ascii_case("i")
        {
            let pane_focus = self.state.active_pane_focus();
            let view = self.state.pane_view_mut(pane_focus);
            view.show_filter_bar = !view.show_filter_bar;
            if !view.show_filter_bar && !view.filter_text.is_empty() {
                view.filter_text.clear();
                view.bump_items_revision();
            }
            cx.notify();
            return;
        }
        if self.state.status_bar.git_popover_open {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let opts = TextInputKeyOptions {
                mode: TextInputMode::SingleLine,
                submit_on_enter: true,
                allow_copy: true,
                ..Default::default()
            };
            let outcome = match self.state.status_bar.git_popover_tab {
                0 => self
                    .state
                    .status_bar
                    .git_commit_input
                    .handle_keystroke(keystroke, cx, &opts),
                1 => self
                    .state
                    .status_bar
                    .git_new_branch_input
                    .handle_keystroke(keystroke, cx, &opts),
                _ => {
                    if keystroke.key.as_str().eq_ignore_ascii_case("escape") {
                        TextInputKeyOutcome::Cancelled
                    } else {
                        TextInputKeyOutcome::Ignored
                    }
                }
            };
            match outcome {
                TextInputKeyOutcome::Cancelled => self.close_git_branch_popover(cx),
                TextInputKeyOutcome::Submitted => {
                    if self.state.status_bar.git_popover_tab == 0 {
                        self.git_commit_staged(cx);
                    } else if self.state.status_bar.git_popover_tab == 1 {
                        self.git_create_branch(cx);
                    }
                }
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => cx.notify(),
                _ => {}
            }
            return;
        }

        // Intercept inline renaming input typing (in either pane) using unified TextInputState
        let rename_pane = if self.state.active_view().renaming_index.is_some() {
            Some(self.state.active_pane_focus())
        } else if self.state.main_view.renaming_index.is_some() {
            Some(crate::core::navigation_manager::PaneFocus::Primary)
        } else if self.state.secondary_view.renaming_index.is_some() {
            Some(crate::core::navigation_manager::PaneFocus::Secondary)
        } else {
            None
        };
        if let Some(rp) = rename_pane {
            use crate::ui::components::text_input::{
                TextInputKeyOptions, TextInputKeyOutcome, TextInputMode,
            };
            let outcome = {
                let view = self.state.pane_view_mut(rp);
                let is_grid = matches!(view.view_mode, crate::config::config::ViewMode::Grid);
                let opts = TextInputKeyOptions {
                    mode: if is_grid {
                        TextInputMode::MultiLine {
                            max_lines: Some(3),
                            allow_newlines: false,
                            text_align_center: true,
                        }
                    } else {
                        TextInputMode::SingleLine
                    },
                    disallow_filename_chars: true,
                    submit_on_enter: true,
                    allow_copy: true,
                    ..Default::default()
                };
                view.rename_input.handle_keystroke(keystroke, cx, &opts)
            };
            match outcome {
                TextInputKeyOutcome::Cancelled => self.cancel_rename(cx),
                TextInputKeyOutcome::Submitted => self.commit_rename(cx),
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => cx.notify(),
                _ => {}
            }
            return;
        }

        // Intercept File Picker name input when focused (and no modal dialog is open)
        if self.state.active_dialog.is_none()
            && self
                .state
                .picker
                .as_ref()
                .is_some_and(|p| p.name_input_focused)
        {
            use crate::ui::components::text_input::{TextInputKeyOptions, TextInputKeyOutcome};
            let outcome = if let Some(ref mut picker) = self.state.picker {
                picker.name_input.handle_keystroke(
                    keystroke,
                    cx,
                    &TextInputKeyOptions::default(),
                )
            } else {
                TextInputKeyOutcome::Ignored
            };
            match outcome {
                TextInputKeyOutcome::Cancelled => {
                    self.cancel_picker(cx);
                    return;
                }
                TextInputKeyOutcome::Submitted => {
                    self.confirm_picker(cx);
                    return;
                }
                TextInputKeyOutcome::Changed
                | TextInputKeyOutcome::AutocompleteAccepted
                | TextInputKeyOutcome::AutocompleteCycle { .. }
                | TextInputKeyOutcome::Handled => {
                    if let Some(ref mut picker) = self.state.picker {
                        picker.validation_error = None;
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Escape in File Picker mode (when no text input or modal is active) closes filter dropdown or cancels
        if self.state.active_dialog.is_none()
            && !self.is_any_text_input_active()
            && !self.state.main_view.show_peek_modal
            && keystroke.key.as_str().eq_ignore_ascii_case("escape")
            && !keystroke.modifiers.modified()
            && let Some(ref mut picker) = self.state.picker
        {
            if picker.filter_dropdown_open {
                picker.filter_dropdown_open = false;
                cx.notify();
            } else {
                self.cancel_picker(cx);
            }
            return;
        }

        // Files-community parity shortcuts (address bar, search, zoom, view modes, pane switch)
        let key_str = keystroke.key.as_str();

        // Toggle KeyTips overlay on bare Alt or F10 (without Ctrl/Shift/Platform),
        // and dismiss with Escape when visible, provided no text input or modal is active.
        if !self.is_any_text_input_active()
            && self.state.active_dialog.is_none()
            && !self.state.main_view.show_peek_modal
        {
            if (key_str.eq_ignore_ascii_case("alt")
                && !keystroke.modifiers.control
                && !keystroke.modifiers.shift
                && !keystroke.modifiers.platform)
                || (key_str.eq_ignore_ascii_case("f10")
                    && !keystroke.modifiers.control
                    && !keystroke.modifiers.alt
                    && !keystroke.modifiers.shift
                    && !keystroke.modifiers.platform)
            {
                self.state.keytips_visible = !self.state.keytips_visible;
                cx.notify();
                return;
            }
            if self.state.keytips_visible
                && key_str.eq_ignore_ascii_case("escape")
                && !keystroke.modifiers.modified()
            {
                self.state.keytips_visible = false;
                cx.notify();
                return;
            }
        }

        // Alt+D or F4 -> Focus address bar / path edit
        if (keystroke.modifiers.alt && !keystroke.modifiers.control && key_str.eq_ignore_ascii_case("d"))
            || (!keystroke.modifiers.modified() && key_str.eq_ignore_ascii_case("f4"))
        {
            self.dispatch_action(crate::core::action_registry::ActionKind::EditPath, cx);
            cx.notify();
            return;
        }

        // Ctrl+E or F3 -> Search
        if (keystroke.modifiers.control && !keystroke.modifiers.alt && !keystroke.modifiers.shift && key_str.eq_ignore_ascii_case("e"))
            || (!keystroke.modifiers.modified() && key_str.eq_ignore_ascii_case("f3"))
        {
            self.dispatch_action(crate::core::action_registry::ActionKind::Search, cx);
            cx.notify();
            return;
        }

        // Ctrl+R -> Refresh, Ctrl+` -> Open terminal, Ctrl+Plus/Minus/0 -> Zoom
        if keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
            && !keystroke.modifiers.shift
        {
            match key_str {
                "r" | "R" => {
                    self.refresh(cx);
                    return;
                }
                "`" => {
                    self.open_terminal_at_current(cx);
                    return;
                }
                "=" | "+" => {
                    let z = (self.state.active_view().zoom_level + 0.1).min(1.0);
                    self.set_zoom_level(z, cx);
                    return;
                }
                "-" | "_" => {
                    let z = (self.state.active_view().zoom_level - 0.1).max(0.0);
                    self.set_zoom_level(z, cx);
                    return;
                }
                "0" => {
                    self.set_zoom_level(0.5, cx);
                    return;
                }
                "space" | "Space" => {
                    // Ctrl+Space: toggle selection of the current focused item without clearing others
                    let pane_focus = self.state.active_pane_focus();
                    let cur = self
                        .state
                        .pane_view(pane_focus)
                        .last_clicked_index
                        .unwrap_or(0);
                    if cur < self.state.pane_view(pane_focus).items.len() {
                        self.select_item_in_pane(pane_focus, cur, false, true, cx);
                    }
                    return;
                }
                _ => {}
            }
        }

        // Ctrl+Shift+1..6 -> View mode switching, Ctrl+Shift+Z -> Redo
        if keystroke.modifiers.control && keystroke.modifiers.shift && !keystroke.modifiers.alt {
            match key_str {
                "z" | "Z" => {
                    self.redo(cx);
                    return;
                }
                "1" | "!" => {
                    self.set_view_mode(ViewMode::Details, cx);
                    return;
                }
                "2" | "@" => {
                    self.set_view_mode(ViewMode::List, cx);
                    return;
                }
                "3" | "#" => {
                    self.set_view_mode(ViewMode::Cards, cx);
                    return;
                }
                "4" | "$" => {
                    self.set_view_mode(ViewMode::Grid, cx);
                    return;
                }
                "5" | "%" => {
                    self.set_view_mode(ViewMode::Columns, cx);
                    return;
                }
                "6" | "^" => {
                    self.set_view_mode(ViewMode::Tree, cx);
                    return;
                }
                _ => {}
            }
        }

        // Tab / F6: switch active pane focus when in Dual-Pane mode
        if !keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
            && (key_str.eq_ignore_ascii_case("tab") || key_str.eq_ignore_ascii_case("f6"))
            && self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
                self.switch_pane_focus(cx);
                return;
            }

        // Enter / Return variants (Alt+Enter = Properties, Ctrl+Enter = Open folder in new tab,
        // Shift+Enter = Open folder in new window, Enter = Open selected item)
        if key_str.eq_ignore_ascii_case("enter") || key_str.eq_ignore_ascii_case("return") {
            let pane_focus = self.state.active_pane_focus();
            if keystroke.modifiers.alt {
                self.open_properties_for_selected(cx);
                return;
            }
            if let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next() {
                if let Some(item) = self.state.pane_view(pane_focus).items.get(idx).cloned() {
                    if keystroke.modifiers.control && matches!(item.file_type, FileType::Directory) {
                        self.open_in_new_tab(item.path, cx);
                        return;
                    }
                    if keystroke.modifiers.shift && matches!(item.file_type, FileType::Directory) {
                        self.open_in_new_window(item.path, cx);
                        return;
                    }
                }
                self.open_item_in_pane(pane_focus, idx, cx);
            }
            return;
        }

        // Backspace: navigate up to parent folder
        if !keystroke.modifiers.modified() && key_str.eq_ignore_ascii_case("backspace") {
            self.navigate_up(cx);
            return;
        }

        // 2D / View-Mode-Aware Keyboard Navigation (Arrows, Home, End, PageUp, PageDown, Space)
        if !keystroke.modifiers.control && !keystroke.modifiers.alt && !keystroke.modifiers.platform
            && self.handle_view_navigation_key(key_str, keystroke.modifiers.shift, cx) {
                return;
            }

        // Action Registry lookup
        if let Some(action) = self.state.action_registry.lookup(&key_combo) {
            if self.state.keytips_visible {
                self.state.keytips_visible = false;
                cx.notify();
            }
            self.dispatch_action(action, cx);
            return;
        }

        // Single-letter KeyTip fallback when KeyTips overlay is visible or Alt+<keytip> is pressed
        if !self.is_any_text_input_active()
            && self.state.active_dialog.is_none()
            && !self.state.main_view.show_peek_modal
            && !keystroke.modifiers.control
            && !keystroke.modifiers.shift
            && !keystroke.modifiers.platform
            && (self.state.keytips_visible || keystroke.modifiers.alt)
            && self.handle_keytip_key(key_str, cx)
        {
            return;
        }

        // Type-ahead / incremental file selection when typing printable characters in the file view
        if !keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.platform
            && !self.state.keytips_visible
            && key_str.chars().count() == 1
        {
            let ch = key_str.chars().next().unwrap();
            if !ch.is_control() {
                self.handle_type_to_select(ch, cx);
            }
        }
    }

    pub(super) fn highlight_button_with_expiry(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.state.trigger_button_highlight(id);
        let mut async_app = cx.to_async();
        cx.spawn(
            move |this_weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(330))
                    .await;
                this_weak
                    .update(&mut async_app, |this, cx| {
                        if this.state.expire_button_highlight() {
                            cx.notify();
                        }
                    })
                    .ok();
            },
        )
        .detach();
    }

    pub(super) fn handle_keytip_key(&mut self, key_str: &str, cx: &mut Context<Self>) -> bool {
        match key_str.to_ascii_lowercase().as_str() {
            "b" => {
                self.highlight_button_with_expiry("nav-back", cx);
                self.navigate_back(cx);
            }
            "f" => {
                let pane_focus = self.state.active_pane_focus();
                let can_go_forward = {
                    let nav = self.state.navigation.read(cx);
                    let tab = nav.tabs.active_tab();
                    if pane_focus == crate::core::navigation_manager::PaneFocus::Secondary {
                        tab.can_go_forward_secondary()
                    } else {
                        tab.can_go_forward()
                    }
                };
                if can_go_forward {
                    self.highlight_button_with_expiry("nav-forward", cx);
                    self.navigate_forward(cx);
                } else {
                    self.activate_omnibar_search_mode(cx);
                }
            }
            "u" => {
                self.highlight_button_with_expiry("nav-up", cx);
                self.navigate_up(cx);
            }
            "r" => {
                self.highlight_button_with_expiry("nav-refresh", cx);
                self.refresh(cx);
            }
            "w" => {
                self.highlight_button_with_expiry("tb-new", cx);
                self.toggle_toolbar_flyout("new", cx);
            }
            "x" => {
                self.highlight_button_with_expiry("tb-cut", cx);
                self.cut_selected(cx);
            }
            "c" => {
                self.highlight_button_with_expiry("tb-copy", cx);
                self.copy_selected(cx);
            }
            "v" => {
                self.highlight_button_with_expiry("tb-paste", cx);
                self.paste(cx);
            }
            "m" => {
                self.highlight_button_with_expiry("tb-rename", cx);
                self.rename_selected(cx);
            }
            "h" => {
                self.highlight_button_with_expiry("tb-share", cx);
                self.share_selected(cx);
            }
            "d" => {
                self.highlight_button_with_expiry("tb-delete", cx);
                if matches!(
                    self.state.active_view().target,
                    crate::ui::views::main_view::ViewTarget::RecycleBin
                ) {
                    self.delete_selected_recycle_bin(cx);
                } else {
                    self.delete_selected(cx);
                }
            }
            "o" => {
                self.highlight_button_with_expiry("tb-props", cx);
                self.open_properties_for_selected(cx);
            }
            "s" => {
                self.highlight_button_with_expiry("tb-sel", cx);
                self.toggle_toolbar_flyout("selection", cx);
            }
            "a" => {
                self.highlight_button_with_expiry("tb-sort", cx);
                self.toggle_toolbar_flyout("sort", cx);
            }
            "g" => {
                self.highlight_button_with_expiry("tb-group", cx);
                self.toggle_toolbar_flyout("group", cx);
            }
            "l" => {
                self.highlight_button_with_expiry("tb-layout", cx);
                self.toggle_toolbar_flyout("layout", cx);
            }
            "p" => {
                self.highlight_button_with_expiry("tb-pane", cx);
                self.toggle_preview_pane(cx);
            }
            _ => return false,
        }
        self.state.keytips_visible = false;
        cx.notify();
        true
    }

    /// View-mode-aware keyboard navigation for Details, Grid, List, and Columns views.
    pub(super) fn handle_view_navigation_key(
        &mut self,
        key: &str,
        shift: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let pane_focus = self.state.active_pane_focus();
        let len = self.state.pane_view(pane_focus).items.len();
        let view_mode = self.state.pane_view(pane_focus).view_mode;
        let zoom_level = self.state.pane_view(pane_focus).zoom_level;

        // Space opens/closes the big Peek Preview Modal (Shift+Space toggles selection)
        if key.eq_ignore_ascii_case("space") {
            if shift {
                if len > 0 {
                    let current = self
                        .state
                        .pane_view(pane_focus)
                        .last_clicked_index
                        .unwrap_or(0)
                        .min(len - 1);
                    self.select_item_in_pane(pane_focus, current, shift, true, cx);
                    self.scroll_item_into_view(pane_focus, current);
                }
            } else {
                self.toggle_peek_modal(cx);
            }
            return true;
        }

        // When Spacebar Peek Modal is open, Left/Up and Right/Down cycle through items live
        if self.state.main_view.show_peek_modal && !shift {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "left" | "arrowleft" | "up" | "arrowup"
            ) {
                self.peek_navigate_prev(cx);
                return true;
            }
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "right" | "arrowright" | "down" | "arrowdown"
            ) {
                self.peek_navigate_next(cx);
                return true;
            }
        }

        // In Columns (Miller) view, Left/Right arrows navigate up/into folders directly
        if view_mode == ViewMode::Columns && !shift {
            if key.eq_ignore_ascii_case("left") || key.eq_ignore_ascii_case("arrowleft") {
                self.navigate_up(cx);
                return true;
            }
            if (key.eq_ignore_ascii_case("right") || key.eq_ignore_ascii_case("arrowright"))
                && let Some(&idx) = self.state.pane_view(pane_focus).selected_indices.iter().next()
                    && let Some(item) = self.state.pane_view(pane_focus).items.get(idx)
                        && matches!(item.file_type, FileType::Directory) {
                            self.open_item_in_pane(pane_focus, idx, cx);
                            return true;
                        }
        }

        if len == 0 {
            return false;
        }

        // Compute pane width and viewport height for 2D Grid/List step calculation
        let win_w = f32::from(self.state.last_window_size.width).max(800.0);
        let win_h = f32::from(self.state.last_window_size.height).max(600.0);
        let sidebar_w = if self.state.sidebar_visible {
            self.state.sidebar.width
        } else {
            0.0
        };
        let mut pane_w = (win_w - sidebar_w).max(240.0);
        if self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual {
            let ratio = self.state.main_view.dual_pane_ratio.clamp(0.2, 0.8);
            pane_w = if pane_focus == crate::core::navigation_manager::PaneFocus::Primary {
                pane_w * ratio
            } else {
                pane_w * (1.0 - ratio)
            };
        }
        let viewport_h = (win_h - 170.0).max(160.0);

        let visual_items = self.state.pane_view(pane_focus).visual_order_items();
        let vis_len = visual_items.len();
        if vis_len == 0 {
            return false;
        }

        let rows = self.state.pane_view(pane_focus).visual_rows(pane_w);
        let grid_cols = {
            let cols = MainViewState::grid_columns_for_width(pane_w, zoom_level);
            MainViewState::grid_layout_params_for_width_pub(pane_w, zoom_level, cols)
                .items_per_row
                .max(1)
        };
        let compact = self.state.pane_view(pane_focus).compact_mode;
        let page_row_step = match view_mode {
            ViewMode::Grid => {
                let params =
                    MainViewState::grid_layout_params_for_width_pub(pane_w, zoom_level, grid_cols);
                ((viewport_h / params.row_height).floor() as usize).max(1)
            }
            ViewMode::Cards => {
                let spec = MainViewState::cards_layout_spec(pane_w, zoom_level, compact);
                ((viewport_h / spec.row_height).floor() as usize).max(1)
            }
            ViewMode::List => {
                let spec = MainViewState::list_layout_spec(pane_w, zoom_level, compact);
                ((viewport_h / spec.row_height).floor() as usize).max(1)
            }
            ViewMode::Columns => {
                let spec = MainViewState::columns_layout_spec(zoom_level, compact);
                ((viewport_h / spec.row_height).floor() as usize).max(1)
            }
            _ => {
                let spec = MainViewState::details_layout_spec(zoom_level, compact);
                ((viewport_h / spec.row_height).floor() as usize).max(1)
            }
        };

        let had_selection = !self.state.pane_view(pane_focus).selected_indices.is_empty();
        let current_item_idx = self
            .state
            .pane_view(pane_focus)
            .last_clicked_index
            .or_else(|| self.state.pane_view(pane_focus).selected_indices.iter().next().copied())
            .unwrap_or(visual_items[0]);
        let cur_vis_pos = visual_items
            .iter()
            .position(|&i| i == current_item_idx)
            .unwrap_or(0);
        let (cur_row, cur_col) = rows
            .iter()
            .enumerate()
            .find_map(|(r_idx, r)| {
                r.iter()
                    .position(|&i| i == current_item_idx)
                    .map(|c_idx| (r_idx, c_idx))
            })
            .unwrap_or((0, 0));

        let target_idx: Option<usize> = match key.to_ascii_lowercase().as_str() {
            "down" | "arrowdown" => {
                if !had_selection || rows.is_empty() {
                    Some(visual_items[0])
                } else {
                    let next_r = (cur_row + 1).min(rows.len() - 1);
                    let row = &rows[next_r];
                    Some(row[cur_col.min(row.len().saturating_sub(1))])
                }
            }
            "up" | "arrowup" => {
                if !had_selection || rows.is_empty() {
                    Some(visual_items[0])
                } else {
                    let prev_r = cur_row.saturating_sub(1);
                    let row = &rows[prev_r];
                    Some(row[cur_col.min(row.len().saturating_sub(1))])
                }
            }
            "right" | "arrowright" => {
                if !had_selection {
                    Some(visual_items[0])
                } else if view_mode == ViewMode::Tree && !shift {
                    let item_info = self
                        .state
                        .pane_view(pane_focus)
                        .items
                        .get(current_item_idx)
                        .map(|it| {
                            (
                                matches!(it.file_type, FileType::Directory),
                                it.path.as_path().to_path_buf(),
                                self.state
                                    .pane_view(pane_focus)
                                    .tree_expanded_paths
                                    .contains(it.path.as_path()),
                            )
                        });
                    if let Some((true, p, is_exp)) = item_info
                        && !is_exp {
                            self.toggle_tree_folder(pane_focus, p, cx);
                            return true;
                        }
                    Some(visual_items[(cur_vis_pos + 1).min(vis_len - 1)])
                } else {
                    Some(visual_items[(cur_vis_pos + 1).min(vis_len - 1)])
                }
            }
            "left" | "arrowleft" => {
                if !had_selection {
                    Some(visual_items[0])
                } else if view_mode == ViewMode::Tree && !shift {
                    let view = self.state.pane_view(pane_focus);
                    let cur_depth = view.tree_depths.get(current_item_idx).copied().unwrap_or(0);
                    let item_info = view.items.get(current_item_idx).map(|it| {
                        (
                            matches!(it.file_type, FileType::Directory),
                            it.path.as_path().to_path_buf(),
                            view.tree_expanded_paths.contains(it.path.as_path()),
                        )
                    });
                    if let Some((true, p, true)) = item_info {
                        self.toggle_tree_folder(pane_focus, p, cx);
                        return true;
                    }
                    if cur_depth > 0 {
                        let parent_idx = (0..cur_vis_pos)
                            .rev()
                            .find_map(|vp| {
                                let idx = visual_items[vp];
                                let d = view.tree_depths.get(idx).copied().unwrap_or(0);
                                if d < cur_depth { Some(idx) } else { None }
                            })
                            .unwrap_or(visual_items[cur_vis_pos.saturating_sub(1)]);
                        Some(parent_idx)
                    } else {
                        Some(visual_items[cur_vis_pos.saturating_sub(1)])
                    }
                } else {
                    Some(visual_items[cur_vis_pos.saturating_sub(1)])
                }
            }
            "home" => Some(visual_items[0]),
            "end" => Some(visual_items[vis_len - 1]),
            "pagedown" => {
                if rows.is_empty() {
                    Some(visual_items[vis_len - 1])
                } else {
                    let next_r = (cur_row + page_row_step).min(rows.len() - 1);
                    let row = &rows[next_r];
                    Some(row[cur_col.min(row.len().saturating_sub(1))])
                }
            }
            "pageup" => {
                if rows.is_empty() {
                    Some(visual_items[0])
                } else {
                    let prev_r = cur_row.saturating_sub(page_row_step);
                    let row = &rows[prev_r];
                    Some(row[cur_col.min(row.len().saturating_sub(1))])
                }
            }
            _ => None,
        };

        if let Some(idx) = target_idx {
            self.select_item_in_pane(pane_focus, idx, shift, false, cx);
            self.scroll_item_into_view(pane_focus, idx);
            return true;
        }
        false
    }

    /// Type-ahead incremental file selection in the active pane.
    pub(super) fn handle_type_to_select(&mut self, ch: char, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let reset = self
            .state
            .type_to_select_last_time
            .map(|t| now.duration_since(t) > std::time::Duration::from_millis(900))
            .unwrap_or(true);
        if reset {
            self.state.type_to_select_buffer.clear();
        }
        self.state.type_to_select_last_time = Some(now);
        self.state.type_to_select_buffer.push(ch);

        let query = self.state.type_to_select_buffer.to_lowercase();
        let pane_focus = self.state.active_pane_focus();
        let items = &self.state.pane_view(pane_focus).items;
        // Prefer prefix match; fall back to substring match
        let matched = items
            .iter()
            .position(|item| item.name.to_lowercase().starts_with(&query))
            .or_else(|| {
                items
                    .iter()
                    .position(|item| item.name.to_lowercase().contains(&query))
            });
        if let Some(idx) = matched {
            self.select_item_in_pane(pane_focus, idx, false, false, cx);
            self.scroll_item_into_view(pane_focus, idx);
        }
    }

}
