//! Fluent dark-glass multi-digest checksum verifier modal (`hash-checker` parity).

use crate::core::hash_checker::{matches_expected, HashReport};
use crate::ui::components::text_input::{
    render_text_input, TextInputMode, TextInputState, TextInputStyle,
};
use crate::ui::constants::UiConstants;
use crate::ui::views::helpers::format_size;
use gpui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct HashCheckerDialogState {
    pub path: PathBuf,
    pub loading: bool,
    pub report: Option<HashReport>,
    pub error: Option<String>,
    pub expected_input: TextInputState,
    pub request_id: u64,
}

impl HashCheckerDialogState {
    pub fn new(path: PathBuf, request_id: u64) -> Self {
        Self {
            path,
            loading: true,
            report: None,
            error: None,
            expected_input: TextInputState::new(String::new()),
            request_id,
        }
    }
}

impl crate::ui::components::dialogs::DialogsView {
    pub fn build_hash_checker_dialog(
        state: &HashCheckerDialogState,
        view: Entity<crate::app::AppWindow>,
    ) -> impl IntoElement {
        let v_bg = view.clone();
        let v_close = view.clone();
        let v_done = view.clone();
        let name = state
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| state.path.to_string_lossy().into_owned());

        let match_alg = state
            .report
            .as_ref()
            .and_then(|r| matches_expected(r, &state.expected_input.text));
        let has_expected = !state.expected_input.text.trim().is_empty();

        let mut rows = div().flex().flex_col().gap(px(8.0)).w_full();
        if state.loading {
            rows = rows.child(
                div()
                    .py(px(28.0))
                    .text_center()
                    .text_size(px(12.5))
                    .text_color(rgba(0xFFFFFF99u32))
                    .child("Computing SHA-256, SHA-512, BLAKE3, MD5, and CRC32…"),
            );
        } else if let Some(ref err) = state.error {
            rows = rows.child(
                div()
                    .py(px(16.0))
                    .text_size(px(12.5))
                    .text_color(rgb(0xFF99A4))
                    .child(err.clone()),
            );
        } else if let Some(ref report) = state.report {
            for (alg, digest) in [
                ("SHA-256", report.sha256.as_str()),
                ("BLAKE3", report.blake3.as_str()),
                ("MD5", report.md5.as_str()),
                ("CRC32", report.crc32.as_str()),
                ("SHA-512", report.sha512.as_str()),
            ] {
                let is_match = match_alg == Some(alg);
                let digest_copy = digest.to_string();
                let alg_lbl = alg.to_string();
                let v_copy = view.clone();
                rows = rows.child(
                    div()
                        .w_full()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(if is_match {
                            rgba(0x107C102Bu32)
                        } else {
                            rgba(0xFFFFFF08u32)
                        })
                        .border(px(1.0))
                        .border_color(if is_match {
                            rgba(0x6CCB5F88u32)
                        } else {
                            rgba(0xFFFFFF12u32)
                        })
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight(600.0))
                                                .text_color(if is_match {
                                                    rgb(0x6CCB5F)
                                                } else {
                                                    rgb(0x60CDFF)
                                                })
                                                .child(alg),
                                        )
                                        .children(if is_match {
                                            Some(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(rgb(0x6CCB5F))
                                                    .child("✓ MATCH"),
                                            )
                                        } else {
                                            None
                                        }),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("hc-copy-{alg}")))
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFFFFF12u32))
                                        .hover(|s| s.bg(rgba(0xFFFFFF20u32)))
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(rgb(0xF0F0F3))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            cx.stop_propagation();
                                            let d = digest_copy.clone();
                                            let a = alg_lbl.clone();
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(d));
                                            v_copy.update(cx, |this, cx| {
                                                this.push_toast(
                                                    format!("Copied {a} checksum"),
                                                    crate::ui::components::status_center::ToastSeverity::Info,
                                                    cx,
                                                );
                                            });
                                        })
                                        .child("Copy"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family("Consolas, ui-monospace, monospace")
                                .text_color(rgba(0xFFFFFFCCu32))
                                .child(digest.to_string()),
                        ),
                );
            }
        }

        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                v_bg.update(cx, |this, cx| {
                    this.state.active_dialog = None;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(580.0))
                    .rounded(px(14.0))
                    .bg(rgba(0x16161AF5u32))
                    .border(px(1.0))
                    .border_color(rgba(0xFFFFFF18u32))
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .w_full()
                            .px(px(18.0))
                            .py(px(14.0))
                            .border_b(px(1.0))
                            .border_color(rgba(0xFFFFFF12u32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_family(UiConstants::FONT_ICONS)
                                            .text_color(rgb(0x60CDFF))
                                            .child("\u{E72E}"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(FontWeight(600.0))
                                            .text_color(rgb(0xF3F3F5))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(format!("Checksums — {name}")),
                                    ),
                            )
                            .child(
                                div()
                                    .id("hc-close")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xE8112355u32)))
                                    .font_family(UiConstants::FONT_ICONS)
                                    .text_size(px(11.0))
                                    .text_color(rgb(0xF0F0F3))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_close.update(cx, |this, cx| {
                                            this.state.active_dialog = None;
                                            cx.notify();
                                        });
                                    })
                                    .child("\u{E711}"),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_weight(FontWeight(600.0))
                                                    .text_color(rgba(0xFFFFFF88u32))
                                                    .child("VERIFY AGAINST EXPECTED HASH"),
                                            )
                                            .children(if has_expected {
                                                Some(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight(600.0))
                                                        .text_color(if match_alg.is_some() {
                                                            rgb(0x6CCB5F)
                                                        } else {
                                                            rgb(0xFF99A4)
                                                        })
                                                        .child(match match_alg {
                                                            Some(alg) => {
                                                                format!("✓ Matches {alg}")
                                                            }
                                                            None => "✗ No match".to_string(),
                                                        }),
                                                )
                                            } else {
                                                None
                                            }),
                                    )
                                    .child(render_text_input(
                                        "hc-expected-input",
                                        &state.expected_input,
                                        "Paste expected SHA-256 / BLAKE3 / MD5 / CRC32…",
                                        true,
                                        false,
                                        TextInputMode::SingleLine,
                                        TextInputStyle::dialog(),
                                        view.clone(),
                                        std::rc::Rc::new(|app| {
                                            if let Some(
                                                crate::ui::components::dialogs::DialogType::HashChecker {
                                                    ref mut state,
                                                },
                                            ) = app.state.active_dialog
                                            {
                                                Some(&mut state.expected_input)
                                            } else {
                                                None
                                            }
                                        }),
                                        None,
                                    )),
                            )
                            .child(rows),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(18.0))
                            .py(px(12.0))
                            .border_t(px(1.0))
                            .border_color(rgba(0xFFFFFF12u32))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(0xFFFFFF80u32))
                                    .child(match &state.report {
                                        Some(r) => format!(
                                            "{} · Single-pass computed in {} ms",
                                            format_size(r.file_size),
                                            r.elapsed_ms
                                        ),
                                        None => "Single streaming pass (256 KB buffer)".to_string(),
                                    }),
                            )
                            .child(
                                div()
                                    .id("hc-done")
                                    .px(px(16.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(UiConstants::ACCENT_RGBA))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(rgb(0xFFFFFF))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        v_done.update(cx, |this, cx| {
                                            this.state.active_dialog = None;
                                            cx.notify();
                                        });
                                    })
                                    .child("Done"),
                            ),
                    ),
            )
    }
}
