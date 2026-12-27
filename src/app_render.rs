use crate::app_state::AppWindow;
use crate::core::navigation_manager::{PaneFocus, PaneLayout};
use crate::storage::storage::FileType;
use crate::ui::components::app_background::AppBackground;
use crate::ui::components::dialogs::DialogType;
use crate::ui::components::navigation_bar::{
    build_breadcrumb_dropdown, build_suggestions_dropdown, NavigationBarView,
};
use crate::ui::components::sidebar::{SidebarSplitter, SidebarView};
use crate::ui::components::status_bar::StatusBarView;
use crate::ui::components::tab_bar::TabBarView;
use crate::ui::components::toolbar::ToolbarView;
use crate::ui::constants::UiConstants;
use crate::ui::views::main_view::MainView;
use gpui::*;
use std::sync::OnceLock;

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep maximize/restore state synced with the actual OS window state
        // across Aero Snap, titlebar drag-down restore, and double-click maximize.
        if let Some(os_maximized) = crate::wallpaper_mica::is_hwnd_maximized(self.state.window_hwnd) {
            self.state.is_maximized = os_maximized;
        }
        self.state.expire_button_highlight();

        // Compute live window size from `window.bounds().size` (which `gpui_windows`
        // updates directly in `WindowsWindowState::logical_size` on every `WM_SIZE`
        // before attempting to borrow `AppCell`). If `window.viewport_size()` ever
        // lags `window.bounds().size` (e.g. if a `WM_SIZE` arrived while `AppCell`
        // was borrowed), immediately layout using `live_size` and post an async
        // `WM_SIZE` via `sync_window_size_for()` so GPUI's `window.bounds_changed(cx)`
        // updates `window.viewport_size` for `Window::draw_roots`.
        let bounds_size = window.bounds().size;
        let vp_size = window.viewport_size();
        let live_size = if f32::from(bounds_size.width) > 1.0 && f32::from(bounds_size.height) > 1.0
        {
            bounds_size
        } else {
            vp_size
        };
        if (f32::from(live_size.width) - f32::from(vp_size.width)).abs() > 1.0
            || (f32::from(live_size.height) - f32::from(vp_size.height)).abs() > 1.0
        {
            crate::wallpaper_mica::sync_window_size_for(self.state.window_hwnd);
        }

        let win_bounds = window.bounds();
        self.state.last_window_size = live_size;
        self.state.last_window_origin = win_bounds.origin;
        self.state.last_scale_factor = window.scale_factor().max(0.5);

        #[cfg(windows)]
        if (self.state.main_view.drag_state.is_dragging
            || self.state.main_view.drag_state.pending_candidate.is_some()
            || self.state.main_view.drag_state.pending_path_candidate.is_some())
            && !self.state.main_view.drag_state.os_drag_dispatched
            && self.state.window_hwnd != 0
            && let Some((local, _screen, lbutton_down)) =
                crate::ui::components::tab_interactions::query_os_cursor_and_lbutton(
                    self.state.window_hwnd,
                    window.scale_factor(),
                )
            {
                if !lbutton_down {
                    self.state.main_view.drag_state =
                        crate::ui::views::types::DragState::default();
                } else {
                    if !self.state.main_view.drag_state.is_dragging {
                        self.update_file_drag_move(
                            gpui::point(local.0, local.1),
                            gpui::Modifiers::default(),
                            None,
                            cx,
                        );
                    }
                    if self.state.main_view.drag_state.is_dragging
                        && !self.state.main_view.drag_state.os_drag_dispatched
                    {
                        self.state.main_view.drag_state.current = gpui::point(local.0, local.1);
                        let win_w = f32::from(live_size.width);
                        let win_h = f32::from(live_size.height);
                        let (x, y) = local;
                        if x <= 8.0 || y <= 8.0 || x >= win_w - 8.0 || y >= win_h - 8.0 {
                            self.dispatch_native_os_file_drag(cx);
                        }
                    }
                }
            }
        {
            let nav_read = self.state.navigation.read(cx);
            let tc = nav_read.tabs.tabs.len();
            let pc = nav_read.tabs.tabs.iter().filter(|t| t.pinned).count();
            let active_idx = nav_read.tabs.active_tab_index;
            let active_title = nav_read
                .tabs
                .tabs
                .get(active_idx)
                .map(crate::ui::components::tab_bar::tab_display_label)
                .unwrap_or_else(|| "Files".to_string());
            let native_title = format!("Files — {active_title}");
            if self.last_window_title != native_title {
                window.set_window_title(&native_title);
                self.last_window_title = native_title;
            }
            let sig = (
                f32::from(win_bounds.origin.x).round() as i32,
                f32::from(win_bounds.origin.y).round() as i32,
                f32::from(live_size.width).round() as i32,
                f32::from(live_size.height).round() as i32,
                (self.state.last_scale_factor * 100.0).round() as i32,
                tc,
                pc,
                active_idx,
                (self.state.tab_drag.scroll_offset * 10.0).round() as i32,
            );
            if self.last_registry_sig != Some(sig) || self.state.tab_drag.is_dragging {
                self.last_registry_sig = Some(sig);
                crate::ui::components::tab_interactions::WindowTabRegistry::upsert(
                    crate::ui::components::tab_interactions::RegisteredWindowInfo {
                        window_id: self.state.window_id,
                        weak_view: cx.weak_entity(),
                        hwnd: self.state.window_hwnd,
                        screen_x: f32::from(win_bounds.origin.x),
                        screen_y: f32::from(win_bounds.origin.y),
                        width: f32::from(live_size.width),
                        height: f32::from(live_size.height),
                        scale_factor: self.state.last_scale_factor,
                        tab_count: tc,
                        pinned_count: pc,
                        scroll_offset: self.state.tab_drag.scroll_offset,
                        active_tab_title: active_title,
                        last_updated: std::time::Instant::now(),
                    },
                );
            }
        }
        {
            let ch = crate::ui::components::sidebar::compute_sidebar_content_height(&self.state.sidebar);
            let vh = crate::ui::components::sidebar::compute_sidebar_viewport_height(
                f32::from(live_size.height),
                self.state.sidebar.collapsed,
            );
            self.state.sidebar.bouncy_scroll.update_bounds(ch, vh);
        }

        // Tick all active bouncy scroll states (momentum + spring-back) and UI animations at
        // display refresh rate — no background timer latency.
        let animations_active = self.tick_bouncy_scrolls(window, cx);

        // Poll file system events — refresh if any folder changes detected
        self.poll_file_events(cx);

        // FPS counter calculation (+ worst-frame tracking for stutter checks)
        let now = std::time::Instant::now();
        if let Some(prev) = self.fps_prev_frame {
            let dt_ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if dt_ms > self.fps_worst_ms {
                self.fps_worst_ms = dt_ms;
            }
        }
        self.fps_prev_frame = Some(now);
        if let Some(last) = self.fps_last_time {
            self.fps_frame_count += 1;
            let elapsed = now.duration_since(last).as_secs_f64();
            if elapsed >= 0.5 {
                self.fps_current = self.fps_frame_count as f64 / elapsed;
                // Log per window so scrolling fps is verifiable from the run
                // log (PresentMon needs admin; this doesn't). Only windows
                // with real continuous output; a lone window after a pause
                // may show one bad worst-frame — ignore single outliers.
                if self.fps_frame_count > 5 {
                    tracing::info!(
                        "frame stats: {:.0} fps avg, worst frame {:.1} ms",
                        self.fps_current,
                        self.fps_worst_ms
                    );
                }
                self.fps_frame_count = 0;
                self.fps_worst_ms = 0.0;
                self.fps_last_time = Some(now);
            }
        } else {
            self.fps_last_time = Some(now);
        }
        // file_items is synced in the background task update callback, not during render
        // icon_paths are synced after Phase 1, Phase 2, and icon loading — no per-frame clone needed

        let active_pane_focus = self.state.active_pane_focus();
        let (can_go_back, can_go_forward, pane_layout) = {
            let nav = self.state.navigation.read(cx);
            let tab = nav.tabs.active_tab();
            let (back, fwd) = if active_pane_focus == crate::core::navigation_manager::PaneFocus::Secondary {
                (tab.can_go_back_secondary(), tab.can_go_forward_secondary())
            } else {
                (tab.can_go_back(), tab.can_go_forward())
            };
            (back, fwd, nav.pane_layout)
        };

        self.state.main_view.pane_type = match pane_layout {
            PaneLayout::Single => crate::ui::views::main_view::PaneType::Single,
            _ => crate::ui::views::main_view::PaneType::Dual,
        };

        // Dismiss omnibar if window lost focus (e.g. user alt-tabbed or clicked outside)
        if !window.is_window_active() {
            self.dismiss_omnibar(cx);
            self.commit_rename_if_active(cx);
            if self.state.nav_bar.breadcrumb_dropdown_open {
                self.state.nav_bar.close_breadcrumb_dropdown();
            }
            self.state.nav_bar.history_flyout = None;
        }

        // Focus handles are initialized in AppWindow::new; fall back safely if missing.
        if self.state.main_focus.is_none() {
            let focus = cx.focus_handle();
            self.state.main_focus = Some(focus.clone());
            window.focus(&focus, cx);
        }
        if self.state.breadcrumb_focus.is_none() {
            self.state.breadcrumb_focus = Some(cx.focus_handle());
        }
        if self.state.pending_focus_main {
            self.state.pending_focus_main = false;
            if let Some(ref focus) = self.state.main_focus {
                window.focus(focus, cx);
            }
        }
        if self.state.pending_toggle_fullscreen {
            self.state.pending_toggle_fullscreen = false;
            window.toggle_fullscreen();
        }

        // Non-blocking staleness check for Miller-columns caches: schedule background
        // directory reads off the UI thread instead of doing synchronous std::fs in render().
        if self.state.main_view.columns_caches_need_refresh()
            || (self.state.main_view.pane_type == crate::ui::views::main_view::PaneType::Dual
                && self.state.secondary_view.columns_caches_need_refresh())
        {
            let mut trigger = cx.to_async();
            let weak = cx.weak_entity();
            cx.foreground_executor()
                .spawn(async move {
                    weak.update(&mut trigger, |this, cx| {
                        this.schedule_columns_caches_refresh(cx);
                    })
                    .ok();
                })
                .detach();
        }

        // Opportunistic icon refresh check: if the viewport shows items
        // without cached icons (e.g. after scrolling), schedule a load.
        // This runs outside the render element tree and is idempotent.
        if !self.state.main_view.items.is_empty()
            && self.state.main_view.items.len() > self.state.main_view.icon_paths.len()
        {
            // Only check every ~500ms max to avoid hammering the executor
            let now = std::time::Instant::now();
            let last_check = self.state.main_view.icon_refresh_last_check.get();
            let elapsed = last_check
                .map(|t| now - t)
                .unwrap_or(std::time::Duration::MAX);
            if elapsed > std::time::Duration::from_millis(80) {
                self.state.main_view.icon_refresh_last_check.set(Some(now));
                let mut trigger = cx.to_async();
                let weak = cx.weak_entity();
                // Defer to next tick to avoid side-effects inside render
                cx.foreground_executor()
                    .spawn(async move {
                        weak.update(&mut trigger, |this, cx| {
                            this.refresh_icons_for_viewport(cx);
                        })
                        .ok();
                    })
                    .detach();
            }
        }

        let state = &self.state;
        let _nav = state.navigation.read(cx);

        // Batch settings reads into a single entity borrow
        let (
            mica_enabled,
            mica_alt,
            font_family,
            font_size,
            show_toolbar,
            show_toolbar_labels,
            show_status_bar,
            show_fps_cfg,
        ) = {
            let settings = self.state.settings.read(cx);
            let cfg = settings.config();
            let appearance = &cfg.appearance;
            (
                appearance.mica_enabled,
                appearance.mica_alt,
                appearance.font_family.clone(),
                appearance.font_size,
                appearance.show_toolbar,
                appearance.show_toolbar_labels,
                appearance.show_status_bar,
                cfg.devtools.show_fps_telemetry,
            )
        };

        // In-app Mica placement: slide the full-screen blur under the live
        // window origin every frame — instant tracking, zero regen.
        let mica_geo = if mica_enabled {
            let b = window.bounds();
            let s = window.scale_factor().max(0.5);
            crate::wallpaper_mica::placement_for_window(
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(live_size.width),
                f32::from(live_size.height),
                s,
            )
        } else {
            None
        };

        let effective_folder_bg = if state.main_view.folder_background.image_path.is_some() {
            state.main_view.folder_background.clone()
        } else {
            let appearance = &state.settings.read(cx).config().appearance;
            let global_bg = appearance
                .background_image_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .map(crate::core::path_util::FilesPath::new);
            let mut bg = state.main_view.folder_background.clone();
            if global_bg.is_some() {
                bg.image_path = global_bg;
                bg.opacity = appearance.background_image_opacity.clamp(0.05, 1.0);
            }
            bg
        };

        let main_content = AppBackground::build(
            &effective_folder_bg,
            mica_enabled,
            mica_alt,
            mica_geo.clone(),
            vec![
                // Main content area
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .h_full()
                    .child({
                        let main_focus = self.state.main_focus.clone().unwrap();
                        div()
                            .id("main-content")
                            .track_focus(&main_focus)
                            .flex()
                            .flex_row()
                            .w_full()
                            .h_full()
                            .font_family(font_family.clone())
                            .text_size(px(font_size as f32))
                            .on_key_down({
                                let view = cx.entity().clone();
                                move |event: &gpui::KeyDownEvent,
                                      window: &mut Window,
                                      cx: &mut App| {
                                    view.update(cx, |this, cx| {
                                        this.handle_key_event(event, window, cx);
                                    });
                                }
                            })
                            .on_pinch({
                                let view = cx.entity().clone();
                                move |event: &gpui::PinchEvent, _window: &mut Window, cx: &mut App| {
                                    view.update(cx, |this, cx| {
                                        this.handle_pinch_gesture(event, cx);
                                    });
                                }
                            })
                            .on_back_gesture({
                                let view = cx.entity().clone();
                                move |event: &gpui::BackGestureEvent,
                                      _window: &mut Window,
                                      cx: &mut App| {
                                    if event.phase == gpui::BackGesturePhase::Committed {
                                        view.update(cx, |this, cx| {
                                            this.navigate_back(cx);
                                        });
                                    }
                                }
                            })
                            .border(px(0.0))
                            .cursor_default()
                            .on_mouse_down(MouseButton::Left, {
                                let view = cx.entity().clone();
                                let main_focus = self.state.main_focus.clone().unwrap();
                                move |_, window, cx| {
                                    // Refocus main content so keyboard events work
                                    window.focus(&main_focus, cx);
                                    view.update(cx, |this, cx| {
                                        this.dismiss_omnibar(cx);
                                        this.commit_rename_if_active(cx);
                                    });
                                }
                            })
                            .on_mouse_down(
                                MouseButton::Navigate(NavigationDirection::Back),
                                {
                                    let view = cx.entity().clone();
                                    move |ev, _window, cx| {
                                        let mods = ev.modifiers;
                                        view.update(cx, |this, cx| {
                                            this.handle_mouse_button_combination(
                                                MouseButton::Navigate(NavigationDirection::Back),
                                                &mods,
                                                cx,
                                            );
                                        });
                                    }
                                },
                            )
                            .on_mouse_down(
                                MouseButton::Navigate(NavigationDirection::Forward),
                                {
                                    let view = cx.entity().clone();
                                    move |ev, _window, cx| {
                                        let mods = ev.modifiers;
                                        view.update(cx, |this, cx| {
                                            this.handle_mouse_button_combination(
                                                MouseButton::Navigate(NavigationDirection::Forward),
                                                &mods,
                                                cx,
                                            );
                                        });
                                    }
                                },
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_grow(1.0)
                                    .h_full()
                                    .w_full()
                                    .child({
                                        // TabBar (or Picker titlebar in File Picker mode) — also dismisses omnibar on click
                                        let view = cx.entity();
                                        let top_bar_el = if let Some(ref picker) = state.picker {
                                            crate::ui::components::file_picker::PickerTitleBarView::build(
                                                &picker.config.title,
                                                cx.entity(),
                                            )
                                            .into_any_element()
                                        } else {
                                            TabBarView::build(
                                                state.navigation.read(cx),
                                                cx.entity(),
                                                &state.tab_thumbnail_cache,
                                                &state.tab_drag,
                                                state.is_maximized,
                                                f32::from(live_size.width),
                                                state.settings.read(cx).config().appearance.show_tab_actions,
                                            )
                                            .into_any_element()
                                        };
                                        div().flex_shrink_0().w_full()
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                view.update(cx, |this, cx| {
                                                    this.dismiss_omnibar(cx);
                                                    this.commit_rename_if_active(cx);
                                                    if let Some(ref mut p) = this.state.picker {
                                                        p.name_input_focused = false;
                                                        p.filter_dropdown_open = false;
                                                    }
                                                });
                                            })
                                            .child(top_bar_el)
                                    })
                                    .child({
                                        // Navigation Bar (fixed height)
                                        let v_nav_move = cx.entity();
                                        div()
                                            .flex_shrink_0()
                                            .w_full()
                                            .on_mouse_move(move |ev, win, cx| {
                                                let p = ev.position;
                                                let win_w: f32 = win.bounds().size.width.into();
                                                v_nav_move.update(cx, |this, cx| {
                                                    if this.state.tab_drag.is_dragging {
                                                        this.update_tab_drag_with_width(
                                                            p.x.into(),
                                                            p.y.into(),
                                                            win_w,
                                                            cx,
                                                        );
                                                    } else {
                                                        this.clear_tab_hover(cx);
                                                    }
                                                });
                                            })
                                            .child(NavigationBarView::build_with_keytips(
                                                &state.nav_bar,
                                                can_go_back,
                                                can_go_forward,
                                                state.main_view.side_pane,
                                                cx.entity(),
                                                &state.action_registry,
                                                &state.status_center,
                                                state.keytips_visible,
                                                state.highlighted_button.as_ref().and_then(
                                                    |(id, _)| {
                                                        state
                                                            .is_button_highlighted(id)
                                                            .then_some(id.as_str())
                                                    },
                                                ),
                                                state
                                                    .settings
                                                    .read(cx)
                                                    .config()
                                                    .appearance
                                                    .status_center_visibility
                                                    .as_str(),
                                                state
                                                    .settings
                                                    .read(cx)
                                                    .config()
                                                    .appearance
                                                    .show_shelf_button,
                                            ))
                                    })
                                    .child({
                                        let view = cx.entity();
                                        let palette = crate::ui::constants::ThemePalette::current();
                                        let mut row = div()
                                            .flex()
                                            .flex_row()
                                            .overflow_hidden()
                                            .flex_grow(1.0)
                                            .h_full()
                                            .w_full()
                                            .bg(rgba(palette.bg_sidebar_rgba))
                                            // Track mouse moves ANYWHERE in this row during sidebar resize
                                            .on_mouse_move({
                                                let view = view.clone();
                                                move |event, win, cx| {
                                                    view.update(cx, |this, cx| {
                                                        if this.state.tab_drag.is_dragging {
                                                            let p = event.position;
                                                            let win_w: f32 = win.bounds().size.width.into();
                                                            this.update_tab_drag_with_width(
                                                                p.x.into(),
                                                                p.y.into(),
                                                                win_w,
                                                                cx,
                                                            );
                                                        } else {
                                                            this.clear_tab_hover(cx);
                                                        }
                                                        if this
                                                            .state
                                                            .sidebar
                                                            .resize_start_x
                                                            .is_some()
                                                        {
                                                            let x: f32 =
                                                                win.mouse_position().x.into();
                                                            if this
                                                                .state
                                                                .sidebar
                                                                .update_resize_drag(x)
                                                            {
                                                                cx.notify();
                                                            }
                                                        }
                                                        if let (Some(start_x), Some(start_width)) = (
                                                            this.state.main_view.side_pane_resize_start_x,
                                                            this.state.main_view.side_pane_resize_start_width,
                                                        ) {
                                                            let x: f32 = win.mouse_position().x.into();
                                                            let delta = x - start_x;
                                                            let b_w: f32 = win.bounds().size.width.into();
                                                            let vp_w_raw: f32 = win.viewport_size().width.into();
                                                            let win_width: f32 = if b_w > 1.0 { b_w } else { vp_w_raw };
                                                            let min_width = 150.0;
                                                            let max_width = win_width * 0.65;
                                                            let new_width = (start_width - delta).max(min_width).min(max_width).round();
                                                            let cur_width = this.state.main_view.side_pane_width.unwrap_or(300.0);
                                                            if (new_width - cur_width).abs() >= 0.5 {
                                                                this.state.main_view.side_pane_width = Some(new_width);
                                                                cx.notify();
                                                            }
                                                        }
                                                        // Handle dual-pane splitter drag
                                                        if let Some((start_coord, start_ratio)) =
                                                            this.state.main_view.dual_pane_resize_start
                                                        {
                                                            match this.state.main_view.dual_pane_split {
                                                                crate::ui::views::types::DualPaneSplit::Horizontal => {
                                                                    let x: f32 =
                                                                        win.mouse_position().x.into();
                                                                    let sidebar_w = if this.state.sidebar_visible {
                                                                        this.state.sidebar.width
                                                                    } else {
                                                                        0.0
                                                                    };
                                                                    let b_w: f32 = win.bounds().size.width.into();
                                                                    let vp_w_raw: f32 = win.viewport_size().width.into();
                                                                    let win_width: f32 = if b_w > 1.0 { b_w } else { vp_w_raw };
                                                                    let total_pane_w = (win_width - sidebar_w).max(300.0);
                                                                    let delta_ratio = (x - start_coord) / total_pane_w;
                                                                    this.state.main_view.dual_pane_ratio =
                                                                        (start_ratio + delta_ratio).clamp(0.2, 0.8);
                                                                }
                                                                crate::ui::views::types::DualPaneSplit::Vertical => {
                                                                    let y: f32 =
                                                                        win.mouse_position().y.into();
                                                                    let b_h: f32 = win.bounds().size.height.into();
                                                                    let vp_h_raw: f32 = win.viewport_size().height.into();
                                                                    let win_height: f32 = if b_h > 1.0 { b_h } else { vp_h_raw };
                                                                    let total_pane_h = (win_height - 150.0).max(200.0);
                                                                    let delta_ratio = (y - start_coord) / total_pane_h;
                                                                    this.state.main_view.dual_pane_ratio =
                                                                        (start_ratio + delta_ratio).clamp(0.2, 0.8);
                                                                }
                                                            }
                                                            cx.notify();
                                                        }
                                                        // Handle column resize drag
                                                        if this.column_resize.is_some() {
                                                            let x: f32 =
                                                                win.mouse_position().x.into();
                                                            this.update_column_resize(x);
                                                            cx.notify();
                                                        }
                                                    });
                                                }
                                            })
                                            .on_mouse_up(MouseButton::Left, {
                                                let view = view.clone();
                                                move |event, _win, cx| {
                                                    let pos = gpui::point(
                                                        event.position.x.into(),
                                                        event.position.y.into(),
                                                    );
                                                    view.update(cx, |this, cx| {
                                                        if this.state.main_view.drag_state.is_dragging
                                                            || this.state.main_view.drag_state.pending_candidate.is_some()
                                                            || this.state.main_view.drag_state.pending_path_candidate.is_some()
                                                        {
                                                            this.end_drag(pos.x, pos.y, None, cx);
                                                        }
                                                        if this.state.tab_drag.is_dragging {
                                                            this.end_tab_drag(None, cx);
                                                        }
                                                        if this
                                                            .state
                                                            .sidebar
                                                            .resize_start_x
                                                            .is_some()
                                                        {
                                                            this.state.sidebar.end_resize_drag();
                                                        }
                                                        if this.state.main_view.side_pane_resize_start_x.is_some() {
                                                            this.state.main_view.side_pane_resize_start_x = None;
                                                            this.state.main_view.side_pane_resize_start_width = None;
                                                            cx.notify();
                                                        }
                                                        if this.state.main_view.dual_pane_resize_start.is_some() {
                                                            this.state.main_view.dual_pane_resize_start = None;
                                                            cx.notify();
                                                        }
                                                        if this.column_resize.is_some() {
                                                            this.end_column_resize();
                                                        }
                                                    });
                                                }
                                            })
                                            // Dismiss omnibar active state when clicking
                                            // anywhere in the content / sidebar area.
                                            .on_mouse_down(MouseButton::Left, {
                                                let view = view.clone();
                                                move |_event, _win, cx| {
                                                    view.update(cx, |this, cx| {
                                                        this.dismiss_omnibar(cx);
                                                        this.commit_rename_if_active(cx);
                                                        if let Some(ref mut p) = this.state.picker {
                                                            p.name_input_focused = false;
                                                            p.filter_dropdown_open = false;
                                                        }
                                                    });
                                                }
                                            });
                                        if state.sidebar_visible {
                                            let loc_sb = state.localization.read(cx);
                                            row = row
                                                .child(SidebarView::build(
                                                    &state.sidebar,
                                                    state,
                                                    loc_sb,
                                                    cx.entity(),
                                                ))
                                                .child(SidebarSplitter::build(
                                                    &state.sidebar,
                                                    cx.entity(),
                                                ));
                                        }
                                        row.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_grow(1.0)
                                                .w_full()
                                                .h_full()
                                                .pl(px(if state.sidebar_visible {
                                                    2.0
                                                } else {
                                                    8.0
                                                }))
                                                .pr(px(8.0))
                                                .pb(px(8.0))
                                                .gap(px(4.0))
                                                .on_mouse_down(MouseButton::Left, {
                                                    let view = cx.entity();
                                                    move |_event, _window, cx| {
                                                        view.update(cx, |this, cx| {
                                                            if this.state.sidebar.reorder_mode {
                                                                this.state
                                                                    .sidebar
                                                                    .exit_reorder_mode();
                                                                cx.notify();
                                                            }
                                                        });
                                                    }
                                                })
                                                .children(if show_toolbar
                                                    && !matches!(
                                                        state.main_view.target,
                                                        crate::ui::views::types::ViewTarget::Settings
                                                            | crate::ui::views::types::ViewTarget::Home
                                                            | crate::ui::views::types::ViewTarget::DiskUsage(_)
                                                    ) {
                                                    let loc_tb = state.localization.read(cx);
                                                    vec![div()
                                                        .flex_shrink_0()
                                                        .w_full()
                                                        .child(ToolbarView::build_from_state(
                                                            state,
                                                            show_toolbar_labels,
                                                            loc_tb,
                                                            cx.entity(),
                                                        ))
                                                        .into_any_element()]
                                                } else {
                                                    vec![]
                                                })
                                                .child(
                                                    // Main Content (flex_grow to fill remaining space)
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .flex_grow(1.0)
                                                        .w_full()
                                                        .h_full()
                                                        .min_h(px(0.0))
                                                        .child({
                                                            let settings_data = if matches!(
                                                                state.main_view.target,
                                                                crate::ui::views::types::ViewTarget::Settings
                                                                    | crate::ui::views::types::ViewTarget::Home
                                                            ) || (state.main_view.pane_type
                                                                == crate::ui::views::main_view::PaneType::Dual
                                                                && matches!(
                                                                    state.secondary_view.target,
                                                                    crate::ui::views::types::ViewTarget::Settings
                                                                        | crate::ui::views::types::ViewTarget::Home
                                                                ))
                                                            {
                                                                Some(crate::ui::components::dialogs::DialogsView::pre_read_settings_data(&self.state, cx))
                                                            } else {
                                                                None
                                                            };
                                                            let vp_w: f32 = live_size.width.into();
                                                            let sidebar_w = if state.sidebar_visible {
                                                                state.sidebar.get_display_width()
                                                            } else {
                                                                0.0
                                                            };
                                                            let content_w = vp_w - sidebar_w;
                                                            let layout_content_w = state.pane_layout_content_width(vp_w);
                                                            let sidebar_offset_x = sidebar_w;
                                                            let status_bar_el = if show_status_bar && state.picker.is_none() {
                                                                let has_sp = state.main_view.side_pane
                                                                    != crate::ui::views::main_view::SidePaneMode::None
                                                                    && !matches!(
                                                                        state.main_view.target,
                                                                        crate::ui::views::types::ViewTarget::Settings
                                                                            | crate::ui::views::types::ViewTarget::DiskUsage(_)
                                                                    );
                                                                let anim_sp = state.main_view.side_pane_anim_width;
                                                                let side_pane_w = if has_sp || anim_sp > 1.0 {
                                                                    anim_sp + 6.0
                                                                } else {
                                                                    0.0
                                                                };
                                                                let status_avail_w =
                                                                    (content_w - side_pane_w - 16.0).max(200.0);
                                                                let loc_st = state.localization.read(cx);
                                                                Some(
                                                                    StatusBarView::build(
                                                                        &state.status_bar,
                                                                        state,
                                                                        loc_st,
                                                                        cx.entity(),
                                                                        status_avail_w,
                                                                    )
                                                                    .into_any_element(),
                                                                )
                                                            } else {
                                                                None
                                                            };
                                                            let tree = if matches!(
                                                                state.main_view.target,
                                                                crate::ui::views::types::ViewTarget::DiskUsage(_)
                                                            ) {
                                                                let vp_h: f32 = live_size.height.into();
                                                                let pane_h = (vp_h - 88.0).max(360.0);
                                                                let du_body = if let Some(ref du_state) = state.disk_usage {
                                                                    crate::ui::components::dialogs::DialogsView::build_disk_usage_tab_view(
                                                                        du_state,
                                                                        cx.entity(),
                                                                        layout_content_w,
                                                                        pane_h - if status_bar_el.is_some() { 30.0 } else { 0.0 },
                                                                    )
                                                                    .into_any_element()
                                                                } else {
                                                                    div()
                                                                        .w_full()
                                                                        .h_full()
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .text_size(px(13.0))
                                                                        .text_color(rgba(0xFFFFFF88u32))
                                                                        .child("Initializing Disk Usage Analyzer…")
                                                                        .into_any_element()
                                                                };
                                                                let mut du_col = div()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .flex_grow(1.0)
                                                                    .w_full()
                                                                    .h_full()
                                                                    .min_h(px(0.0))
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .w_full()
                                                                            .min_h(px(0.0))
                                                                            .child(du_body),
                                                                    );
                                                                if let Some(sb) = status_bar_el {
                                                                    du_col = du_col.child(sb);
                                                                }
                                                                du_col.into_any_element()
                                                            } else {
                                                                MainView::build_with_secondary(
                                                                    &state.main_view,
                                                                    state.file_items.clone(),
                                                                    &state.secondary_view,
                                                                    state.secondary_file_items.clone(),
                                                                    cx.entity(),
                                                                    settings_data,
                                                                    layout_content_w,
                                                                    sidebar_offset_x,
                                                                    status_bar_el,
                                                                )
                                                                .into_any_element()
                                                            };
                                                            // NOTE: bounded GPU image-cache wrap
                                                            // (gpui::image_cache) reverted 2026-10-15:
                                                            // it blanked the whole viewport (no files
                                                            // rendered despite 401 counted). The
                                                            // BoundedImageCache entity stays allocated
                                                            // until the blanking root cause is found.
                                                            let _ = &state.image_cache;
                                                            if state.terminal_drawer_open {
                                                                let cwd_str = state
                                                                    .active_view()
                                                                    .primary_path
                                                                    .to_string_lossy()
                                                                    .into_owned();
                                                                let cmd_text = state
                                                                    .terminal_input
                                                                    .text
                                                                    .clone();
                                                                let focused =
                                                                    state.terminal_drawer_focused;
                                                                let history_rows: Vec<AnyElement> =
                                                                    if let Some(ref pty) =
                                                                        state.pty_session
                                                                    {
                                                                        pty.snapshot_lines(18)
                                                                            .into_iter()
                                                                            .map(|line| {
                                                                                div()
                                                                                    .text_size(px(11.0))
                                                                                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                                                                    .child(line)
                                                                                    .into_any_element()
                                                                            })
                                                                            .collect()
                                                                    } else {
                                                                        state
                                                                            .terminal_history
                                                                            .iter()
                                                                            .rev()
                                                                            .take(12)
                                                                            .rev()
                                                                            .map(|(cmd, out, is_err)| {
                                                                                div()
                                                                                    .flex()
                                                                                    .flex_col()
                                                                                    .gap(px(2.0))
                                                                                    .child(
                                                                                        div()
                                                                                            .text_size(px(11.5))
                                                                                            .text_color(rgb(0x60CDFF))
                                                                                            .child(format!("> {cmd}")),
                                                                                    )
                                                                                    .children(if !out.is_empty() {
                                                                                        vec![div()
                                                                                            .text_size(px(11.0))
                                                                                            .text_color(if *is_err {
                                                                                                rgb(0xFF99A4)
                                                                                            } else {
                                                                                                rgba(UiConstants::TEXT_SECONDARY_RGBA)
                                                                                            })
                                                                                            .child(out.clone())]
                                                                                    } else {
                                                                                        vec![]
                                                                                    })
                                                                                    .into_any_element()
                                                                            })
                                                                            .collect()
                                                                    };
                                                                let v_clr = cx.entity();
                                                                let v_cls = cx.entity();
                                                                let v_foc = cx.entity();
                                                                let drawer = div()
                                                                    .h(px(200.0))
                                                                    .w_full()
                                                                    .flex_shrink_0()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .border_t(px(1.0))
                                                                    .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                                                                    .bg(rgba(0x141414F0u32))
                                                                    .child(
                                                                        div()
                                                                            .h(px(28.0))
                                                                            .px(px(12.0))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_between()
                                                                            .border_b(px(1.0))
                                                                            .border_color(rgba(0xFFFFFF12u32))
                                                                            .child(
                                                                                div()
                                                                                    .truncate()
                                                                                    .text_size(px(11.5))
                                                                                    .font_weight(FontWeight(600.0))
                                                                                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                                                                                    .child(format!("Terminal (F4) — {cwd_str}")),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .flex()
                                                                                    .items_center()
                                                                                    .gap(px(8.0))
                                                                                    .child(
                                                                                        div()
                                                                                            .cursor_pointer()
                                                                                            .text_size(px(11.0))
                                                                                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                                                                            .hover(|s| s.text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA)))
                                                                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                                                                cx.stop_propagation();
                                                                                                v_clr.update(cx, |this, cx| {
                                                                                                    if let Some(ref pty) = this.state.pty_session {
                                                                                                        pty.clear_screen();
                                                                                                    }
                                                                                                    this.state.terminal_history.clear();
                                                                                                    cx.notify();
                                                                                                });
                                                                                            })
                                                                                            .child("Clear"),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .cursor_pointer()
                                                                                            .text_size(px(11.0))
                                                                                            .font_family(UiConstants::FONT_ICONS)
                                                                                            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                                                                                            .hover(|s| s.text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA)))
                                                                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                                                                cx.stop_propagation();
                                                                                                v_cls.update(cx, |this, cx| {
                                                                                                    this.state.terminal_drawer_open = false;
                                                                                                    this.state.terminal_drawer_focused = false;
                                                                                                    cx.notify();
                                                                                                });
                                                                                            })
                                                                                            .child("\u{E711}"),
                                                                                    ),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_h(px(0.0))
                                                                            .overflow_hidden()
                                                                            .px(px(12.0))
                                                                            .py(px(6.0))
                                                                            .flex()
                                                                            .flex_col()
                                                                            .justify_end()
                                                                            .gap(px(4.0))
                                                                            .children(history_rows),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .h(px(30.0))
                                                                            .px(px(12.0))
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap(px(6.0))
                                                                            .border_t(px(1.0))
                                                                            .border_color(if focused {
                                                                                rgba(UiConstants::ACCENT_RGBA)
                                                                            } else {
                                                                                rgba(0xFFFFFF18u32)
                                                                            })
                                                                            .bg(rgba(0x00000040u32))
                                                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                                                cx.stop_propagation();
                                                                                v_foc.update(cx, |this, cx| {
                                                                                    this.state.terminal_drawer_focused = true;
                                                                                    cx.notify();
                                                                                });
                                                                            })
                                                                            .child(
                                                                                div()
                                                                                    .text_size(px(12.0))
                                                                                    .text_color(rgb(0x60CDFF))
                                                                                    .child(">"),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .flex_1()
                                                                                    .truncate()
                                                                                    .text_size(px(12.0))
                                                                                    .text_color(if cmd_text.is_empty() {
                                                                                        rgba(UiConstants::TEXT_MUTED_RGBA)
                                                                                    } else {
                                                                                        rgba(UiConstants::TEXT_PRIMARY_RGBA)
                                                                                    })
                                                                                    .child(if cmd_text.is_empty() {
                                                                                        "Type command and press Enter...".to_string()
                                                                                    } else if focused {
                                                                                        format!("{cmd_text}|")
                                                                                    } else {
                                                                                        cmd_text
                                                                                    }),
                                                                            ),
                                                                    );
                                                                div()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .w_full()
                                                                    .h_full()
                                                                    .min_h(px(0.0))
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .w_full()
                                                                            .min_h(px(0.0))
                                                                            .child(tree),
                                                                    )
                                                                    .child(drawer)
                                                                    .into_any_element()
                                                            } else {
                                                                tree
                                                            }
                                                        }),
                                                ),
                                        )
                                    })
                                    .children(if let Some(ref picker) = state.picker {
                                        vec![
                                            crate::ui::components::file_picker::PickerFooterView::build(
                                                picker,
                                                cx.entity(),
                                            )
                                            .into_any_element(),
                                        ]
                                    } else {
                                        vec![]
                                    }),
                            )
                    })
                    .into_any_element(),
            ],
        );

        let target_side_pane_w = if state.main_view.side_pane
            != crate::ui::views::main_view::SidePaneMode::None
            && !matches!(
                state.main_view.target,
                crate::ui::views::types::ViewTarget::Settings
                    | crate::ui::views::types::ViewTarget::DiskUsage(_)
            ) {
            state.main_view.side_pane_width.unwrap_or(300.0)
        } else {
            0.0
        };
        let side_pane_animating =
            (target_side_pane_w - state.main_view.side_pane_anim_width).abs() > 0.01;

        if animations_active
            || state.main_view.reflow_anim.active
            || state.secondary_view.reflow_anim.active
            || state.main_view.nav_entrance_progress < 1.0
            || state.secondary_view.nav_entrance_progress < 1.0
            || ((state.active_dialog.is_some()
                || state
                    .main_view
                    .toolbar_customization
                    .active_flyout
                    .is_some())
                && state.overlay_entrance_progress < 1.0)
            || (matches!(
                state.active_dialog,
                Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                    open_submenu: Some(_),
                    ..
                })
            ) && state.submenu_entrance_progress < 1.0)
            || side_pane_animating
            || state.status_center.has_active_animations()
            || state.sidebar.anim_start_time.is_some()
            || state.tab_drag.has_active_animations()
            || state
                .nav_bar
                .has_active_animations(state.main_view.search_state.loading)
            || state.main_view.drag_state.is_dragging
            || state.sidebar.bouncy_scroll.animating
            || state.sidebar.bouncy_scroll.post_settle_cooldown > 0
            || state.main_view.bouncy_scroll.animating
            || state.main_view.bouncy_scroll.post_settle_cooldown > 0
            || state.secondary_view.bouncy_scroll.animating
            || state.secondary_view.bouncy_scroll.post_settle_cooldown > 0
            || state.main_view.side_pane_bouncy_scroll.animating
            || state.main_view.side_pane_bouncy_scroll.post_settle_cooldown > 0
            || state.main_view.peek_bouncy_scroll.animating
            || state.main_view.peek_bouncy_scroll.post_settle_cooldown > 0
            || state.main_view.video_playing
            || (state.terminal_drawer_open && state.pty_session.is_some())
            || state.main_view.side_pane_resize_start_x.is_some()
            || self.state.highlighted_button.is_some()
        {
            window.request_animation_frame();
        }

        let mut tab_floating_overlays = TabBarView::render_floating_overlays(
            state.navigation.read(cx),
            &state.tab_drag,
            &state.tab_thumbnail_cache,
            f32::from(live_size.width),
            f32::from(live_size.height),
        );
        let toast_overlays =
            crate::ui::components::status_center::StatusCenterToastView::render_toasts(
                &state.status_center,
                cx.entity(),
                f32::from(live_size.width),
                f32::from(live_size.height),
            );
        tab_floating_overlays.extend(toast_overlays);
        if let Some(ref picker) = state.picker
            && let Some(filter_overlay) =
                crate::ui::components::file_picker::PickerFooterView::render_filter_dropdown_overlay(
                    picker,
                    cx.entity(),
                )
        {
            tab_floating_overlays.push(filter_overlay);
        }

        let mut base = {
            let view_drop = cx.entity();
            let view_drag_move = cx.entity();
            let view_slider_up = cx.entity();
            div()
                .id("app-root-drop-surface")
                .relative()
                .w(live_size.width)
                .h(live_size.height)
                .on_mouse_move(move |event, win, cx| {
                    let pos = gpui::point(event.position.x.into(), event.position.y.into());
                    let mods = event.modifiers;
                    let click_x: f32 = event.position.x.into();
                    let click_y: f32 = event.position.y.into();
                    let pressed_left = event.pressed_button == Some(MouseButton::Left);
                    view_drag_move.update(cx, |this, cx| {
                        if this.apply_active_text_drag_move(click_x, click_y, pressed_left, win) {
                            cx.notify();
                        }
                        if let Some(DialogType::CustomProperties { ref mut state }) =
                            this.state.active_dialog
                            && let Some((sx, sy, ox, oy)) = state.drag_anchor
                        {
                            if pressed_left {
                                let vp = win.viewport_size();
                                let max_x = ((f32::from(vp.width) - 620.0) * 0.5).max(0.0);
                                let max_y = ((f32::from(vp.height) - 530.0) * 0.5).max(0.0);
                                state.dialog_offset = (
                                    (ox + (click_x - sx)).clamp(-max_x, max_x),
                                    (oy + (click_y - sy)).clamp(-max_y, max_y),
                                );
                                cx.notify();
                            } else {
                                state.drag_anchor = None;
                            }
                        }
                        if this.state.settings_ui.thumb_slider_dragging {
                            let (left, width) = this
                                .state
                                .settings_ui
                                .thumb_slider_track_bounds
                                .lock()
                                .map(|g| *g)
                                .unwrap_or((0.0, 220.0));
                            let w = if width > 1.0 { width } else { 220.0 };
                            let ratio = ((click_x - left) / w).clamp(0.0, 1.0);
                            let raw = 1024.0 + ratio * (32768.0 - 1024.0);
                            let snapped = ((raw / 512.0).round() * 512.0).clamp(1024.0, 32768.0) as u32;
                            this.preview_thumbnail_cache_limit(snapped, cx);
                        }
                        if this.state.main_view.drag_state.is_dragging
                            || this.state.main_view.drag_state.pending_candidate.is_some()
                            || this.state.main_view.drag_state.pending_path_candidate.is_some()
                        {
                            this.update_file_drag_move(pos, mods, None, cx);
                        }
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_event, _win, cx| {
                    view_slider_up.update(cx, |this, cx| {
                        if this.finish_active_text_drag() {
                            cx.notify();
                        }
                        this.state.main_view.checkbox_drag_target = None;
                        this.state.secondary_view.checkbox_drag_target = None;
                        this.state.hover_preview_item = None;
                        if let Some(DialogType::CustomProperties { ref mut state }) =
                            this.state.active_dialog
                            && state.drag_anchor.is_some()
                        {
                            state.drag_anchor = None;
                        }
                        if this.state.settings_ui.thumb_slider_dragging {
                            this.state.settings_ui.thumb_slider_dragging = false;
                            let limit = this
                                .state
                                .settings
                                .read(cx)
                                .config
                                .experimental
                                .thumbnail_cache_size_limit;
                            this.apply_thumbnail_cache_limit(limit, cx);
                        }
                    });
                })
                .on_drop(move |paths: &gpui::ExternalPaths, _win, cx| {
                    let dropped: Vec<std::path::PathBuf> = paths.paths().to_vec();
                    view_drop.update(cx, |this, cx| {
                        this.handle_external_paths_drop(
                            &dropped,
                            None,
                            gpui::Modifiers::default(),
                            cx,
                        );
                    });
                })
        };
        if let Some(dialog) = &state.active_dialog {
            let settings_data = None;
            let overlay_progress = state.overlay_entrance_progress;
            let submenu_progress = state.submenu_entrance_progress;
            let dialog_el = crate::ui::components::dialogs::DialogsView::build_with_submenu_progress(
                dialog,
                state,
                cx.entity(),
                cx,
                settings_data,
                mica_geo.clone(),
                submenu_progress,
            )
            .into_any_element();
            let mut dialog_wrap = div().absolute().inset_0();
            if overlay_progress < 0.999 {
                let ease = crate::ui::components::bouncy_scroll::fluent_entrance_ease(
                    overlay_progress.clamp(0.0, 1.0),
                );
                dialog_wrap = dialog_wrap
                    .top(px(-6.0 * (1.0 - ease)))
                    .opacity(0.2 + 0.8 * ease);
            }
            let animated_dialog: AnyElement = dialog_wrap.child(dialog_el).into_any_element();
            base = base
                .child(main_content)
                .children(tab_floating_overlays)
                .child(animated_dialog);
        } else {
            base = base.child(main_content).children(tab_floating_overlays);
        }

        if let Some(ref menu) = state.text_context_menu {
            base = base.child(crate::ui::components::text_input::render_text_context_menu(
                menu,
                cx.entity(),
            ));
        }

        // Lightweight hover label for context-menu toolbar buttons and
        // classic rows (name + shortcut). Rendered last so it floats above
        // the open menu; only while a context menu is showing.
        let menu_open = matches!(
            state.active_dialog,
            Some(DialogType::ContextMenu { .. })
                | Some(DialogType::TabContextMenu { .. })
                | Some(DialogType::TabActionsDropdown { .. })
                | Some(DialogType::SidebarContextMenu { .. })
                | Some(DialogType::ColumnVisibilityMenu { .. })
        );
        if menu_open
            && let Some((text, pos)) = &self.menu_tip {
                base = base.child(
                    div()
                        .absolute()
                        .left(pos.x + px(14.0))
                        .top(pos.y + px(18.0))
                        .bg(rgba(0x2D2D2DFFu32))
                        .border(px(1.0))
                        .border_color(rgba(0x454545FFu32))
                        .rounded(px(6.0))
                        .shadow_lg()
                        .px(px(8.0))
                        .py(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgb(0xF3F3F3u32))
                                .child(text.clone()),
                        ),
                );
            }

        // Render sidebar collapsed-mode tooltip at app level (outside overflow-hidden areas)
        if state.sidebar.collapsed
            && let Some(sid) = state.sidebar.tooltip_section {
                // Find the section index in the current display order to compute Y offset
                let section_idx = state.sidebar.sections.iter().position(|s| s.id == sid);
                if let (Some(idx), Some(section)) = (
                    section_idx,
                    state.sidebar.sections.iter().find(|s| s.id == sid),
                ) {
                    // Top chrome (40px TabBar + 46px NavBar) + 40px home/padding + idx * 36px minus scroll
                    let tooltip_y =
                        86.0 + 40.0 + idx as f32 * 36.0 - state.sidebar.bouncy_scroll.offset;
                    base = base.child({
                        let sidebar_w = px(UiConstants::SIDEBAR_WIDTH_COLLAPSED_RAW as f32);
                        crate::ui::components::sidebar::SidebarView::render_tooltip(
                            section,
                            tooltip_y,
                            sidebar_w,
                            cx.entity(),
                        )
                    });
                }
            }

        // Render Back / Forward navigation history flyout when open
        if let Some((is_back, anchor_x)) = state.nav_bar.history_flyout {
            let entries: Vec<crate::core::path_util::FilesPath> = {
                let nav = state.navigation.read(cx);
                let tab = nav.tabs.active_tab();
                let use_secondary = state.main_view.pane_type
                    == crate::ui::views::main_view::PaneType::Dual
                    && nav.active_pane == PaneFocus::Secondary;
                if is_back {
                    if use_secondary {
                        tab.secondary_history_back.iter().cloned().collect()
                    } else {
                        tab.history_back.iter().cloned().collect()
                    }
                } else if use_secondary {
                    tab.secondary_history_forward.iter().cloned().collect()
                } else {
                    tab.history_forward.iter().cloned().collect()
                }
            };
            if !entries.is_empty() {
                let flyout = NavigationBarView::build_history_flyout(
                    is_back,
                    anchor_x,
                    &entries,
                    cx.entity(),
                );
                let v_close = cx.entity();
                base = base.child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .w(live_size.width)
                        .h(live_size.height)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            v_close.update(cx, |this, cx| {
                                this.state.nav_bar.history_flyout = None;
                                cx.notify();
                            });
                        })
                        .child(flyout),
                );
            }
        }

        // Render omnibar suggestions dropdown at app root level (outside nav bar's
        // fixed-height container) so it can extend below the nav bar.
        if state.nav_bar.show_suggestions && !state.nav_bar.suggestions.is_empty() {
            // NavBar padding=8px + 5 buttons(36px each) + 4 gaps(2px) + pill_gap(8px) = 204px from left
            // Right side: status bell (36px) + gap (8px) + padding (12px) = 56px
            let nav_btn_area = 5.0 * 36.0 + 4.0 * 2.0; // 188px
            let pill_left = 8.0 + nav_btn_area + 8.0; // 204px
            let anim_offset = (1.0 - state.nav_bar.dropdown_anim.clamp(0.0, 1.0)) * -6.0;
            let dropdown_top = 40.0 + 46.0 + anim_offset; // 86px
            let dropdown_width = (f32::from(live_size.width) - pill_left - 56.0).max(260.0);

            let dropdown =
                build_suggestions_dropdown(&state.nav_bar, &state.action_registry, cx.entity());
            let view_out = cx.entity();
            base = base.child(
                div()
                    .absolute()
                    .left(px(pill_left))
                    .top(px(dropdown_top))
                    .w(px(dropdown_width))
                    .opacity(state.nav_bar.dropdown_anim.clamp(0.15, 1.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down_out(move |_, _, cx| {
                        view_out.update(cx, |this, cx| {
                            this.dismiss_omnibar(cx);
                            this.commit_rename_if_active(cx);
                        });
                    })
                    .child(dropdown),
            );
        }

        // Render breadcrumb sibling dropdown at app root level (like tooltip pattern)
        if state.nav_bar.breadcrumb_dropdown_open
            && let Some((_dx, _dy)) = state.nav_bar.breadcrumb_dropdown_position
                && let Some(breadcrumb_focus) = state.breadcrumb_focus.clone()
                    && let Some(bd_dropdown) = build_breadcrumb_dropdown(
                        &state.nav_bar,
                        cx.entity(),
                        breadcrumb_focus.clone(),
                        f32::from(live_size.width),
                    ) {
                        if !breadcrumb_focus.is_focused(window) {
                            window.focus(&breadcrumb_focus, cx);
                        }

                        let view = cx.entity();
                        let view2 = cx.entity();
                        base = base.child(
                            bd_dropdown
                                .track_focus(&breadcrumb_focus)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down_out(move |_, _, cx| {
                                    view2.update(cx, |this, cx| {
                                        this.state.nav_bar.close_breadcrumb_dropdown();
                                        cx.notify();
                                    });
                                })
                                .on_scroll(
                                    move |_event: &gpui::ScrollEvent,
                                          _window: &mut Window,
                                          cx: &mut App| {
                                        cx.stop_propagation();
                                    },
                                )
                                .on_key_down(
                                    move |event: &gpui::KeyDownEvent,
                                          _window: &mut Window,
                                          cx: &mut App| {
                                        cx.stop_propagation();
                                        let ks = event.keystroke.clone();
                                        view.update(cx, |this, cx| {
                                            this.handle_breadcrumb_dropdown_key(&ks, cx);
                                        });
                                    },
                                ),
                        );
                    }

        // Render file preview tooltip on hover (at app level, outside overflow containers)
        if let Some(tip) = &self.hover_tooltip {
            use crate::ui::views::helpers::format_size;
            let item = &tip.item;
            let pos = tip.position;

            // ── Date formatting ──
            let date_str = crate::ui::views::helpers::format_system_time(item.modified);
            let size_bytes = item.size;
            let size_hr = format_size(size_bytes);

            // ── File type string & extension ──
            let raw_ext = std::path::Path::new(&item.name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            let file_type_str = if matches!(item.file_type, FileType::Directory) {
                "Folder".to_string()
            } else if raw_ext.is_empty() {
                "File".to_string()
            } else {
                format!("{} File", raw_ext.to_uppercase())
            };

            // ── Determine if this is an image with a cached thumbnail ──
            let extension = raw_ext.to_ascii_lowercase();
            let image_exts = [
                "jpg", "jpeg", "png", "gif", "bmp", "webp", "ico", "tiff", "tif", "heic", "heif",
            ];
            let is_image = image_exts.contains(&extension.as_str());
            let thumbnail_path = if is_image {
                self.state.main_view.icon_paths.get(&item.path).cloned()
            } else {
                None
            };

            // ── Tooltip sizing ──
            let tooltip_w = 280.0;
            let want_thumb_h = if thumbnail_path.is_some() { 110.0 } else { 0.0 };
            // Approximate text block height: 13px title + 3×11px lines + margins ≈ 70px
            let text_h = 70.0;
            let tooltip_h = 20.0 + want_thumb_h + text_h; // padding + thumb + info

            // ── Viewport-aware positioning ──
            let win_bounds = window.bounds();
            let win_w = win_bounds.size.width;
            let win_h = win_bounds.size.height;

            // Preferred: tooltip to the RIGHT and ABOVE the cursor
            let mut tx = pos.x + px(16.0);
            let mut ty = pos.y - px(tooltip_h) - px(8.0);

            // If tooltip would go off right edge, flip to left of cursor
            if tx + px(tooltip_w) + px(12.0) > win_w {
                tx = pos.x - px(tooltip_w) - px(16.0);
            }
            // Clamp left edge
            if tx < px(8.0) {
                tx = px(8.0);
            }
            // If tooltip would go off top edge, show below cursor
            if ty < px(4.0) {
                ty = pos.y + px(16.0);
            }
            // Clamp bottom edge
            if ty + px(tooltip_h) + px(4.0) > win_h {
                ty = (win_h - px(tooltip_h) - px(4.0)).max(px(4.0));
            }

            // ── Build tooltip element ──
            let mut info_div = div().flex().flex_col();

            // Add thumbnail image preview if available
            if let Some(thumb_path) = &thumbnail_path {
                info_div = info_div.child(
                    div()
                        .w_full()
                        .h(px(want_thumb_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_b(px(1.0))
                        .border_color(rgb(0x3A3A3A))
                        .mb(px(6.0))
                        .child(
                            img(thumb_path.clone())
                                .w(px(130.0))
                                .h(px(want_thumb_h - 8.0))
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(4.0)),
                        ),
                );
            }

            // File info text
            info_div = info_div
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xFFFFFF))
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(11.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .text_color(rgb(0xAAAAAA))
                        .child(format!("Type: {}", file_type_str)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .text_color(rgb(0xAAAAAA))
                        .child(format!("Size: {} ({} bytes)", size_hr, size_bytes)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .text_color(rgb(0xAAAAAA))
                        .child(format!("Date: {}", date_str)),
                );

            // Tooltip container with fade-in animation
            let tooltip = div()
                .absolute()
                .left(tx)
                .top(ty)
                .w(px(tooltip_w))
                .bg(rgba(UiConstants::BG_FLYOUT_MICA_RGBA))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF18u32))
                .rounded(px(8.0))
                .shadow_lg()
                .py(px(10.0))
                .px(px(12.0))
                .overflow_hidden()
                .child(info_div);

            base = base.child(tooltip.with_animation(
                "tooltip-fade",
                Animation::new(std::time::Duration::from_millis(120)),
                |elem, delta| elem.opacity(delta),
            ));
        }

        // Render button & command tooltip (at app level, outside overflow containers)
        if let Some(tip) = &self.button_tooltip {
            let pos = tip.position;
            let win_bounds = window.bounds();
            let win_w = win_bounds.size.width;
            let win_h = win_bounds.size.height;

            // Dynamically calculate estimated tooltip width based on label text + shortcut
            let text_len = tip.text.len() + tip.shortcut.as_ref().map_or(0, |s| s.len() + 2);
            let est_w = (text_len as f32 * 7.2 + 24.0).clamp(70.0, 420.0);

            // Center horizontally on the mouse cursor / icon
            let mut tx = pos.x - px(est_w / 2.0);
            if tx + px(est_w) > win_w - px(10.0) {
                tx = (win_w - px(est_w + 10.0)).max(px(8.0));
            }
            if tx < px(8.0) {
                tx = px(8.0);
            }

            // Vertical: if hovering near bottom (status bar), float above; otherwise below
            let mut ty = pos.y + px(22.0);
            if ty + px(36.0) > win_h {
                ty = (pos.y - px(34.0)).max(px(8.0));
            }

            let mut card = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .font_weight(FontWeight(500.0))
                        .text_color(rgb(UiConstants::TEXT_PRIMARY_RGB))
                        .child(tip.text.clone()),
                );

            if let Some(sc) = &tip.shortcut {
                card = card.child(
                    div()
                        .text_size(px(11.0))
                        .font_family(UiConstants::FONT_MAIN)
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(sc.clone()),
                );
            }

            let tooltip_elem = div()
                .absolute()
                .left(tx)
                .top(ty)
                .bg(rgba(UiConstants::BG_FLYOUT_MICA_RGBA))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF18u32))
                .rounded(px(6.0))
                .shadow_md()
                .py(px(4.0))
                .px(px(8.0))
                .child(card);

            base = base.child(tooltip_elem.with_animation(
                "btn-tooltip-fade",
                Animation::new(std::time::Duration::from_millis(100)),
                |elem, delta| elem.opacity(delta),
            ));
        }

        // Render rich sidebar item tooltip (at app level, outside overflow containers)
        if !menu_open
            && let Some(ref tip) = self.sidebar_tooltip {
                let win_w = f32::from(live_size.width);
                let win_h = f32::from(live_size.height);
                let max_left = (win_w - 290.0).max(8.0);
                let max_top = (win_h - 110.0).max(8.0);
                let tip_left = (f32::from(tip.position.x) + 14.0).clamp(8.0, max_left);
                let tip_top = (f32::from(tip.position.y) + 16.0).clamp(8.0, max_top);

                let mut card = div()
                    .absolute()
                    .left(px(tip_left))
                    .top(px(tip_top))
                    .w(px(250.0))
                    .bg(rgb(0x282828u32))
                    .border(px(1.0))
                    .border_color(rgba(0xFFFFFF22u32))
                    .rounded(px(6.0))
                    .shadow_lg()
                    .px(px(12.0))
                    .py(px(9.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .font_family(UiConstants::FONT_MAIN)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight(600.0))
                            .text_color(rgb(0xF5F5F5u32))
                            .child(tip.title.clone()),
                    );

                if let Some(detail) = &tip.detail_line {
                    card = card.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(0xE0E0E0u32))
                            .child(detail.clone()),
                    );
                }

                if let Some(pct) = tip.usage_percent {
                    let ratio = if pct.is_finite() {
                        (pct / 100.0).clamp(0.02, 1.0)
                    } else {
                        0.0
                    };
                    let bar_color = if pct >= 90.0 {
                        0xE81123u32
                    } else if pct >= 78.0 {
                        0xF7931Eu32
                    } else {
                        0x60CDFFu32
                    };
                    card = card.child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(rgba(0xFFFFFF1Cu32))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(ratio))
                                    .rounded(px(3.0))
                                    .bg(rgb(bar_color)),
                            ),
                    );
                }

                if let Some(sub) = &tip.subtitle {
                    card = card.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(0xA5A5A5u32))
                            .child(sub.clone()),
                    );
                }

                base = base.child(card);
            }

        if let Some(peek_modal) = MainView::render_peek_modal(
            &state.main_view,
            state.pane_view(state.active_pane_focus()),
            cx.entity(),
            f32::from(live_size.width),
            f32::from(live_size.height),
            mica_geo.clone(),
        ) {
            base = base.child(peek_modal);
        }

        if let Some(ref dial) = state.radial_dial {
            base = base.child(crate::ui::components::radial_dial::render_radial_dial(
                dial,
                f32::from(live_size.width),
                f32::from(live_size.height),
                cx.entity(),
            ));
        }

        if state.show_shortcut_overlay {
            base = base.child(self.build_shortcut_overlay(cx));
        }

        if state.splash_state.visible {
            base = base.child(crate::ui::components::splash_screen::SplashScreen::build(
                &state.splash_state,
                cx.entity(),
            ));
        }

        // FPS counter overlay (debug only: opt-in via FILES_RS_FPS=1 so the
        // chrome matches Files-community by default).
        let win_w = f32::from(live_size.width);
        if let Some(flyout_overlay) =
            ToolbarView::build_flyout_overlay(state, cx.entity(), mica_geo.clone(), win_w)
        {
            base = base.child(flyout_overlay);
        }

        if let Some(drag_badge) = MainView::render_floating_file_drag_badge(state) {
            base = base.child(drag_badge);
        }

        if state.status_bar.git_popover_open {
            base = base.child(StatusBarView::build_git_popover(
                &state.status_bar,
                cx.entity(),
            ));
        }

        if let Some((ref hp_path, ref hp_name, hp_size, hp_pos)) = state.hover_preview_item {
            let vp_w: f32 = live_size.width.into();
            let vp_h: f32 = live_size.height.into();
            let card_w = 240.0f32;
            let px_x: f32 = hp_pos.x.into();
            let px_y: f32 = hp_pos.y.into();
            let left = (px_x + 18.0).min((vp_w - card_w - 12.0).max(8.0));
            let top = (px_y + 18.0).min((vp_h - 210.0).max(8.0));
            let is_img = hp_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| {
                    matches!(
                        e.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                    )
                });
            let mut card = div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(card_w))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(rgba(0x1E1E1EF2u32))
                .border(px(1.0))
                .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
                .flex()
                .flex_col()
                .gap(px(6.0));
            if is_img {
                card = card.child(
                    gpui::img(hp_path.clone())
                        .w(px(card_w - 16.0))
                        .h(px(140.0))
                        .object_fit(gpui::ObjectFit::Contain)
                        .rounded(px(4.0)),
                );
            }
            card = card
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                        .child(hp_name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(crate::ui::components::status_bar::format_size(hp_size)),
                );
            base = base.child(card);
        }

        static SHOW_FPS_ENV: OnceLock<bool> = OnceLock::new();
        let show_fps_env = *SHOW_FPS_ENV.get_or_init(|| std::env::var_os("FILES_RS_FPS").is_some());
        let show_fps = show_fps_env || show_fps_cfg;
        if show_fps {
            let fps_text = format!("{:.0} FPS", self.fps_current);
            let fps_color = if self.fps_current >= 110.0 {
                rgba(0x00FF00CCu32)
            } else if self.fps_current >= 60.0 {
                rgba(0xFFFF00CCu32)
            } else {
                rgba(0xFF0000CCu32)
            };
            base = base.child(
                div()
                    .absolute()
                    .top(px(4.0))
                    .left(px(4.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(rgba(0x000000AAu32))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(fps_color)
                            .child(fps_text),
                    ),
            );
        }

        base.into_any_element()
    }
}
