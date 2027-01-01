use super::*;

impl AppWindow {
    pub fn show_context_menu(
        &mut self,
        item_index: Option<usize>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Clamp the menu inside the viewport (flip-up when near the bottom
        // edge) so tall menus never spill past the window like before.
        let vp = window.viewport_size();
        // Viewport-derived menu cap: tall (Expanded) menus scroll internally
        // instead of spilling past the main view, even on tiny windows.
        let max_h = (f32::from(vp.height) - 16.0).max(200.0);
        // Single settings read for the style: Expanded inlines the whole
        // classic list, so it reserves the full viewport (the menu body
        // scrolls internally past max_h instead of spilling).
        let menu_style = self
            .state
            .settings
            .read(cx)
            .config
            .preferences
            .context_menu_style;
        let expanded = menu_style == crate::config::config::ContextMenuStyle::Expanded;
        let mut x: f32 = position.x.into();
        let y: f32 = position.y.into();
        let vpw: f32 = vp.width.into();
        let vph: f32 = vp.height.into();
        if x + 292.0 > vpw {
            x = (vpw - 292.0).max(8.0);
        }
        // Keep the exact cursor click Y so `build_context_menu_dialog` can anchor the
        // Cut/Copy/Paste toolbar right next to the click point (at the top when opening
        // downward, or flipped to the bottom when opening upward near the bottom edge).
        let position = Point { x: px(x), y: px(y) };
        // Flyouts open left when there is no room on the right.
        let flip = x + 292.0 + 268.0 > vpw;
        // Pre-read selection data to avoid view.read(cx) crash during dialog render
        let selected_indices = &self.state.main_view.selected_indices;
        let has_selection = !selected_indices.is_empty();
        let selected_path = selected_indices
            .iter()
            .next()
            .and_then(|&idx| self.state.main_view.items.get(idx))
            .map(|item| item.path.clone());
        let selected_count = selected_indices.len();
        let is_dir = item_index
            .and_then(|idx| self.state.main_view.items.get(idx))
            .map(|item| {
                matches!(
                    item.file_type,
                    crate::storage::storage::FileType::Directory
                )
            })
            .unwrap_or(false);

        // A menu opening on top kills any visible hover tooltip (Files never
        // shows the preview popup above an open context menu). It also
        // invalidates any in-flight flyout timers from a previous menu.
        self.hover_tooltip = None;
        self.hover_item_index = None;
        self.hover_timer_task = None;
        self.submenu_grace = None;
        self.submenu_intent = None;
        self.state.context_menu_gen = self.state.context_menu_gen.wrapping_add(1);
        self.state.submenu_entrance_progress = 1.0;

        let active_view = self.state.active_view();
        let selected_paths: Vec<std::path::PathBuf> = active_view
            .selected_indices
            .iter()
            .filter_map(|&idx| active_view.items.get(idx))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        let current_dir_fp = active_view.primary_path.clone();
        let current_dir: std::path::PathBuf = current_dir_fp.as_path().to_path_buf();

        // "Windows classic" style: skip the GPUI menu entirely and show the
        // native shell popup (real verbs, real owners, zero porting).
        #[cfg(windows)]
        {
            if menu_style == crate::config::config::ContextMenuStyle::WindowsClassic {
                let (sx, sy) = {
                    use windows::Win32::Foundation::POINT;
                    use windows::Win32::Graphics::Gdi::ClientToScreen;
                    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                    let hwnd = unsafe { GetForegroundWindow() };
                    let mut pt = POINT {
                        x: f32::from(position.x) as i32,
                        y: f32::from(position.y) as i32,
                    };
                    if unsafe { ClientToScreen(hwnd, &mut pt) }.as_bool() {
                        (pt.x, pt.y)
                    } else {
                        (i32::MIN, i32::MIN)
                    }
                };
                std::thread::spawn(move || {
                    crate::platform::windows::shell_menu_service::show_classic_menu(
                        selected_paths,
                        current_dir,
                        sx,
                        sy,
                    );
                });
                return;
            }
        }

        let current_sort = self.state.active_view().sort.column.clone();
        let current_group = self.state.active_view().group_by;
        let pin_target = selected_path.as_ref().unwrap_or(&current_dir_fp);
        let is_pinned_to_sidebar = self.state.sidebar.sections.iter().any(|sec| {
            sec.items.iter().any(|item| {
                if let crate::ui::components::sidebar_state::SidebarItemId::Pinned(ref path) =
                    item.id
                {
                    path == pin_target
                } else {
                    false
                }
            })
        });
        let available_tags = self.state.settings.read(cx).config.tag_definitions.clone();
        let item_tags: Vec<String> = if let Some(idx) = item_index {
            let av = self.state.active_view();
            av.items
                .get(idx)
                .and_then(|item| av.item_tags(item))
                .map(|t| t.to_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            item_index,
            position,
            has_selection,
            selected_path,
            selected_count,
            is_dir,
            open_submenu: None,
            selected_paths,
            current_dir,
            classic: None,
            classic_loading: false,
            classic_open: Vec::new(),
            flip,
            expanded,
            max_h,
            win_w: vpw,
            win_h: vph,
            scroll_offset: 0.0,
            current_sort,
            current_group,
            is_pinned_to_sidebar,
            available_tags,
            item_tags,
        });
        // Preload the classic items the moment the menu opens (all styles):
        // phase 1 (labels) lands in ~50ms so the flyout renders instantly on
        // hover; phase 2 fills in the real icons right after.
        #[cfg(windows)]
        {
            if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                selected_paths,
                current_dir,
                ..
            }) = self.state.active_dialog.as_ref()
            {
                let lp = selected_paths.clone();
                let ld = current_dir.clone();
                self.load_classic_entries(lp, ld, cx);
            }
        }
        self.menu_tip = None;
        cx.notify();
    }

    /// Open the standard cursor-anchored context menu (with bottom-flipped Cut/Copy/Paste toolbar
    /// and classic shell submenu preload) for arbitrary paths — used by the WizTree treemap tab
    /// for single and Ctrl+Click multi-selected items.
    pub fn show_context_menu_for_paths(
        &mut self,
        selected_paths: Vec<std::path::PathBuf>,
        current_dir: std::path::PathBuf,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if selected_paths.is_empty() {
            return;
        }
        let vp = window.viewport_size();
        let max_h = (f32::from(vp.height) - 16.0).max(200.0);
        let menu_style = self
            .state
            .settings
            .read(cx)
            .config
            .preferences
            .context_menu_style;
        let expanded = menu_style == crate::config::config::ContextMenuStyle::Expanded;
        let mut x: f32 = position.x.into();
        let y: f32 = position.y.into();
        let vpw: f32 = vp.width.into();
        let vph: f32 = vp.height.into();
        if x + 292.0 > vpw {
            x = (vpw - 292.0).max(8.0);
        }
        let position = Point { x: px(x), y: px(y) };
        let flip = x + 292.0 + 268.0 > vpw;

        self.hover_tooltip = None;
        self.hover_item_index = None;
        self.hover_timer_task = None;
        self.submenu_grace = None;
        self.submenu_intent = None;
        self.state.context_menu_gen = self.state.context_menu_gen.wrapping_add(1);
        self.state.submenu_entrance_progress = 1.0;

        #[cfg(windows)]
        {
            if menu_style == crate::config::config::ContextMenuStyle::WindowsClassic {
                let (sx, sy) = {
                    use windows::Win32::Foundation::POINT;
                    use windows::Win32::Graphics::Gdi::ClientToScreen;
                    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                    let hwnd = unsafe { GetForegroundWindow() };
                    let mut pt = POINT {
                        x: f32::from(position.x) as i32,
                        y: f32::from(position.y) as i32,
                    };
                    if unsafe { ClientToScreen(hwnd, &mut pt) }.as_bool() {
                        (pt.x, pt.y)
                    } else {
                        (i32::MIN, i32::MIN)
                    }
                };
                std::thread::spawn(move || {
                    crate::platform::windows::shell_menu_service::show_classic_menu(
                        selected_paths,
                        current_dir,
                        sx,
                        sy,
                    );
                });
                return;
            }
        }

        let selected_count = selected_paths.len();
        let selected_path = selected_paths
            .first()
            .map(crate::core::path_util::FilesPath::new);
        let is_dir = selected_count == 1 && selected_paths[0].is_dir();
        let current_sort = self.state.active_view().sort.column.clone();
        let current_group = self.state.active_view().group_by;
        let is_pinned_to_sidebar = selected_path.as_ref().is_some_and(|pin_target| {
            self.state.sidebar.sections.iter().any(|sec| {
                sec.items.iter().any(|item| {
                    matches!(
                        &item.id,
                        crate::ui::components::sidebar_state::SidebarItemId::Pinned(p)
                            if p == pin_target
                    )
                })
            })
        });
        let available_tags = self.state.settings.read(cx).config.tag_definitions.clone();

        self.state.active_dialog = Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            item_index: None,
            position,
            has_selection: true,
            selected_path,
            selected_count,
            is_dir,
            open_submenu: None,
            selected_paths: selected_paths.clone(),
            current_dir: current_dir.clone(),
            classic: None,
            classic_loading: false,
            classic_open: Vec::new(),
            flip,
            expanded,
            max_h,
            win_w: vpw,
            win_h: vph,
            scroll_offset: 0.0,
            current_sort,
            current_group,
            is_pinned_to_sidebar,
            available_tags,
            item_tags: Vec::new(),
        });

        #[cfg(windows)]
        {
            self.load_classic_entries(selected_paths, current_dir, cx);
        }
        self.menu_tip = None;
        cx.notify();
    }

    /// Switch the open flyout submenu inside the context menu (hover-driven,
    /// Files-community parity). No-op unless a context menu is showing.
    pub fn set_open_submenu(
        &mut self,
        kind: Option<crate::ui::components::dialogs::SubmenuKind>,
        cx: &mut Context<Self>,
    ) {
        // Any submenu (re)entry invalidates a pending grace-close AND any
        // pending intent-switch.
        self.submenu_grace_cancel();
        self.submenu_intent_cancel();
        let mut start_load: Option<(Vec<std::path::PathBuf>, std::path::PathBuf)> = None;
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            open_submenu,
            selected_paths,
            current_dir,
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
        {
            if *open_submenu != kind {
                *open_submenu = kind;
                cx.notify();
            }
            // Leaving "Show more options" collapses nested classic paths.
            if kind != Some(crate::ui::components::dialogs::SubmenuKind::ShowMore) {
                classic_open.clear();
            }
            // "Show more options" loads the real classic items on first hover
            // (Files expands them inline). Runs on a background task; the
            // dialog re-renders when they arrive.
            if kind == Some(crate::ui::components::dialogs::SubmenuKind::ShowMore) {
                start_load = Some((selected_paths.clone(), current_dir.clone()));
            }
        }
        if let Some((lp, ld)) = start_load {
            self.load_classic_entries(lp, ld, cx);
        }
    }

    /// Load the real classic shell items on a background task. Used by the
    /// ShowMore first-hover and by Expanded-style menus at open time.
    pub fn load_classic_entries(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let should_load = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                classic: None,
                classic_loading: false,
                ..
            })
        );
        if !should_load {
            return;
        }
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            classic_loading,
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
        {
            *classic_loading = true;
            *classic_open = Vec::new();
        }
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                // Phase 1: labels/states only on background thread (no UI-thread COM block).
                let p1_paths = paths.clone();
                let p1_dir = dir.clone();
                let fast = async_app
                    .background_executor()
                    .spawn(async move {
                        crate::platform::windows::classic_menu::enumerate_classic_labels(
                            &p1_paths, &p1_dir,
                        )
                    })
                    .await;
                let expected_paths = paths.clone();
                let expected_dir = dir.clone();
                weak.update(&mut async_app, |this, cx| {
                    if let Some(
                        crate::ui::components::dialogs::DialogType::ContextMenu {
                            selected_paths: cur_paths,
                            current_dir: cur_dir,
                            classic,
                            ..
                        },
                    ) = this.state.active_dialog.as_mut()
                        && *cur_paths == expected_paths && *cur_dir == expected_dir {
                            *classic = Some(fast);
                            cx.notify();
                        }
                })
                .ok();
                let p2_paths = paths.clone();
                let p2_dir = dir.clone();
                let full = async_app
                    .background_executor()
                    .spawn(async move {
                        crate::platform::windows::classic_menu::enumerate_classic_menu(
                            &p2_paths, &p2_dir,
                        )
                    })
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if let Some(
                        crate::ui::components::dialogs::DialogType::ContextMenu {
                            selected_paths: cur_paths,
                            current_dir: cur_dir,
                            classic,
                            classic_loading,
                            ..
                        },
                    ) = this.state.active_dialog.as_mut()
                        && *cur_paths == paths && *cur_dir == dir {
                            *classic = Some(full);
                            *classic_loading = false;
                            cx.notify();
                        }
                })
                .ok();
            },
        );
        self.menu_task = Some(task);
        cx.notify();
    }

    /// Set the open path inside nested classic ("Show more options") submenus.
    pub fn set_classic_open(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        self.submenu_grace_cancel();
        self.submenu_intent_cancel();
        if let Some(crate::ui::components::dialogs::DialogType::ContextMenu {
            classic_open,
            ..
        }) = self.state.active_dialog.as_mut()
            && *classic_open != path {
                *classic_open = path;
                cx.notify();
            }
    }

    /// Invalidate any pending submenu grace-close (cursor re-entered).
    pub fn submenu_grace_cancel(&mut self) {
        self.submenu_grace_gen += 1;
        self.submenu_grace = None;
    }

    /// Hover-intent switch for top-level flyouts. First open (or re-entry)
    /// is instant; switching from one open flyout to a sibling waits ~200ms
    /// so diagonal travel toward the open panel is not killed by an instant
    /// takeover when the cursor brushes the sibling row.
    pub fn set_open_submenu_intent(
        &mut self,
        kind: crate::ui::components::dialogs::SubmenuKind,
        cx: &mut Context<Self>,
    ) {
        let switching = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                open_submenu: Some(_),
                ..
            })
        );
        if !switching {
            self.set_open_submenu(Some(kind), cx);
            return;
        }
        let already = matches!(
            self.state.active_dialog.as_ref(),
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                open_submenu,
                ..
            }) if *open_submenu == Some(kind)
        );
        if already {
            self.set_open_submenu(Some(kind), cx);
            return;
        }
        self.submenu_intent_gen += 1;
        let intent_gen = self.submenu_intent_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(75))
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if this.submenu_intent_gen == intent_gen {
                        this.set_open_submenu(Some(kind), cx);
                    }
                })
                .ok();
            },
        );
        self.submenu_intent = Some(task);
    }

    /// Hover-intent switch for nested classic paths. Descending into (or
    /// back out of) the open path is instant; jumping to a diverging sibling
    /// path waits ~200ms for the same diagonal-travel reason as above.
    pub fn set_classic_open_intent(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let open: Vec<usize> = match self.state.active_dialog.as_ref() {
            Some(crate::ui::components::dialogs::DialogType::ContextMenu {
                classic_open,
                ..
            }) => classic_open.clone(),
            _ => Vec::new(),
        };
        let along = path.starts_with(&open) || open.starts_with(&path);
        if open.is_empty() || along {
            self.set_classic_open(path, cx);
            return;
        }
        self.submenu_intent_gen += 1;
        let intent_gen = self.submenu_intent_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(75))
                    .await;
                weak.update(&mut async_app, |this, cx| {
                    if this.submenu_intent_gen == intent_gen {
                        this.set_classic_open(path, cx);
                    }
                })
                .ok();
            },
        );
        self.submenu_intent = Some(task);
    }

    /// Cancel a pending hover-intent switch (panel entered, menu closing).
    pub fn submenu_intent_cancel(&mut self) {
        self.submenu_intent_gen += 1;
        self.submenu_intent = None;
    }

    /// Close the open flyout after a short grace delay so diagonal cursor
    /// travel from a row into its (outside-bounds) flyout panel doesn't kill
    /// it mid-flight. `close` runs on expiry unless invalidated first.
    pub fn submenu_grace_close(
        &mut self,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.submenu_grace_gen += 1;
        let grace = self.submenu_grace_gen;
        let mut async_app = cx.to_async();
        let task = cx.spawn(
            move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
                async_app
                    .background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                weak
                    .update(&mut async_app, |this, cx| {
                        if this.submenu_grace_gen == grace {
                            if this.submenu_panel_hovered || this.submenu_row_hovered {
                                return;
                            }
                            close(this, cx);
                        }
                    })
                    .ok();
            },
        );
        self.submenu_grace = Some(task);
    }

    /// Invoke a classic verb, then close the menu. The invoke runs on a
    /// background task (fresh STA query + label guard, never a stale offset).
    pub fn invoke_classic(
        &mut self,
        offset: u32,
        label: String,
        paths: Vec<std::path::PathBuf>,
        dir: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.close_dialog(cx);
        let mut async_app = cx.to_async();
        let task = cx.spawn(move |weak: WeakEntity<Self>, _: &mut AsyncApp| async move {
            let res = async_app
                .background_executor()
                .spawn(async move {
                    crate::platform::windows::classic_menu::invoke_classic_verb(
                        &paths, &dir, offset, &label,
                    )
                })
                .await;
            weak.update(&mut async_app, |this, cx| {
                if let Err(e) = res {
                    tracing::warn!("Classic verb invoke failed: {:#}", e);
                    this.push_toast(
                        format!("Shell action failed: {}", e),
                        crate::ui::components::status_center::ToastSeverity::Warning,
                        cx,
                    );
                } else {
                    this.refresh(cx);
                }
            })
            .ok();
        });
        self.menu_task = Some(task);
    }

    /// Create "New Folder" in the current directory (used by the New â€º flyout).
    pub fn create_new_folder(&mut self, cx: &mut Context<Self>) {
        let current_dir = self
            .state
            .main_view
            .primary_path
            .as_path()
            .to_path_buf();
        let mut folder_name = "New Folder".to_string();
        let mut counter = 1;
        while current_dir.join(&folder_name).exists() {
            folder_name = format!("New Folder ({})", counter);
            counter += 1;
        }
        let new_folder_path = current_dir.join(&folder_name);
        match std::fs::create_dir(&new_folder_path) {
            Ok(_) => {
                tracing::info!("Created folder: {:?}", new_folder_path);
                self.refresh(cx);
            }
            Err(e) => {
                tracing::error!("Failed to create folder {:?}: {}", new_folder_path, e);
            }
        }
        self.close_dialog(cx);
    }

    /// Create "New Text Document.txt" in the current directory (New â€º flyout).
    pub fn create_new_text_document(&mut self, cx: &mut Context<Self>) {
        let current_dir = self
            .state
            .main_view
            .primary_path
            .as_path()
            .to_path_buf();
        let mut file_name = "New Text Document.txt".to_string();
        let mut counter = 1;
        while current_dir.join(&file_name).exists() {
            file_name = format!("New Text Document ({}).txt", counter);
            counter += 1;
        }
        let new_file_path = current_dir.join(&file_name);
        match std::fs::File::create(&new_file_path) {
            Ok(_) => {
                tracing::info!("Created file: {:?}", new_file_path);
                self.refresh(cx);
            }
            Err(e) => {
                tracing::error!("Failed to create file {:?}: {}", new_file_path, e);
            }
        }
        self.close_dialog(cx);
    }

    /// Dispatch the current selection to a SendTo target (Send to â€º flyout).
    /// Folders receive a copy of the files; anything else is launched with
    /// the selected paths as arguments (Explorer semantics, simplified).
    pub fn send_to_target(&mut self, target: std::path::PathBuf, cx: &mut Context<Self>) {
        let selected: Vec<std::path::PathBuf> = self
            .state
            .main_view
            .selected_indices
            .iter()
            .filter_map(|&idx| self.state.main_view.items.get(idx))
            .map(|item| item.path.as_path().to_path_buf())
            .collect();
        if target.is_dir() {
            for src in &selected {
                if let Some(name) = src.file_name() {
                    let dest = target.join(name);
                    if src.is_dir() {
                        let _ = copy_dir_recursive(src, &dest);
                    } else {
                        let _ = std::fs::copy(src, &dest);
                    }
                }
            }
            self.close_dialog(cx);
            self.refresh(cx);
        } else if !selected.is_empty() {
            #[cfg(windows)]
            {
                let target_owned = dunce::simplified(&target).to_path_buf();
                let selected_owned: Vec<std::path::PathBuf> = selected
                    .iter()
                    .map(|p| dunce::simplified(p).to_path_buf())
                    .collect();
                std::thread::spawn(move || {
                    use std::os::windows::ffi::OsStrExt;
                    let _com = crate::platform::windows::windows_interop::ComGuard::sta();
                    let verb_w: Vec<u16> = "open".encode_utf16().chain([0]).collect();
                    let file_w: Vec<u16> = target_owned
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect();
                    let args: String = selected_owned
                        .iter()
                        .map(|p| format!("\"{}\"", p.to_string_lossy()))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let args_w: Vec<u16> = args.encode_utf16().chain([0]).collect();
                    let dir_wide: Option<Vec<u16>> =
                        crate::platform::shell::resolve_launch_working_dir(&target_owned).map(
                            |p| {
                                p.as_os_str()
                                    .encode_wide()
                                    .chain(std::iter::once(0))
                                    .collect()
                            },
                        );
                    let mut sei = windows::Win32::UI::Shell::SHELLEXECUTEINFOW::default();
                    sei.cbSize = std::mem::size_of::<windows::Win32::UI::Shell::SHELLEXECUTEINFOW>() as u32;
                    sei.lpVerb = windows::core::PCWSTR(verb_w.as_ptr());
                    sei.lpFile = windows::core::PCWSTR(file_w.as_ptr());
                    sei.lpParameters = windows::core::PCWSTR(args_w.as_ptr());
                    sei.lpDirectory = dir_wide
                        .as_ref()
                        .map(|d| windows::core::PCWSTR(d.as_ptr()))
                        .unwrap_or(windows::core::PCWSTR::null());
                    sei.nShow = windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0;
                    unsafe {
                        let _ = windows::Win32::UI::Shell::ShellExecuteExW(&mut sei);
                    }
                });
            }
            self.close_dialog(cx);
        } else {
            self.close_dialog(cx);
        }
    }

    /// Show the column visibility toggle menu (right-click on column header)
    pub fn show_column_visibility_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.state.active_dialog =
            Some(crate::ui::components::dialogs::DialogType::ColumnVisibilityMenu { position });
        cx.notify();
    }

    /// Toggle a column's visibility
    pub fn toggle_column_visibility(&mut self, column: String, cx: &mut Context<Self>) {
        match column.as_str() {
            "Date Modified" => {
                self.state.main_view.column_visibility.date =
                    !self.state.main_view.column_visibility.date;
            }
            "Type" => {
                self.state.main_view.column_visibility.type_col =
                    !self.state.main_view.column_visibility.type_col;
            }
            "Size" => {
                self.state.main_view.column_visibility.size =
                    !self.state.main_view.column_visibility.size;
            }
            "Tags" => {
                self.state.main_view.column_visibility.tags =
                    !self.state.main_view.column_visibility.tags;
            }
            "Extension" => {
                self.state.main_view.column_visibility.extension =
                    !self.state.main_view.column_visibility.extension;
            }
            "Git Status" => {
                self.state.main_view.column_visibility.git_status =
                    !self.state.main_view.column_visibility.git_status;
            }
            _ => {}
        }
        cx.notify();
    }

    /// Mark selected cloud-synced items as "Always keep on this device" (`FILE_ATTRIBUTE_PINNED`).
    pub fn cloud_always_keep_on_device(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut ok = 0usize;
            let mut last_err = None;
            for p in paths {
                match crate::platform::cloud_filter_service::CloudFilterService::pin_always_keep_local(
                    &crate::core::path_util::FilesPath::from(p),
                ) {
                    Ok(()) => ok += 1,
                    Err(e) => last_err = Some(e.to_string()),
                }
            }
            (ok, last_err)
        });
        cx.foreground_executor()
            .spawn(async move {
                let (ok, err) = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let (msg, sev) = match err {
                        Some(e) if ok == 0 => (
                            e,
                            crate::ui::components::status_center::NotificationSeverity::Error,
                        ),
                        Some(e) => (
                            format!("Pinned {ok} item(s); last error: {e}"),
                            crate::ui::components::status_center::NotificationSeverity::Warning,
                        ),
                        None => (
                            format!("Pinned {ok} item(s) to stay available offline."),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                        ),
                    };
                    this.state.status_center.push_notification(
                        "Always keep on this device",
                        msg,
                        sev,
                        None,
                    );
                    this.refresh(cx);
                });
            })
            .detach();
    }

    /// Mark selected cloud-synced items as "Free up space" (`FILE_ATTRIBUTE_UNPINNED`).
    pub fn cloud_free_up_space(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let weak = cx.weak_entity();
        let mut async_cx = cx.to_async();
        let bg = cx.background_executor().spawn(async move {
            let mut ok = 0usize;
            let mut last_err = None;
            for p in paths {
                match crate::platform::cloud_filter_service::CloudFilterService::unpin_free_up_space(
                    &crate::core::path_util::FilesPath::from(p),
                ) {
                    Ok(()) => ok += 1,
                    Err(e) => last_err = Some(e.to_string()),
                }
            }
            (ok, last_err)
        });
        cx.foreground_executor()
            .spawn(async move {
                let (ok, err) = bg.await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    let (msg, sev) = match err {
                        Some(e) if ok == 0 => (
                            e,
                            crate::ui::components::status_center::NotificationSeverity::Error,
                        ),
                        Some(e) => (
                            format!("Unpinned {ok} item(s); last error: {e}"),
                            crate::ui::components::status_center::NotificationSeverity::Warning,
                        ),
                        None => (
                            format!("Marked {ok} item(s) as online-only to free up space."),
                            crate::ui::components::status_center::NotificationSeverity::Success,
                        ),
                    };
                    this.state.status_center.push_notification(
                        "Free up space",
                        msg,
                        sev,
                        None,
                    );
                    this.refresh(cx);
                });
            })
            .detach();
    }

    pub fn enter_compact_overlay(&mut self, cx: &mut Context<Self>) {
        tracing::info!("Entering compact overlay mode");
        let current_mode = if self.state.is_fullscreen {
            crate::ui::components::compact_overlay::WindowMode::Fullscreen
        } else {
            crate::ui::components::compact_overlay::WindowMode::Normal
        };
        self.state.compact_overlay.enter(current_mode);
        self.state.sidebar_visible = false;
        #[cfg(windows)]
        if self.state.window_hwnd != 0 {
            let hwnd_raw = self.state.window_hwnd;
            use windows::Win32::Foundation::{HWND, RECT};
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOMOVE, SWP_SHOWWINDOW,
            };
            let hwnd = HWND(hwnd_raw as *mut _);
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                self.state.compact_overlay.saved_rect = Some((
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top,
                ));
            }
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    rc.left,
                    rc.top,
                    420,
                    340,
                    SWP_NOMOVE | SWP_SHOWWINDOW,
                )
            };
        }
        cx.notify();
    }

    pub fn exit_compact_overlay(&mut self, cx: &mut Context<Self>) {
        tracing::info!("Exiting compact overlay mode");
        if let Some(_mode) = self.state.compact_overlay.exit() {
            self.state.sidebar_visible = true;
            #[cfg(windows)]
            if self.state.window_hwnd != 0 {
                let hwnd_raw = self.state.window_hwnd;
                use windows::Win32::Foundation::HWND;
                use windows::Win32::UI::WindowsAndMessaging::{
                    SetWindowPos, HWND_NOTOPMOST, SWP_NOMOVE, SWP_SHOWWINDOW,
                };
                let hwnd = HWND(hwnd_raw as *mut _);
                let (w, h) = self
                    .state
                    .compact_overlay
                    .saved_rect
                    .take()
                    .map(|(_, _, w, h)| (w.max(600), h.max(400)))
                    .unwrap_or((1200, 760));
                let _ = unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        w,
                        h,
                        SWP_NOMOVE | SWP_SHOWWINDOW,
                    )
                };
            }
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: String, cx: &mut Context<Self>) {
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            s.config.appearance.theme = theme;
            crate::ui::constants::ThemePalette::apply_from_appearance(&s.config.appearance);
            let _ = s.config.save();
        });
        cx.notify();
    }

    pub fn reorder_tab(&mut self, from_idx: usize, to_idx: usize, cx: &mut Context<Self>) {
        self.state.navigation.update(cx, |nav, _cx| {
            nav.tabs.reorder_tab(from_idx, to_idx);
        });
        self.save_session(cx);
        cx.notify();
    }

    /// Cycle Details -> List -> Cards -> Grid -> Columns -> Tree (toolbar View button).
    pub fn cycle_view_mode(&mut self, cx: &mut Context<Self>) {
        use crate::config::config::ViewMode as VM;
        let next = match self.state.main_view.view_mode {
            VM::Details => VM::List,
            VM::List => VM::Cards,
            VM::Cards => VM::Grid,
            VM::Grid => VM::Columns,
            VM::Columns => VM::Tree,
            VM::Tree => VM::Details,
        };
        self.set_view_mode(next, cx);
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let old_mode = self.state.main_view.view_mode;
        let current_zoom = self.state.main_view.zoom_level;
        let new_zoom = self.state.navigation.update(cx, |nav, _cx| {
            let tab = nav.tabs.active_tab_mut();
            // Save the old mode's zoom level
            tab.per_view_zoom_levels.insert(old_mode, current_zoom);
            // Switch to the new view mode
            tab.view_mode = mode;
            // Restore the new mode's saved zoom, or keep current zoom as default
            let mode_zoom = tab
                .per_view_zoom_levels
                .get(&mode)
                .copied()
                .unwrap_or(current_zoom);
            tab.zoom_level = mode_zoom;
            mode_zoom
        });
        self.state.main_view.view_mode = mode;
        self.state.main_view.zoom_level = new_zoom;
        self.state.secondary_view.view_mode = mode;
        self.state.secondary_view.zoom_level = new_zoom;
        if old_mode != mode {
            self.state.main_view.nav_entrance_progress = 0.0;
            self.state.secondary_view.nav_entrance_progress = 0.0;
        }

        if matches!(mode, ViewMode::Tree) {
            self.state.main_view.enter_tree_mode();
            self.state.secondary_view.enter_tree_mode();
        } else if matches!(old_mode, ViewMode::Tree) {
            self.state.main_view.exit_tree_mode();
            self.state.secondary_view.exit_tree_mode();
        }
        let main_sync = self.state.main_view.items.clone();
        let sec_sync = self.state.secondary_view.items.clone();
        self.state.file_items.update(cx, |m, _| m.items = main_sync);
        self.state.secondary_file_items.update(cx, |m, _| m.items = sec_sync);

        if let Some(crate::ui::components::dialogs::DialogType::ZoomSlider {
            ref mut current_zoom,
            ref mut current_mode,
            ..
        }) = self.state.active_dialog
        {
            *current_zoom = new_zoom;
            *current_mode = mode;
        }

        // Save last used view mode (always) + per-directory preferences if lock is enabled
        let path = self.state.main_view.primary_path.clone();
        let zoom_level = self.state.main_view.zoom_level;
        let view_lock = self.state.main_view.view_lock_enabled;
        let settings = self.state.settings.clone();
        settings.update(cx, move |s, _cx| {
            // Always persist as the global "last used" view mode
            s.config.view.last_view_mode = mode;
            s.config.view.last_zoom_level = zoom_level;

            // Save to per-directory preferences if lock is enabled
            if view_lock {
                let mut prefs = s.config.get_folder_preferences(&path);
                prefs.view_mode = mode;
                prefs.zoom_level = zoom_level;
                prefs.view_locked = true;
                s.config.set_folder_preferences(&path, prefs);
            }
            let _ = s.config.save();
        });

        // Persist session so per-tab view mode and zoom are saved
        self.save_session(cx);

        cx.notify();
    }

    /// Expand or collapse a directory node in main-view Tree Mode without blocking the UI thread.
    pub fn toggle_tree_folder(
        &mut self,
        pane_focus: crate::core::navigation_manager::PaneFocus,
        folder_path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let (was_expanded, has_cache, gen_token) = {
            let view = self.state.pane_view_mut(pane_focus);
            if !matches!(view.view_mode, ViewMode::Tree) {
                return;
            }
            if view.tree_expanded_paths.remove(&folder_path) {
                view.tree_loading_paths.remove(&folder_path);
                view.rebuild_tree_items();
                let updated = view.items.clone();
                self.state.pane_file_items(pane_focus).update(cx, |m, _| m.items = updated);
                cx.notify();
                return;
            }
            view.tree_expanded_paths.insert(folder_path.clone());
            if view.tree_children_cache.contains_key(&folder_path) {
                view.rebuild_tree_items();
                let updated = view.items.clone();
                self.state.pane_file_items(pane_focus).update(cx, |m, _| m.items = updated);
                cx.notify();
                return;
            }
            view.tree_loading_paths.insert(folder_path.clone());
            (false, false, view.tree_load_generation)
        };
        let _ = (was_expanded, has_cache);

        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        let folder_clone = folder_path.clone();

        cx.foreground_executor()
            .spawn(async move {
                let children: Vec<crate::domain::metadata::FileItem> = async_cx
                    .background_executor()
                    .spawn(async move {
                        if let Some((arch_path, inner_dir)) =
                            crate::storage::archive_service::ArchiveService::split_archive_path(
                                &folder_clone,
                            )
                        {
                            return crate::storage::archive_service::ArchiveService::list_virtual_directory(
                                &arch_path,
                                &inner_dir,
                            )
                            .unwrap_or_default();
                        }

                        let mut list = Vec::new();
                        let Ok(rd) = std::fs::read_dir(&folder_clone) else {
                            return list;
                        };
                        for entry in rd.filter_map(|e| e.ok()) {
                            let ep = entry.path();
                            let name = entry.file_name().to_string_lossy().into_owned();
                            let meta = entry.metadata().ok();
                            let is_dir = meta
                                .as_ref()
                                .map(|m| m.is_dir())
                                .unwrap_or_else(|| {
                                    entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                                });
                            let size = if is_dir {
                                crate::storage::folder_size::peek_cached_size(&ep).unwrap_or(0)
                            } else {
                                meta.as_ref().map(|m| m.len()).unwrap_or(0)
                            };
                            let modified = meta.as_ref().and_then(|m| m.modified().ok());
                            let created = meta.as_ref().and_then(|m| m.created().ok());
                            #[cfg(windows)]
                            let (is_hidden, is_system) = {
                                use std::os::windows::fs::MetadataExt;
                                let attrs = meta.as_ref().map(|m| m.file_attributes()).unwrap_or(0);
                                ((attrs & 0x2) != 0 || name.starts_with('.'), (attrs & 0x4) != 0)
                            };
                            #[cfg(not(windows))]
                            let (is_hidden, is_system) = (name.starts_with('.'), false);

                            list.push(crate::domain::metadata::FileItem {
                                name,
                                path: FilesPath::new(ep),
                                file_type: if is_dir {
                                    crate::storage::storage::FileType::Directory
                                } else {
                                    crate::storage::storage::FileType::File
                                },
                                size,
                                is_hidden,
                                is_system,
                                modified,
                                created,
                                tags: Vec::new(),
                                cloud_status: Default::default(),
                            });
                        }
                        list
                    })
                    .await;

                let _ = this_weak.update(&mut async_cx, |this, cx| {
                    let view = this.state.pane_view_mut(pane_focus);
                    view.tree_loading_paths.remove(&folder_path);
                    if view.tree_load_generation != gen_token {
                        return;
                    }
                    view.tree_children_cache.insert(folder_path.clone(), children);
                    if matches!(view.view_mode, ViewMode::Tree) {
                        view.rebuild_tree_items();
                        let updated = view.items.clone();
                        this.state
                            .pane_file_items(pane_focus)
                            .update(cx, |m, _| m.items = updated);
                        this.sync_pane_icon_paths();
                    }
                    cx.notify();
                });
            })
            .detach();
        cx.notify();
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.state.active_settings_tab = tab;
        if matches!(tab, SettingsTab::Advanced | SettingsTab::DevTools) {
            self.refresh_thumbnail_disk_stats(cx);
        }
        cx.notify();
    }

    pub fn restore_recycle_bin_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        if let Some(item) = self.state.pane_view(pane).recycle_bin_items.get(index) {
            let orig_path_str = item.original_path.clone();
            let item_name = item.name.clone();
            let path = std::path::PathBuf::from(&orig_path_str);
            let service = RecycleBinService::new();
            let progress_engine = self.state.progress_engine.clone();
            let mut async_cx = cx.to_async();
            let this_weak = cx.weak_entity();
            cx.foreground_executor()
                .spawn(async move {
                    let job_id = progress_engine
                        .start_job_with_meta(
                            format!("Restore {}", item_name),
                            crate::core::progress::OpKind::Other,
                            None,
                            1,
                        )
                        .await;
                    let res = async_cx
                        .background_executor()
                        .spawn(async move { service.restore_item(&path).await })
                        .await;
                    match &res {
                        Ok(_) => progress_engine.complete_job(job_id).await,
                        Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                    }
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if res.is_ok() {
                                let view = this.state.pane_view_mut(pane);
                                view.recycle_bin_items
                                    .retain(|it| it.original_path != orig_path_str);
                                view.selected_indices
                                    .retain(|&i| i < view.recycle_bin_items.len());
                            }
                            cx.notify();
                        })
                        .ok();
                })
                .detach();
        }
    }

    pub fn empty_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let count = self.state.pane_view(pane).recycle_bin_items.len().max(1) as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        "Empty Recycle Bin".to_string(),
                        crate::core::progress::OpKind::Delete,
                        None,
                        count,
                    )
                    .await;
                let res = async_cx
                    .background_executor()
                    .spawn(async move { service.empty().await })
                    .await;
                match &res {
                    Ok(_) => progress_engine.complete_job(job_id).await,
                    Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if res.is_ok() {
                            let view = this.state.pane_view_mut(pane);
                            view.recycle_bin_items.clear();
                            view.selected_indices.clear();
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn restore_all_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let count = self.state.pane_view(pane).recycle_bin_items.len().max(1) as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        "Restore all Recycle Bin items".to_string(),
                        crate::core::progress::OpKind::Other,
                        None,
                        count,
                    )
                    .await;
                let res = async_cx
                    .background_executor()
                    .spawn(async move { service.restore_all().await })
                    .await;
                match &res {
                    Ok(_) => progress_engine.complete_job(job_id).await,
                    Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        if res.is_ok() {
                            let view = this.state.pane_view_mut(pane);
                            view.recycle_bin_items.clear();
                            view.selected_indices.clear();
                        }
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn delete_recycle_bin_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        if let Some(item) = self.state.pane_view(pane).recycle_bin_items.get(index) {
            let orig_path_str = item.original_path.clone();
            let item_name = item.name.clone();
            let path = std::path::PathBuf::from(&orig_path_str);
            let service = RecycleBinService::new();
            let progress_engine = self.state.progress_engine.clone();
            let mut async_cx = cx.to_async();
            let this_weak = cx.weak_entity();
            cx.foreground_executor()
                .spawn(async move {
                    let job_id = progress_engine
                        .start_job_with_meta(
                            format!("Delete {} from Recycle Bin", item_name),
                            crate::core::progress::OpKind::Delete,
                            None,
                            1,
                        )
                        .await;
                    let res = async_cx
                        .background_executor()
                        .spawn(async move { service.delete_item(&path).await })
                        .await;
                    match &res {
                        Ok(_) => progress_engine.complete_job(job_id).await,
                        Err(e) => progress_engine.fail_job(job_id, e.to_string()).await,
                    }
                    this_weak
                        .update(&mut async_cx, |this, cx| {
                            if res.is_ok() {
                                let view = this.state.pane_view_mut(pane);
                                view.recycle_bin_items
                                    .retain(|it| it.original_path != orig_path_str);
                                view.selected_indices
                                    .retain(|&i| i < view.recycle_bin_items.len());
                            }
                            cx.notify();
                        })
                        .ok();
                })
                .detach();
        }
    }

    pub fn restore_selected_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let view = self.state.pane_view(pane);
        let paths: Vec<String> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.recycle_bin_items.get(idx).map(|it| it.original_path.clone()))
            .collect();
        if paths.is_empty() {
            return;
        }

        let total = paths.len() as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Restore {} Recycle Bin item(s)", total),
                        crate::core::progress::OpKind::Other,
                        None,
                        total,
                    )
                    .await;
                let pe_bg = progress_engine.clone();
                let (succeeded, failed) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_paths = std::collections::HashSet::new();
                        let mut errs = 0usize;
                        for (idx, p_str) in paths.into_iter().enumerate() {
                            if pe_bg
                                .cancel_flag(job_id)
                                .load(std::sync::atomic::Ordering::SeqCst)
                            {
                                break;
                            }
                            let p = std::path::PathBuf::from(&p_str);
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            crate::core::transfer::io_handle().block_on(pe_bg.report_with_items(
                                job_id,
                                idx as u64,
                                total,
                                idx as u64,
                                total,
                                &name,
                            ));
                            if service.restore_item(&p).await.is_ok() {
                                ok_paths.insert(p_str);
                            } else {
                                errs += 1;
                            }
                        }
                        (ok_paths, errs)
                    })
                    .await;
                if failed > 0 {
                    progress_engine
                        .fail_job(job_id, format!("Failed to restore {} item(s)", failed))
                        .await;
                } else {
                    progress_engine.complete_job(job_id).await;
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        let view = this.state.pane_view_mut(pane);
                        if !succeeded.is_empty() {
                            view.recycle_bin_items
                                .retain(|it| !succeeded.contains(&it.original_path));
                        }
                        view.selected_indices.clear();
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

    pub fn delete_selected_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let pane = self.state.active_pane_focus();
        let view = self.state.pane_view(pane);
        let paths: Vec<String> = view
            .selected_indices
            .iter()
            .filter_map(|&idx| view.recycle_bin_items.get(idx).map(|it| it.original_path.clone()))
            .collect();
        if paths.is_empty() {
            return;
        }

        let total = paths.len() as u64;
        let service = RecycleBinService::new();
        let progress_engine = self.state.progress_engine.clone();
        let mut async_cx = cx.to_async();
        let this_weak = cx.weak_entity();
        cx.foreground_executor()
            .spawn(async move {
                let job_id = progress_engine
                    .start_job_with_meta(
                        format!("Delete {} Recycle Bin item(s)", total),
                        crate::core::progress::OpKind::Delete,
                        None,
                        total,
                    )
                    .await;
                let pe_bg = progress_engine.clone();
                let (succeeded, failed) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_paths = std::collections::HashSet::new();
                        let mut errs = 0usize;
                        for (idx, p_str) in paths.into_iter().enumerate() {
                            if pe_bg
                                .cancel_flag(job_id)
                                .load(std::sync::atomic::Ordering::SeqCst)
                            {
                                break;
                            }
                            let p = std::path::PathBuf::from(&p_str);
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            crate::core::transfer::io_handle().block_on(pe_bg.report_with_items(
                                job_id,
                                idx as u64,
                                total,
                                idx as u64,
                                total,
                                &name,
                            ));
                            if service.delete_item(&p).await.is_ok() {
                                ok_paths.insert(p_str);
                            } else {
                                errs += 1;
                            }
                        }
                        (ok_paths, errs)
                    })
                    .await;
                if failed > 0 {
                    progress_engine
                        .fail_job(job_id, format!("Failed to delete {} item(s)", failed))
                        .await;
                } else {
                    progress_engine.complete_job(job_id).await;
                }
                this_weak
                    .update(&mut async_cx, |this, cx| {
                        let view = this.state.pane_view_mut(pane);
                        if !succeeded.is_empty() {
                            view.recycle_bin_items
                                .retain(|it| !succeeded.contains(&it.original_path));
                        }
                        view.selected_indices.clear();
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
    }

}
