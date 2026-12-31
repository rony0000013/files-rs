#![allow(dead_code)]

use crate::config::config::{ContextMenuStyle, GroupColumn, SortBy, ViewMode};
use crate::core::action_registry::{ActionCategory, ActionKind, KeyCombination};
use crate::ui::components::dialogs::{
    KeyBindingRecorderState, SettingsPreReadData, SettingsTab,
};
use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputStyle,
};
use crate::ui::constants::UiConstants;
use gpui::*;
use std::rc::Rc;


mod actions;
mod advanced_about;
mod appearance;
mod general;
mod layout_folders;
mod tags_toolbar_dev;

impl crate::ui::components::dialogs::DialogsView {
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // WinUI 3 Fluent Settings Primitives (SettingsCard, SettingsExpander, Keycaps)
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub(crate) fn settings_section_heading(label: &str) -> impl IntoElement {
        div()
            .text_size(px(14.0))
            .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
            .font_weight(FontWeight(600.0))
            .mt(px(16.0))
            .mb(px(6.0))
            .child(label.to_string())
    }

    pub(crate) fn settings_group_header(label: &str) -> impl IntoElement {
        Self::settings_section_heading(label)
    }

    /// WinUI 3 `SettingsCard` container with optional Fluent icon, header, description, and right-aligned control.
    pub(crate) fn settings_card(
        icon: Option<&str>,
        title: &str,
        description: Option<&str>,
        control: impl IntoElement,
    ) -> Div {
        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .flex_1()
            .min_w(px(0.0));

        if let Some(glyph) = icon {
            left = left.child(
                div()
                    .w(px(24.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .font_family(UiConstants::FONT_ICONS)
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(glyph.to_string()),
            );
        }

        let mut text_col = div().flex().flex_col().gap(px(2.0)).flex_1().min_w(px(0.0));
        text_col = text_col.child(
            div()
                .text_size(px(13.5))
                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                .child(title.to_string()),
        );
        if let Some(desc) = description
            && !desc.is_empty() {
                text_col = text_col.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(desc.to_string()),
                );
            }
        left = left.child(text_col);

        div()
            .w_full()
            .min_h(px(62.0))
            .px(px(16.0))
            .py(px(12.0))
            .bg(rgba(0xFFFFFF09u32))
            .border(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(left)
            .child(div().flex_shrink_0().flex().items_center().child(control))
    }

    /// Clickable WinUI 3 `SettingsCard` with action icon on the right.
    pub(crate) fn settings_clickable_card(
        icon: Option<&str>,
        title: &str,
        description: Option<&str>,
        action_glyph: &str,
        on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let right = div()
            .text_size(px(14.0))
            .font_family(UiConstants::FONT_ICONS)
            .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
            .child(action_glyph.to_string());
        Self::settings_card(icon, title, description, right)
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xFFFFFF12u32)))
            .on_mouse_down(MouseButton::Left, on_click)
    }

    /// Nested row inside a `SettingsExpander`.
    pub(crate) fn settings_expander_row(
        title: &str,
        description: Option<&str>,
        control: impl IntoElement,
    ) -> Div {
        let mut text_col = div().flex().flex_col().gap(px(2.0)).flex_1().min_w(px(0.0));
        text_col = text_col.child(
            div()
                .text_size(px(13.0))
                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                .child(title.to_string()),
        );
        if let Some(desc) = description
            && !desc.is_empty() {
                text_col = text_col.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(desc.to_string()),
                );
            }

        div()
            .w_full()
            .min_h(px(52.0))
            .pl(px(56.0))
            .pr(px(16.0))
            .py(px(10.0))
            .border_t(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .bg(rgba(0x00000018u32))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(text_col)
            .child(div().flex_shrink_0().flex().items_center().child(control))
    }

    /// WinUI 3 `SettingsExpander` with collapsible header and seamless child rows.
    pub(crate) fn settings_expander(
        expander_id: &str,
        expanded: bool,
        icon: &str,
        title: &str,
        description: Option<&str>,
        header_control: Option<AnyElement>,
        items: Vec<AnyElement>,
        view: Entity<crate::app::AppWindow>,
    ) -> Div {
        let key_owned = expander_id.to_string();
        let v_toggle = view.clone();

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .flex_1()
            .min_w(px(0.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, {
                let k = key_owned.clone();
                let v = v_toggle.clone();
                move |_, _, cx| {
                    v.update(cx, |this, cx| {
                        this.state.settings_ui.toggle_expander(&k);
                        cx.notify();
                    });
                }
            })
            .child(
                div()
                    .w(px(24.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .font_family(UiConstants::FONT_ICONS)
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .child(icon.to_string()),
            );

        let mut text_col = div().flex().flex_col().gap(px(2.0)).flex_1().min_w(px(0.0));
        text_col = text_col.child(
            div()
                .text_size(px(13.5))
                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                .child(title.to_string()),
        );
        if let Some(desc) = description
            && !desc.is_empty() {
                text_col = text_col.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(desc.to_string()),
                );
            }
        left = left.child(text_col);

        let mut right = div().flex().flex_row().items_center().gap(px(12.0)).flex_shrink_0();
        if let Some(ctrl) = header_control {
            right = right.child(ctrl);
        }
        right = right.child(
            div()
                .w(px(28.0))
                .h(px(28.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgba(UiConstants::BG_ITEM_HOVER_RGBA)))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    v_toggle.update(cx, |this, cx| {
                        this.state.settings_ui.toggle_expander(&key_owned);
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_family(UiConstants::FONT_ICONS)
                        .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                        .child(if expanded { "\u{E70E}" } else { "\u{E70D}" }),
                ),
        );

        let mut container = div()
            .w_full()
            .bg(rgba(0xFFFFFF09u32))
            .border(px(1.0))
            .border_color(rgba(UiConstants::CARD_STROKE_RGBA))
            .rounded(px(6.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .min_h(px(62.0))
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .hover(|s| s.bg(rgba(0xFFFFFF06u32)))
                    .child(left)
                    .child(right),
            );

        if expanded && !items.is_empty() {
            container = container.children(items);
        }

        container
    }

    /// WinUI 3 `ToggleSwitch` with `"On"` / `"Off"` state label and pill thumb.
    pub(crate) fn settings_toggle_switch(
        on: bool,
        key: &'static str,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_toggle = view.clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                v_toggle.update(cx, |this, cx| this.toggle_setting(key, cx));
                Self::apply_chrome_live(key, window, &v_toggle, cx);
            })
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .min_w(px(24.0))
                    .text_right()
                    .child(if on { "On" } else { "Off" }),
            )
            .child(
                div()
                    .w(px(40.0))
                    .h(px(20.0))
                    .bg(if on {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0xFFFFFF18u32)
                    })
                    .border(px(1.0))
                    .border_color(if on {
                        rgba(UiConstants::ACCENT_RGBA)
                    } else {
                        rgba(0xFFFFFF45u32)
                    })
                    .rounded(px(10.0))
                    .flex()
                    .items_center()
                    .px(px(3.0))
                    .child(
                        div()
                            .w(px(12.0))
                            .h(px(12.0))
                            .bg(if on {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(0xCCCCCC)
                            })
                            .rounded(px(6.0))
                            .ml(if on { px(20.0) } else { px(0.0) }),
                    ),
            )
    }

    pub(crate) fn build_compact_btn(
        label: impl Into<String>,
        active: bool,
        on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let mut btn = div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
                cx.stop_propagation();
                on_click(ev, win, cx);
            });

        if active {
            btn = btn
                .bg(rgba(UiConstants::ACCENT_RGBA))
                .text_color(rgb(0xFFFFFF))
                .font_weight(FontWeight(600.0));
        } else {
            btn = btn
                .bg(rgba(0xFFFFFF10u32))
                .border(px(1.0))
                .border_color(rgba(UiConstants::STROKE_RGBA))
                .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                .hover(|s| s.bg(rgba(0xFFFFFF20u32)));
        }
        btn.child(label.into())
    }

    /// Render WinUI 3 `KeyboardShortcut` keycaps (e.g. `[Ctrl] + [Shift] + [N]` or `[ðŸ–± Mouse 4 (Back)]`).
    pub(crate) fn render_keybinding_pills(combo: Option<&KeyCombination>) -> impl IntoElement {
        let Some(k) = combo.filter(|c| !c.is_empty()) else {
            return div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .bg(rgba(0xFFFFFF08u32))
                .border(px(1.0))
                .border_color(rgba(0xFFFFFF15u32))
                .text_size(px(11.5))
                .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                .child("Unbound")
                .into_any_element();
        };

        let tokens = k.display_tokens();
        let is_mouse = k.is_mouse();
        let mut row = div().flex().flex_row().items_center().gap(px(4.0));

        for (i, tok) in tokens.iter().enumerate() {
            if i > 0 {
                row = row.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(UiConstants::TEXT_MUTED_RGBA))
                        .child("+"),
                );
            }
            let is_last_mouse = is_mouse && i + 1 == tokens.len();
            let mut keycap = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(4.0))
                .bg(if is_last_mouse {
                    rgba(0x0078D428u32)
                } else {
                    rgba(0xFFFFFF14u32)
                })
                .border(px(1.0))
                .border_b(px(2.0))
                .border_color(if is_last_mouse {
                    rgba(0x60CDFF66u32)
                } else {
                    rgba(0xFFFFFF28u32)
                });

            if is_last_mouse {
                keycap = keycap.child(
                    div()
                        .text_size(px(11.0))
                        .font_family(UiConstants::FONT_ICONS)
                        .text_color(rgb(0x60CDFF))
                        .child("\u{E962}"),
                );
            }
            keycap = keycap.child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight(500.0))
                    .text_color(if is_last_mouse {
                        rgb(0x60CDFF)
                    } else {
                        rgba(UiConstants::TEXT_PRIMARY_RGBA)
                    })
                    .child(tok.clone()),
            );
            row = row.child(keycap);
        }

        row.into_any_element()
    }

    pub(crate) fn settings_tab_btn(
        label: &str,
        tab: SettingsTab,
        active: bool,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .bg(if active {
                rgba(0xFFFFFF15u32)
            } else {
                rgba(0x00000000u32)
            })
            .hover(|s| s.bg(rgba(0xFFFFFF10u32)))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                view.update(cx, |this, cx| this.set_settings_tab(tab, cx));
            })
            .child(
                div()
                    .text_size(AbsoluteLength::Pixels(px(14.0)))
                    .text_color(if active {
                        rgb(UiConstants::TEXT_PRIMARY_RGB)
                    } else {
                        rgb(UiConstants::TEXT_SECONDARY_RGB)
                    })
                    .child(label.to_string()),
            )
    }

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // Main Settings Content Dispatcher + Global Search Results
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub(crate) fn build_settings_content<'a>(
        tab: SettingsTab,
        config: &'a crate::config::config::AppConfig,
        data: &'a SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement + 'a {
        if !data.ui_state.search_query.trim().is_empty() {
            return Self::build_settings_search_results(
                &data.ui_state.search_query,
                data,
                view,
            )
            .into_any_element();
        }

        match tab {
            SettingsTab::General => {
                Self::build_general_settings(config, data, view).into_any_element()
            }
            SettingsTab::Appearance => {
                Self::build_appearance_settings(config, data, view).into_any_element()
            }
            SettingsTab::Layout => {
                Self::build_layout_settings(config, data, view).into_any_element()
            }
            SettingsTab::Folders => {
                Self::build_folders_settings(config, data, view).into_any_element()
            }
            SettingsTab::Actions => {
                Self::build_actions_settings(config, data, view).into_any_element()
            }
            SettingsTab::Tags => {
                Self::build_tags_settings(config, data, view).into_any_element()
            }
            SettingsTab::Toolbar => {
                Self::build_toolbar_settings(config, data, view).into_any_element()
            }
            SettingsTab::DevTools => {
                Self::build_devtools_settings(config, data, view).into_any_element()
            }
            SettingsTab::Advanced => {
                Self::build_advanced_settings(config, data, view).into_any_element()
            }
            SettingsTab::About => {
                Self::build_about_settings(config, data, view).into_any_element()
            }
        }
    }

    /// Global Settings Search Results (`Files-community` `SettingsPage.xaml` search repeater).
    fn build_settings_search_results(
        query: &str,
        data: &SettingsPreReadData,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let q = query.trim().to_lowercase();
        let catalog: &[(&str, &str, SettingsTab, Option<&str>)] = &[
            ("Language", "General â€º Language", SettingsTab::General, None),
            ("Date format", "General â€º Date format", SettingsTab::General, None),
            ("Startup settings", "General â€º Startup settings", SettingsTab::General, Some("general_startup")),
            ("Continue where you left off", "General â€º Startup settings", SettingsTab::General, Some("general_startup")),
            ("Always switch to newly opened tab", "General â€º Tabs", SettingsTab::General, None),
            ("Widgets (Quick Access, Drives, Tags, Recent Files)", "General â€º Widgets", SettingsTab::General, Some("general_widgets")),
            ("Dual pane mode & split direction", "General â€º Dual Pane", SettingsTab::General, None),
            ("Right-click context menu options", "General â€º Context Menu", SettingsTab::General, Some("general_context_menu")),
            ("Properties dialog style (Files modern vs Windows classic)", "General â€º Properties dialog", SettingsTab::General, None),
            ("Open properties in a separate window", "General â€º Properties dialog", SettingsTab::General, None),
            ("Smooth scrolling & tab wheel direction", "General â€º Scrolling", SettingsTab::General, None),
            ("Theme (Dark, Light, System)", "Appearance â€º Theme", SettingsTab::Appearance, None),
            ("Backdrop material (Mica Alt, Mica, Acrylic)", "Appearance â€º Backdrop material", SettingsTab::Appearance, None),
            ("Background color & theme presets", "Appearance â€º Background color", SettingsTab::Appearance, Some("appearance_theme_colors")),
            ("Font family & font size", "Appearance â€º Font", SettingsTab::Appearance, None),
            ("Address bar & Status Center button", "Appearance â€º Address bar", SettingsTab::Appearance, Some("appearance_address_bar")),
            ("Toolbar & Status bar visibility", "Appearance â€º Toolbar", SettingsTab::Appearance, Some("appearance_toolbar")),
            ("Sync folder preferences across directories", "Layout â€º Folder overrides", SettingsTab::Layout, None),
            ("Default layout type (Details, List, Grid, Columns, Adaptive)", "Layout â€º Layout type", SettingsTab::Layout, None),
            ("Default sorting & sort priority", "Layout â€º Sorting & grouping â€º Sort by", SettingsTab::Layout, Some("layout_sort")),
            ("Default grouping & date unit", "Layout â€º Sorting & grouping â€º Group by", SettingsTab::Layout, Some("layout_group")),
            ("Details view columns & auto-size", "Layout â€º Details view â€º Columns", SettingsTab::Layout, Some("layout_columns")),
            ("Show hidden files, dot files, protected system files & ADS", "Files & folders â€º Display â€º Hidden items", SettingsTab::Folders, Some("folders_hidden")),
            ("Show file extensions, thumbnails & selection checkboxes", "Files & folders â€º Display", SettingsTab::Folders, None),
            ("Single-click vs double-click to open files and folders", "Files & folders â€º Behaviors â€º Single-click to open", SettingsTab::Folders, Some("folders_single_click")),
            ("Delete confirmation policy", "Files & folders â€º Behaviors â€º Confirm delete", SettingsTab::Folders, None),
            ("Double-click blank space to go up", "Files & folders â€º Behaviors", SettingsTab::Folders, None),
            ("Calculate folder sizes & size units", "Files & folders â€º Behaviors â€º Calculate folder sizes", SettingsTab::Folders, Some("folders_sizes")),
            ("Keyboard shortcuts & customizable commands", "Actions â€º Commands", SettingsTab::Actions, Some("actions_commands")),
            ("Mouse combinations (Middle-click, Mouse 4/5, Ctrl+Wheel, Double-click)", "Actions â€º Mouse Combinations", SettingsTab::Actions, Some("actions_mouse")),
            ("File tags & custom tag colors", "File tags â€º Manage tags", SettingsTab::Tags, Some("tags_list")),
            ("Customize toolbar buttons", "Toolbar â€º Context commands", SettingsTab::Toolbar, None),
            ("Open in IDE (VS Code, Zed, Cursor, RustRover)", "Dev tools â€º IDE integration", SettingsTab::DevTools, Some("devtools_ide")),
            ("Export / Import settings & edit settings.json", "Advanced â€º Settings file", SettingsTab::Advanced, None),
            ("Thumbnail cache size & clear cache", "Advanced â€º Experimental â€º Cache thumbnails", SettingsTab::Advanced, Some("advanced_cache")),
            ("Render backend (Auto, CPU, iGPU, Dedicated GPU)", "Advanced â€º Render backend", SettingsTab::Advanced, None),
            ("Set as default file manager & startup", "Advanced â€º System integration", SettingsTab::Advanced, None),
            ("Version info, GitHub repo, documentation & licenses", "About â€º Application info", SettingsTab::About, Some("about_oss")),
        ];

        let mut results: Vec<AnyElement> = Vec::new();
        for &(header, path_desc, target_tab, expander_opt) in catalog {
            if header.to_lowercase().contains(&q) || path_desc.to_lowercase().contains(&q) {
                let v = view.clone();
                let exp_owned = expander_opt.map(|s| s.to_string());
                results.push(
                    Self::settings_clickable_card(
                        Some("\u{E721}"),
                        header,
                        Some(path_desc),
                        "\u{E76C}",
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.state.settings_ui.search_query.clear();
                                this.state.settings_ui.search_focused = false;
                                if let Some(ref k) = exp_owned {
                                    this.state.settings_ui.expanded_sections.insert(k.clone());
                                }
                                this.set_settings_tab(target_tab, cx);
                            });
                        },
                    )
                    .into_any_element(),
                );
            }
        }

        // Also match individual keyboard/mouse actions!
        for (act, combo_opt, _) in &data.all_actions {
            let combo_str = combo_opt
                .as_ref()
                .map(|c| c.to_string())
                .unwrap_or_default();
            if act.label().to_lowercase().contains(&q)
                || act.description().to_lowercase().contains(&q)
                || combo_str.to_lowercase().contains(&q)
            {
                let v = view.clone();
                let act_label = format!("Action: {} ({})", act.label(), if combo_str.is_empty() { "Unbound" } else { &combo_str });
                let act_desc = format!("Actions â€º {} â€” {}", act.category().label(), act.description());
                let filter_q = act.label().to_string();
                results.push(
                    Self::settings_clickable_card(
                        Some(act.icon()),
                        &act_label,
                        Some(&act_desc),
                        "\u{E70F}",
                        move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.state.settings_ui.clear_search();
                                this.state.settings_ui.search_focused = false;
                                this.state.settings_ui.actions_search_query = filter_q.clone();
                                this.state
                                    .settings_ui
                                    .actions_search_input
                                    .set_text_and_cursor_end(filter_q.clone());
                                this.state
                                    .settings_ui
                                    .expanded_sections
                                    .insert("actions_commands".to_string());
                                this.set_settings_tab(SettingsTab::Actions, cx);
                            });
                        },
                    )
                    .into_any_element(),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(rgba(UiConstants::TEXT_PRIMARY_RGBA))
                    .mb(px(8.0))
                    .child(format!(
                        "Search results for \"{}\" ({})",
                        query,
                        results.len()
                    )),
            )
            .children(if results.is_empty() {
                vec![div()
                    .py(px(24.0))
                    .text_size(px(13.0))
                    .text_color(rgba(UiConstants::TEXT_SECONDARY_RGBA))
                    .child("No settings or actions matched your search query.")
                    .into_any_element()]
            } else {
                results
            })
    }

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // 1. GENERAL PAGE (Files-community GeneralPage.xaml parity)
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    // Legacy Helpers & Live Chrome Apply
    // â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    pub(crate) fn settings_toggle(
        label: &str,
        on: bool,
        key: &'static str,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        Self::settings_card(
            None,
            label,
            None,
            Self::settings_toggle_switch(on, key, view),
        )
    }

    pub(crate) fn settings_menu_style_row(
        label: &str,
        desc: &str,
        style: crate::config::config::ContextMenuStyle,
        current: crate::config::config::ContextMenuStyle,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_set = view.clone();
        let selected = style == current;
        Self::settings_card(
            None,
            label,
            Some(desc),
            Self::build_compact_btn(
                if selected { "Selected" } else { "Select" },
                selected,
                move |_, _, cx| {
                    v_set.update(cx, |this, cx| this.set_context_menu_style(style, cx));
                },
            ),
        )
    }

    pub(crate) fn apply_chrome_live(
        key: &str,
        #[cfg_attr(not(windows), allow(unused_variables))]
        window: &mut Window,
        view: &Entity<crate::app::AppWindow>,
        cx: &mut App,
    ) {
        if !matches!(key, "mica_enabled" | "mica_alt" | "transparent_window") {
            return;
        }
        let (mica, alt, transp, material) = {
            let app = view.read(cx);
            let s = app.state.settings.read(cx);
            let a = &s.config.appearance;
            (a.mica_enabled, a.mica_alt, a.transparent_window, a.backdrop_material.clone())
        };
        let is_dark = crate::ui::constants::ThemePalette::current().is_dark;
        #[cfg(windows)]
        {
            use gpui::WindowBackgroundAppearance;
            let appearance = if transp {
                WindowBackgroundAppearance::Transparent
            } else if mica && alt {
                WindowBackgroundAppearance::MicaAltBackdrop
            } else if mica {
                WindowBackgroundAppearance::MicaBackdrop
            } else if material.eq_ignore_ascii_case("acrylic") {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            };
            window.set_background_appearance(appearance);
        }
        let _ = (mica, alt, transp, material, is_dark);
    }
}

fn parse_hex_rgb(hex: &str) -> u32 {
    let clean = hex.trim_start_matches('#');
    if clean.is_ascii() {
        clean
            .get(0..6)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0x0078D4)
    } else {
        0x0078D4
    }
}
