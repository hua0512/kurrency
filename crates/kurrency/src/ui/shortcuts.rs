//! The keyboard shortcuts sheet (`?`, F1, Settings): every key the app
//! listens to, in a dialog over the current page.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window,
    div, px,
};
use kurrency_core::i18n::tr;

use crate::assets;
use crate::ui::theme::Tokens;

const MAC: bool = cfg!(target_os = "macos");

/// Cmd on macOS, Ctrl elsewhere.
pub(crate) const CMD: &str = if MAC { "⌘" } else { "Ctrl" };
const SHIFT: &str = if MAC { "⇧" } else { "Shift" };
const ALT: &str = if MAC { "⌥" } else { "Alt" };
const ENTER: &str = if MAC { "↵" } else { "Enter" };
const DELETE: &str = if MAC { "⌫" } else { "Del" };

/// Keys pressed together: `Ctrl+K`, `⌘K`. Modifiers come first, in the order
/// the system writes them (`⇧⌘Z`, `Ctrl+Shift+Z`).
pub(crate) fn chord(keys: &[&str]) -> String {
    keys.join(if MAC { "" } else { "+" })
}

/// Cmd/Ctrl with Shift and `key`.
fn cmd_shift(key: &str) -> String {
    if MAC {
        chord(&[SHIFT, CMD, key])
    } else {
        chord(&[CMD, SHIFT, key])
    }
}

/// A group's title and its lines: what happens, and the keys that do it.
type Group = (String, Vec<(String, Vec<String>)>);

fn groups() -> Vec<Group> {
    let one = |key: &str| vec![key.to_string()];
    let cmd = |key: &str| vec![chord(&[CMD, key])];
    vec![
        (
            tr!("shortcuts.amount"),
            vec![
                (tr!("shortcuts.type_amount"), one("0–9")),
                (tr!("shortcuts.step"), one("↑ ↓")),
                (tr!("shortcuts.paste"), cmd("V")),
                (
                    tr!("shortcuts.undo"),
                    vec![chord(&[CMD, "Z"]), cmd_shift("Z")],
                ),
            ],
        ),
        (
            tr!("shortcuts.list"),
            vec![
                (
                    tr!("shortcuts.search"),
                    vec!["A–Z".into(), chord(&[CMD, "K"])],
                ),
                (tr!("shortcuts.move"), one("↑ ↓")),
                (tr!("shortcuts.promote"), one(ENTER)),
                (tr!("row.copy_value"), cmd("C")),
                (tr!("row.copy_with_currency"), vec![cmd_shift("C")]),
                (tr!("shortcuts.reorder"), vec![chord(&[ALT, "↑ ↓"])]),
                (tr!("row.remove"), one(DELETE)),
            ],
        ),
        (
            tr!("shortcuts.history"),
            vec![
                (tr!("shortcuts.open_history"), cmd("→")),
                (tr!("shortcuts.scrub"), one("← →")),
                (tr!("shortcuts.measure"), vec![chord(&[SHIFT, "← →"])]),
                (tr!("shortcuts.range"), one("1–5")),
                (tr!("detail.flip"), one("F")),
                (tr!("shortcuts.back"), one("Esc")),
            ],
        ),
        (
            tr!("shortcuts.app"),
            vec![
                (tr!("shortcuts.refresh"), cmd("R")),
                (tr!("settings.title"), cmd(",")),
                (tr!("shortcuts.help"), vec!["?".into(), "F1".into()]),
            ],
        ),
    ]
}

/// Opens the sheet; Esc or a click beside it closes it.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    window.open_dialog(cx, |dialog, _, _| {
        dialog
            .close_button(false)
            .p_0()
            .w(px(320.))
            .content(|content, window, cx| {
                let t = Tokens::get(cx);
                let height = f32::from(crate::app::content_size(window).height);
                let sheet = v_flex()
                    .flex_shrink_0()
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(12.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr!("shortcuts.title")),
                    )
                    .children(groups().into_iter().map(|group| render_group(group, &t)));
                assets::with_cjk_fallback(content).child(
                    v_flex()
                        .debug_selector(|| "shortcuts".into())
                        // The dialog's top margin is a tenth; the same below.
                        .max_h(px(height * 0.8))
                        .child(sheet)
                        .overflow_y_scrollbar(),
                )
            })
    });
}

fn render_group((title, lines): Group, t: &Tokens) -> impl IntoElement {
    v_flex()
        .child(
            div()
                .pt(px(12.))
                .pb(px(3.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted)
                .child(title.to_uppercase()),
        )
        .children(lines.into_iter().map(|(label, keys)| {
            h_flex()
                .min_h(px(26.))
                .gap_2()
                .justify_between()
                .child(
                    div()
                        .min_w(px(0.))
                        .text_size(px(13.))
                        .text_color(t.text)
                        .truncate()
                        .child(label),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap_1()
                        .children(keys.into_iter().map(|key| key_cap(key, t))),
                )
        }))
}

fn key_cap(key: String, t: &Tokens) -> impl IntoElement {
    div()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(t.hairline)
        .bg(t.hover)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text)
        .whitespace_nowrap()
        .child(key)
}
